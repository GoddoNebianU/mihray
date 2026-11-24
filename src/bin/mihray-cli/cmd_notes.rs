use mihray::midi::{self, MidiNote, ParsedMidi};
use mihray::project::{Scene, Track};
use serde_json::{json, Value};

use crate::args::{self, Invocation, Opts};
use crate::error::CliError;
use crate::notes_io;
use crate::project_io;
use crate::selectors;

pub fn get(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let project = project_io::load_required(&project_path)?;
    let (track_index, scene_index) = resolve_target(&project, &invocation.opts)?;
    let track = &project.tracks[track_index];
    let scene = &track.scenes[scene_index];
    let path = project_io::scene_path(&project_path, &scene.file);
    if !path.exists() {
        return Err(CliError::not_found(format!(
            "scene file {} not found",
            path.display()
        ))
        .with_details(json!({ "file": scene.file })));
    }
    let mut parsed = midi::parse_file(&path).map_err(CliError::io)?;
    notes_io::sort(&mut parsed.notes);
    Ok(notes_payload(NotesView {
        command: "notes.get",
        track_index,
        track,
        scene_index,
        scene,
        bpm: parsed.bpm,
        ppq: parsed.ppq,
        notes: &parsed.notes,
        clamped: None,
        changed: None,
    }))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    mutate(invocation, Mutation::Set)
}

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    mutate(invocation, Mutation::Add)
}

pub fn transpose(invocation: &Invocation) -> Result<Value, CliError> {
    mutate(invocation, Mutation::Transpose)
}

pub fn clear(invocation: &Invocation) -> Result<Value, CliError> {
    mutate(invocation, Mutation::Clear)
}

#[derive(Clone, Copy)]
enum Mutation {
    Set,
    Add,
    Transpose,
    Clear,
}

impl Mutation {
    fn command(self) -> &'static str {
        match self {
            Self::Set => "notes.set",
            Self::Add => "notes.add",
            Self::Transpose => "notes.transpose",
            Self::Clear => "notes.clear",
        }
    }
}

fn mutate(invocation: &Invocation, mutation: Mutation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let project = project_io::load_required(&project_path)?;
    let (track_index, scene_index) = resolve_target(&project, &invocation.opts)?;
    let track = &project.tracks[track_index];
    let scene = &track.scenes[scene_index];
    let path = project_io::scene_path(&project_path, &scene.file);

    let existed = path.exists();
    let previous = if existed {
        midi::parse_file(&path).map_err(CliError::io)?
    } else {
        ParsedMidi::default()
    };
    let mut previous_notes = previous.notes;
    notes_io::sort(&mut previous_notes);
    let previous_bpm = previous.bpm;
    let previous_ppq = previous.ppq;

    let (mut new_notes, bpm, ppq, clamped) =
        compute(mutation, &invocation.opts, &previous_notes, previous_bpm, previous_ppq)?;
    notes_io::sort(&mut new_notes);

    let changed = !existed
        || previous_notes != new_notes
        || bpm != previous_bpm
        || ppq != previous_ppq;

    midi::write_notes(&path, &new_notes, bpm, ppq).map_err(CliError::io)?;

    Ok(notes_payload(NotesView {
        command: mutation.command(),
        track_index,
        track,
        scene_index,
        scene,
        bpm,
        ppq,
        notes: &new_notes,
        clamped,
        changed: Some(changed),
    }))
}

fn compute(
    mutation: Mutation,
    opts: &Opts,
    previous: &[MidiNote],
    previous_bpm: f64,
    previous_ppq: u16,
) -> Result<(Vec<MidiNote>, f64, u16, Option<usize>), CliError> {
    match mutation {
        Mutation::Set => {
            let notes = notes_io::require(opts)?;
            let bpm = override_bpm(opts, previous_bpm)?;
            let ppq = override_ppq(opts, previous_ppq)?;
            Ok((notes, bpm, ppq, None))
        }
        Mutation::Add => {
            let mut notes = previous.to_vec();
            notes.extend(notes_io::require(opts)?);
            let bpm = override_bpm(opts, previous_bpm)?;
            let ppq = override_ppq(opts, previous_ppq)?;
            Ok((notes, bpm, ppq, None))
        }
        Mutation::Transpose => {
            let semitones = args::opt_i32(opts, "semitones")?
                .ok_or_else(|| CliError::usage("missing required option --semitones"))?;
            let mut notes = previous.to_vec();
            let mut clamped = 0usize;
            for note in &mut notes {
                let shifted = i64::from(note.key) + i64::from(semitones);
                if !(0..=127).contains(&shifted) {
                    clamped += 1;
                }
                note.key = shifted.clamp(0, 127) as u8;
            }
            Ok((notes, previous_bpm, previous_ppq, Some(clamped)))
        }
        Mutation::Clear => Ok((Vec::new(), previous_bpm, previous_ppq, None)),
    }
}

fn override_bpm(opts: &Opts, fallback: f64) -> Result<f64, CliError> {
    match args::opt_f64(opts, "bpm")? {
        None => Ok(fallback),
        Some(value) if value > 0.0 => Ok(value),
        Some(_) => Err(CliError::validation("--bpm must be > 0").with_field("bpm")),
    }
}

fn override_ppq(opts: &Opts, fallback: u16) -> Result<u16, CliError> {
    match args::opt_i64(opts, "ppq")? {
        None => Ok(fallback),
        Some(value) if (1..=0x7FFF).contains(&value) => Ok(value as u16),
        Some(_) => Err(CliError::validation("--ppq must be in 1..=32767").with_field("ppq")),
    }
}

fn resolve_target(project: &mihray::project::Project, opts: &Opts) -> Result<(usize, usize), CliError> {
    let track_raw = opts.require("track")?;
    let scene_raw = opts.require("scene")?;
    let track_index = selectors::resolve_track(project, track_raw)?;
    let scene_index = selectors::resolve_scene(&project.tracks[track_index], scene_raw)?;
    Ok((track_index, scene_index))
}

struct NotesView<'a> {
    command: &'a str,
    track_index: usize,
    track: &'a Track,
    scene_index: usize,
    scene: &'a Scene,
    bpm: f64,
    ppq: u16,
    notes: &'a [MidiNote],
    clamped: Option<usize>,
    changed: Option<bool>,
}

fn notes_payload(view: NotesView<'_>) -> Value {
    let mut payload = json!({
        "ok": true,
        "command": view.command,
        "track": { "index": view.track_index, "name": view.track.name },
        "scene": { "index": view.scene_index, "name": view.scene.name, "file": view.scene.file },
        "bpm": view.bpm,
        "ppq": view.ppq,
        "notes": notes_io::to_json(view.notes),
        "note_count": view.notes.len(),
    });
    if let Some(clamped) = view.clamped {
        payload["clamped"] = json!(clamped);
    }
    if let Some(changed) = view.changed {
        payload["changed"] = json!(changed);
    }
    payload
}
