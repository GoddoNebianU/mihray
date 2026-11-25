use mihray::project::{Project, Track, MAX_TRACKS};
use serde_json::{json, Value};

use crate::args::{self, Invocation, Opts};
use crate::error::CliError;
use crate::project_io;
use crate::selectors;

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    if project.tracks.len() >= MAX_TRACKS {
        return Err(CliError::validation(format!(
            "maximum of {MAX_TRACKS} tracks reached"
        ))
        .with_details(json!({ "max_tracks": MAX_TRACKS })));
    }

    let index = project.tracks.len();
    let channel = smallest_unused_channel(&project);
    let name = resolve_name(&project, &invocation.opts, None)?;
    let program = match args::opt_i64(&invocation.opts, "program")? {
        None => 0,
        Some(value) => validate_program(value, channel)?,
    };
    let volume = resolve_volume(&invocation.opts)?.unwrap_or(0.8);
    let muted = args::opt_bool(&invocation.opts, "muted")?.unwrap_or(false);
    let solo = args::opt_bool(&invocation.opts, "solo")?.unwrap_or(false);

    project.tracks.push(Track {
        name,
        program,
        volume,
        muted,
        solo,
        channel: Some(channel),
        scenes: Vec::new(),
    });
    project_io::save(&project_path, &project)?;

    let track = &project.tracks[index];
    Ok(track_payload("track.add", index, track, Some(true)))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;
    let index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;

    if !invocation.opts.has("name")
        && !invocation.opts.has("program")
        && !invocation.opts.has("volume")
        && !invocation.opts.has("muted")
        && !invocation.opts.has("solo")
    {
        return Err(CliError::usage(
            "track set requires at least one of --name, --program, --volume, --muted, --solo",
        ));
    }

    let channel = project.tracks[index].effective_channel(index);
    let mut changed = false;
    if invocation.opts.has("name") {
        let name = resolve_name(&project, &invocation.opts, Some(index))?;
        if project.tracks[index].name != name {
            project.tracks[index].name = name;
            changed = true;
        }
    }
    if let Some(value) = args::opt_i64(&invocation.opts, "program")? {
        let program = validate_program(value, channel)?;
        if project.tracks[index].program != program {
            project.tracks[index].program = program;
            changed = true;
        }
    }
    if let Some(volume) = resolve_volume(&invocation.opts)? {
        if project.tracks[index].volume != volume {
            project.tracks[index].volume = volume;
            changed = true;
        }
    }
    if let Some(muted) = args::opt_bool(&invocation.opts, "muted")? {
        if project.tracks[index].muted != muted {
            project.tracks[index].muted = muted;
            changed = true;
        }
    }
    if let Some(solo) = args::opt_bool(&invocation.opts, "solo")? {
        if project.tracks[index].solo != solo {
            project.tracks[index].solo = solo;
            changed = true;
        }
    }

    project_io::save(&project_path, &project)?;
    let track = &project.tracks[index];
    Ok(track_payload("track.set", index, track, Some(changed)))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;
    let index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;

    let track = project.tracks.remove(index);
    project_io::save(&project_path, &project)?;

    Ok(track_payload("track.delete", index, &track, Some(true)))
}

fn smallest_unused_channel(project: &Project) -> u8 {
    let mut used = [false; 16];
    for (index, track) in project.tracks.iter().enumerate() {
        used[track.effective_channel(index) as usize] = true;
    }
    (0..16)
        .find(|&channel| !used[channel])
        .unwrap_or(0) as u8
}

fn resolve_name(
    project: &Project,
    opts: &Opts,
    skip: Option<usize>,
) -> Result<String, CliError> {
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
            let existing: Vec<String> = project.tracks.iter().map(|track| track.name.clone()).collect();
            Ok(selectors::smallest_unique_name("Track", &existing))
        }
    }
}

fn validate_program(value: i64, channel: u8) -> Result<u8, CliError> {
    if !(0..=127).contains(&value) {
        return Err(CliError::validation(format!(
            "--program must be in 0..=127 for MIDI channel {channel}"
        ))
        .with_details(json!({ "program": value, "channel": channel })));
    }
    if channel == 9 && value > 8 {
        return Err(CliError::validation(
            "MIDI channel 9 is GM channel 10 (drums); --program must be in 0..=8",
        )
        .with_details(json!({ "program": value, "channel": channel })));
    }
    Ok(value as u8)
}

fn resolve_volume(opts: &Opts) -> Result<Option<f32>, CliError> {
    match args::opt_f32(opts, "volume")? {
        None => Ok(None),
        Some(value) if (0.0..=1.0).contains(&value) => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--volume must be in 0..=1").with_field("volume")),
    }
}

fn track_payload(command: &str, index: usize, track: &Track, changed: Option<bool>) -> Value {
    let mut payload = json!({
        "ok": true,
        "command": command,
        "track": {
            "index": index,
            "name": track.name,
            "program": track.program,
            "volume": project_io::f32_json(track.volume),
            "muted": track.muted,
            "solo": track.solo,
            "channel": track.effective_channel(index),
            "scene_count": track.scenes.len(),
        },
    });
    if let Some(changed) = changed {
        payload["changed"] = json!(changed);
    }
    payload
}
