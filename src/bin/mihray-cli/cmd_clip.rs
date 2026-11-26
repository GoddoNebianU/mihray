use mihray::project::Clip;
use serde_json::{json, Value};

use crate::args::{Invocation, Opts};
use crate::error::CliError;
use crate::project_io;
use crate::selectors;
use crate::values;

#[derive(Clone, Copy)]
enum LengthArg {
    Unset,
    Auto,
    Fixed(f64),
}

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let pattern_index = selectors::resolve_pattern(&project, invocation.opts.require("pattern")?)?;

    let start = parse_start(&invocation.opts)?.unwrap_or(0.0);
    let offset = parse_offset(&invocation.opts)?.unwrap_or(0.0);
    let length = match parse_length(&invocation.opts)? {
        LengthArg::Unset | LengthArg::Auto => None,
        LengthArg::Fixed(value) => Some(value),
    };
    let muted = values::opt_bool(&invocation.opts, "muted")?.unwrap_or(false);

    let clip_index = project.tracks[track_index].clips.len();
    project.tracks[track_index].clips.push(Clip {
        pattern: project.patterns[pattern_index].id,
        start,
        length,
        offset,
        muted,
    });
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "clip.add",
        "track": { "index": track_index, "id": project.tracks[track_index].id, "name": project.tracks[track_index].name },
        "clip": clip_view(clip_index, &project.tracks[track_index].clips[clip_index]),
        "changed": true,
    }))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let clip_index =
        selectors::resolve_clip(&project.tracks[track_index], invocation.opts.require("clip")?)?;

    let mut changed = false;
    if invocation.opts.has("pattern") {
        let pattern_index =
            selectors::resolve_pattern(&project, invocation.opts.require("pattern")?)?;
        let pattern_id = project.patterns[pattern_index].id;
        if project.tracks[track_index].clips[clip_index].pattern != pattern_id {
            project.tracks[track_index].clips[clip_index].pattern = pattern_id;
            changed = true;
        }
    }
    if let Some(start) = parse_start(&invocation.opts)? {
        if project.tracks[track_index].clips[clip_index].start != start {
            project.tracks[track_index].clips[clip_index].start = start;
            changed = true;
        }
    }
    if let Some(offset) = parse_offset(&invocation.opts)? {
        if project.tracks[track_index].clips[clip_index].offset != offset {
            project.tracks[track_index].clips[clip_index].offset = offset;
            changed = true;
        }
    }
    match parse_length(&invocation.opts)? {
        LengthArg::Unset => {}
        LengthArg::Auto => {
            if project.tracks[track_index].clips[clip_index].length.is_some() {
                project.tracks[track_index].clips[clip_index].length = None;
                changed = true;
            }
        }
        LengthArg::Fixed(value) => {
            if project.tracks[track_index].clips[clip_index].length != Some(value) {
                project.tracks[track_index].clips[clip_index].length = Some(value);
                changed = true;
            }
        }
    }
    if let Some(muted) = values::opt_bool(&invocation.opts, "muted")? {
        if project.tracks[track_index].clips[clip_index].muted != muted {
            project.tracks[track_index].clips[clip_index].muted = muted;
            changed = true;
        }
    }

    if changed {
        project_io::save(&project_path, &project)?;
    }

    Ok(json!({
        "ok": true,
        "command": "clip.set",
        "track": { "index": track_index, "id": project.tracks[track_index].id, "name": project.tracks[track_index].name },
        "clip": clip_view(clip_index, &project.tracks[track_index].clips[clip_index]),
        "changed": changed,
    }))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let clip_index =
        selectors::resolve_clip(&project.tracks[track_index], invocation.opts.require("clip")?)?;

    let removed = project.tracks[track_index].clips.remove(clip_index);
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "clip.delete",
        "track": { "index": track_index, "id": project.tracks[track_index].id, "name": project.tracks[track_index].name },
        "clip": {
            "index": clip_index,
            "pattern_id": removed.pattern,
            "start": removed.start,
            "length": removed.length,
            "offset": removed.offset,
            "muted": removed.muted,
        },
        "changed": true,
    }))
}

fn clip_view(index: usize, clip: &Clip) -> Value {
    json!({
        "index": index,
        "pattern_id": clip.pattern,
        "start": clip.start,
        "length": clip.length,
        "offset": clip.offset,
        "muted": clip.muted,
    })
}

fn parse_start(opts: &Opts) -> Result<Option<f64>, CliError> {
    match values::opt_f64(opts, "start")? {
        None => Ok(None),
        Some(value) if value >= 0.0 => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--start must be >= 0").with_field("start")),
    }
}

fn parse_offset(opts: &Opts) -> Result<Option<f64>, CliError> {
    match values::opt_f64(opts, "offset")? {
        None => Ok(None),
        Some(value) if value >= 0.0 => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--offset must be >= 0").with_field("offset")),
    }
}

fn parse_length(opts: &Opts) -> Result<LengthArg, CliError> {
    match opts.get("length") {
        None => Ok(LengthArg::Unset),
        Some(raw) if raw.eq_ignore_ascii_case("auto") => Ok(LengthArg::Auto),
        Some(raw) => match raw.parse::<f64>() {
            Ok(value) if value.is_finite() && value > 0.0 => Ok(LengthArg::Fixed(value)),
            _ => Err(CliError::validation("--length must be a finite number > 0 or \"auto\"")
                .with_field("length")),
        },
    }
}
