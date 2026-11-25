use std::path::PathBuf;

use mihray::midi;
use mihray::project::Project;
use mihray::score::model::{Score, ScoreError};
use mihray::score::{parse_score, resolved_part_notes, write_score_midi};
use serde_json::{json, Value};

use crate::args::{self, Invocation, Opts};
use crate::error::CliError;
use crate::notes_io;
use crate::project_io;
use crate::selectors;

const DEFAULT_RENDER_VELOCITY: i64 = 96;

pub fn check(invocation: &Invocation) -> Result<Value, CliError> {
    let input = invocation.opts.require("input")?;
    let (path, text) = read_input(input)?;
    let lenient = lenient(&invocation.opts)?;
    let score = parse(&text, lenient)?;
    Ok(json!({
        "ok": true,
        "command": "score.check",
        "input": project_io::absolute(&path).display().to_string(),
        "bpm": score.bpm,
        "key": score.key,
        "ppq": score.ppq,
        "time_signature": [score.time_signature.0, score.time_signature.1],
        "lenient": lenient,
        "note_count": score.note_count(),
        "total_ticks": score.total_ticks(),
        "bars": score.bars.len(),
        "parts": parts_json(&score),
        "warnings": score.warnings,
    }))
}

pub fn apply(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let project = project_io::load_required(&project_path)?;
    let (track_index, scene_index) = resolve_target(&project, &invocation.opts)?;
    let track = &project.tracks[track_index];
    let scene = &track.scenes[scene_index];
    let path = project_io::scene_path(&project_path, &scene.file);

    let input = invocation.opts.require("input")?;
    let (_input_path, text) = read_input(input)?;
    let lenient = lenient(&invocation.opts)?;
    let score = parse(&text, lenient)?;
    let part = select_part(&score, invocation.opts.get("part"))?;
    let mut notes = resolved_part_notes(&score, &part).map_err(score_error)?;
    notes_io::sort(&mut notes);

    let target_tempo = midi::tempo_usec(project.bpm);
    let existed = path.exists();
    let mut changed = !existed;
    if existed {
        let mut previous = midi::parse_file(&path).map_err(CliError::io)?;
        notes_io::sort(&mut previous.notes);
        changed = previous.notes != notes
            || previous.ppq != 480
            || midi::tempo_usec(previous.bpm) != target_tempo;
    }

    if changed {
        midi::write_notes(&path, &notes, project.bpm, 480).map_err(CliError::io)?;
    }

    Ok(json!({
        "ok": true,
        "command": "score.apply",
        "track": { "index": track_index, "name": track.name },
        "scene": { "index": scene_index, "name": scene.name, "file": scene.file },
        "part": part,
        "note_count": notes.len(),
        "changed": changed,
        "bpm": project.bpm,
        "ppq": 480,
    }))
}

pub fn render(invocation: &Invocation) -> Result<Value, CliError> {
    let input = invocation.opts.require("input")?;
    let (input_path, text) = read_input(input)?;
    let lenient = lenient(&invocation.opts)?;
    let score = parse(&text, lenient)?;

    let velocity = match args::opt_i64(&invocation.opts, "velocity")? {
        None => DEFAULT_RENDER_VELOCITY,
        Some(value) if (0..=127).contains(&value) => value,
        Some(_) => {
            return Err(
                CliError::validation("--velocity must be an integer in 0..=127")
                    .with_field("velocity"),
            )
        }
    };

    let output = PathBuf::from(invocation.opts.require("output")?);
    write_score_midi(&output, &score, lenient, velocity as i32).map_err(score_write_error)?;
    let bytes = std::fs::metadata(&output)
        .map_err(|error| {
            CliError::io(format!("failed to stat {}: {error}", output.display()))
        })?
        .len();

    Ok(json!({
        "ok": true,
        "command": "score.render",
        "input": project_io::absolute(&input_path).display().to_string(),
        "output": project_io::absolute(&output).display().to_string(),
        "bytes": bytes,
        "note_count": score.note_count(),
        "total_ticks": score.total_ticks(),
        "ppq": score.ppq,
        "parts": parts_json(&score),
    }))
}

fn lenient(opts: &Opts) -> Result<bool, CliError> {
    Ok(args::opt_bool(opts, "lenient")?.unwrap_or(false))
}

fn read_input(raw: &str) -> Result<(PathBuf, String), CliError> {
    let path = PathBuf::from(raw);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        CliError::io(format!("failed to read {}: {error}", path.display()))
    })?;
    Ok((path, text))
}

fn parse(text: &str, lenient: bool) -> Result<Score, CliError> {
    parse_score(text, lenient).map_err(score_error)
}

fn score_error(error: ScoreError) -> CliError {
    score_error_with(error.errors().to_vec())
}

fn score_write_error(error: ScoreError) -> CliError {
    let errors = error.errors().to_vec();
    if errors.iter().any(|message| message.starts_with("failed to ")) {
        CliError::io(errors.join("; ")).with_details(json!({ "errors": errors }))
    } else {
        score_error_with(errors)
    }
}

fn score_error_with(errors: Vec<String>) -> CliError {
    let message = match errors.as_slice() {
        [] => "invalid score".to_owned(),
        [only] => only.clone(),
        _ => format!("{} score errors", errors.len()),
    };
    CliError::validation(message).with_details(json!({ "errors": errors }))
}

fn parts_json(score: &Score) -> Value {
    Value::Array(
        score
            .parts
            .iter()
            .map(|part| {
                json!({
                    "name": part.name,
                    "program": part.program,
                    "channel": part.channel,
                    "midi_channel": part.midi_channel(),
                    "is_drums": part.is_drums,
                    "note_count": part.note_count(),
                })
            })
            .collect(),
    )
}

fn part_names(score: &Score) -> Vec<String> {
    score.parts.iter().map(|part| part.name.clone()).collect()
}

fn select_part(score: &Score, requested: Option<&str>) -> Result<String, CliError> {
    if let Some(name) = requested {
        if score.parts.iter().any(|part| part.name == name) {
            return Ok(name.to_owned());
        }
        return Err(CliError::not_found(format!("unknown part {name:?}"))
            .with_details(json!({ "available": part_names(score) })));
    }
    match score.parts.as_slice() {
        [only] => Ok(only.name.clone()),
        [] => Err(CliError::validation("score has no parts")
            .with_details(json!({ "available": Vec::<String>::new() }))),
        _ => Err(
            CliError::validation(format!(
                "score has {} parts; choose one with --part",
                score.parts.len()
            ))
            .with_details(json!({ "available": part_names(score) })),
        ),
    }
}

fn resolve_target(project: &Project, opts: &Opts) -> Result<(usize, usize), CliError> {
    let track_raw = opts.require("track")?;
    let scene_raw = opts.require("scene")?;
    let track_index = selectors::resolve_track(project, track_raw)?;
    let scene_index = selectors::resolve_scene(&project.tracks[track_index], scene_raw)?;
    Ok((track_index, scene_index))
}
