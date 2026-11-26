use mihray::project::{Project, Track};
use serde_json::{json, Value};

use crate::args::{Invocation, Opts};
use crate::error::CliError;
use crate::project_io;
use crate::selectors;
use crate::values;

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    let id = selectors::smallest_unused_id(project.tracks.iter().map(|track| track.id));
    let name = resolve_name(&project, &invocation.opts, None)?;
    let muted = values::opt_bool(&invocation.opts, "muted")?.unwrap_or(false);
    let solo = values::opt_bool(&invocation.opts, "solo")?.unwrap_or(false);
    let linked_channel = resolve_linked_channel(&project, &invocation.opts)?;

    let index = project.tracks.len();
    project.tracks.push(Track {
        id,
        name,
        muted,
        solo,
        linked_channel,
        clips: Vec::new(),
    });
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "track.add",
        "track": track_view(index, &project.tracks[index]),
        "changed": true,
    }))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;

    let mut changed = false;
    if invocation.opts.has("name") {
        let name = resolve_name(&project, &invocation.opts, Some(index))?;
        if project.tracks[index].name != name {
            project.tracks[index].name = name;
            changed = true;
        }
    }
    if let Some(muted) = values::opt_bool(&invocation.opts, "muted")? {
        if project.tracks[index].muted != muted {
            project.tracks[index].muted = muted;
            changed = true;
        }
    }
    if let Some(solo) = values::opt_bool(&invocation.opts, "solo")? {
        if project.tracks[index].solo != solo {
            project.tracks[index].solo = solo;
            changed = true;
        }
    }
    if invocation.opts.has("linked-channel") {
        let linked_channel = resolve_linked_channel(&project, &invocation.opts)?;
        if project.tracks[index].linked_channel != linked_channel {
            project.tracks[index].linked_channel = linked_channel;
            changed = true;
        }
    }

    if changed {
        project_io::save(&project_path, &project)?;
    }

    Ok(json!({
        "ok": true,
        "command": "track.set",
        "track": track_view(index, &project.tracks[index]),
        "changed": changed,
    }))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;

    let removed = project.tracks.remove(index);
    let removed_clips = removed.clips.len();
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "track.delete",
        "track": track_view(index, &removed),
        "removed_clips": removed_clips,
        "changed": true,
    }))
}

fn track_view(index: usize, track: &Track) -> Value {
    json!({
        "index": index,
        "id": track.id,
        "name": track.name,
        "muted": track.muted,
        "solo": track.solo,
        "linked_channel": track.linked_channel,
        "clip_count": track.clips.len(),
    })
}

fn resolve_name(project: &Project, opts: &Opts, skip: Option<usize>) -> Result<String, CliError> {
    match opts.get("name") {
        Some(name) => {
            if name.is_empty() {
                return Err(CliError::validation("--name must not be empty").with_field("name"));
            }
            let duplicates: Vec<usize> = project
                .tracks
                .iter()
                .enumerate()
                .filter(|(index, track)| Some(*index) != skip && track.name == name)
                .map(|(index, _)| index)
                .collect();
            if !duplicates.is_empty() {
                return Err(CliError::conflict(format!(
                    "track name {name:?} is already used"
                ))
                .with_details(json!({ "name": name, "matches": duplicates })));
            }
            Ok(name.to_owned())
        }
        None => {
            let existing: Vec<String> = project
                .tracks
                .iter()
                .map(|track| track.name.clone())
                .collect();
            Ok(selectors::smallest_unique_name("Track", &existing))
        }
    }
}

/// Resolve `--linked-channel`; the literal `none` clears the link.
fn resolve_linked_channel(project: &Project, opts: &Opts) -> Result<Option<u32>, CliError> {
    let Some(raw) = opts.get("linked-channel") else {
        return Ok(None);
    };
    if raw.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let index = selectors::resolve_channel(project, raw)?;
    Ok(Some(project.channels[index].id))
}
