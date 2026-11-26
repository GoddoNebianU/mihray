use std::path::PathBuf;

use mihray::midi::{self, MidiNote, ParsedMidi};
use mihray::project::Project;
use serde_json::{json, Value};

use crate::args::{self, Invocation, Opts};
use crate::error::CliError;
use crate::notes_io;
use crate::project_io;
use crate::selectors;

pub fn get(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let project = project_io::load_required(&project_path)?;
    let (pattern_index, path) = target(&project, &project_path, &invocation.opts)?;
    if !path.exists() {
        return Err(CliError::not_found(format!(
            "pattern file {} not found",
            path.display()
        ))
        .with_details(json!({ "file": project.patterns[pattern_index].file })));
    }
    let mut parsed = midi::parse_file(&path).map_err(CliError::io)?;
    notes_io::sort(&mut parsed.notes);
    let scope = channel_scope(&project, &invocation.opts)?;
    let notes = scoped_notes(parsed.notes, scope);
    Ok(notes_payload(NotesView {
        command: "notes.get",
        project: &project,
        pattern_index,
        scope,
        bpm: project.bpm,
        file_bpm: parsed.bpm,
        ppq: parsed.ppq,
        notes: &notes,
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
    let (pattern_index, path) = target(&project, &project_path, &invocation.opts)?;
    let scope = channel_scope(&project, &invocation.opts)?;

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
    let project_bpm = project.bpm;
    let default_channel = scope.map(|(_, midi_channel)| midi_channel);

    let (mut new_notes, ppq, clamped) = compute(
        mutation,
        &invocation.opts,
        &previous_notes,
        previous_ppq,
        scope,
        default_channel,
    )?;
    notes_io::sort(&mut new_notes);

    let target_tempo = midi::tempo_usec(project_bpm);
    let changed = !existed
        || previous_notes != new_notes
        || ppq != previous_ppq
        || midi::tempo_usec(previous_bpm) != target_tempo;

    if changed {
        midi::write_notes(&path, &new_notes, project_bpm, ppq).map_err(CliError::io)?;
    }

    Ok(notes_payload(NotesView {
        command: mutation.command(),
        project: &project,
        pattern_index,
        scope,
        bpm: project_bpm,
        file_bpm: midi::bpm_from_tempo_usec(target_tempo),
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
    previous_ppq: u16,
    scope: Option<(usize, u8)>,
    default_channel: Option<u8>,
) -> Result<(Vec<MidiNote>, u16, Option<usize>), CliError> {
    match mutation {
        Mutation::Set => {
            let incoming = notes_io::require(opts, default_channel)?;
            let notes = match scope {
                Some((_, midi_channel)) => {
                    let mut combined: Vec<MidiNote> = previous
                        .iter()
                        .filter(|note| note.channel != midi_channel)
                        .cloned()
                        .collect();
                    combined.extend(incoming);
                    combined
                }
                None => incoming,
            };
            let ppq = override_ppq(opts, previous_ppq)?;
            Ok((notes, ppq, None))
        }
        Mutation::Add => {
            let mut notes = previous.to_vec();
            notes.extend(notes_io::require(opts, default_channel)?);
            let ppq = override_ppq(opts, previous_ppq)?;
            Ok((notes, ppq, None))
        }
        Mutation::Transpose => {
            let semitones = args::opt_i32(opts, "semitones")?
                .ok_or_else(|| CliError::usage("missing required option --semitones"))?;
            let mut notes = previous.to_vec();
            let mut clamped = 0usize;
            for note in &mut notes {
                if scope.map_or(true, |(_, midi_channel)| note.channel == midi_channel) {
                    let shifted = i64::from(note.key) + i64::from(semitones);
                    if !(0..=127).contains(&shifted) {
                        clamped += 1;
                    }
                    note.key = shifted.clamp(0, 127) as u8;
                }
            }
            Ok((notes, previous_ppq, Some(clamped)))
        }
        Mutation::Clear => {
            let notes = match scope {
                Some((_, midi_channel)) => previous
                    .iter()
                    .filter(|note| note.channel != midi_channel)
                    .cloned()
                    .collect(),
                None => Vec::new(),
            };
            Ok((notes, previous_ppq, None))
        }
    }
}

fn override_ppq(opts: &Opts, fallback: u16) -> Result<u16, CliError> {
    match args::opt_i64(opts, "ppq")? {
        None => Ok(fallback),
        Some(value) if (1..=0x7FFF).contains(&value) => Ok(value as u16),
        Some(_) => Err(CliError::validation("--ppq must be in 1..=32767").with_field("ppq")),
    }
}

fn target(
    project: &Project,
    project_path: &std::path::Path,
    opts: &Opts,
) -> Result<(usize, PathBuf), CliError> {
    let pattern_index = selectors::resolve_pattern(project, opts.require("pattern")?)?;
    let path = project_io::pattern_path(project_path, &project.patterns[pattern_index].file);
    Ok((pattern_index, path))
}

fn channel_scope(project: &Project, opts: &Opts) -> Result<Option<(usize, u8)>, CliError> {
    match opts.get("channel") {
        None => Ok(None),
        Some(raw) => {
            let index = selectors::resolve_channel(project, raw)?;
            Ok(Some((index, project.channels[index].midi_channel)))
        }
    }
}

fn scoped_notes(notes: Vec<MidiNote>, scope: Option<(usize, u8)>) -> Vec<MidiNote> {
    match scope {
        None => notes,
        Some((_, midi_channel)) => notes
            .into_iter()
            .filter(|note| note.channel == midi_channel)
            .collect(),
    }
}

struct NotesView<'a> {
    command: &'a str,
    project: &'a Project,
    pattern_index: usize,
    scope: Option<(usize, u8)>,
    bpm: f64,
    file_bpm: f64,
    ppq: u16,
    notes: &'a [MidiNote],
    clamped: Option<usize>,
    changed: Option<bool>,
}

fn notes_payload(view: NotesView<'_>) -> Value {
    let pattern = &view.project.patterns[view.pattern_index];
    let mut payload = json!({
        "ok": true,
        "command": view.command,
        "pattern": {
            "index": view.pattern_index,
            "id": pattern.id,
            "name": pattern.name,
            "file": pattern.file,
        },
        "bpm": view.bpm,
        "file_bpm": view.file_bpm,
        "ppq": view.ppq,
        "notes": notes_io::to_json(view.notes),
        "note_count": view.notes.len(),
    });
    if let Some((index, _)) = view.scope {
        let channel = &view.project.channels[index];
        payload["channel"] = json!({
            "index": index,
            "id": channel.id,
            "name": channel.name,
            "midi_channel": channel.midi_channel,
        });
    }
    if let Some(clamped) = view.clamped {
        payload["clamped"] = json!(clamped);
    }
    if let Some(changed) = view.changed {
        payload["changed"] = json!(changed);
    }
    payload
}
