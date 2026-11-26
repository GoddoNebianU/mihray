use mihray::midi;
use mihray::project::{
    clamp_program_for_channel, Channel, Project, MAX_CHANNELS,
};
use serde_json::{json, Value};

use crate::args::{Invocation, Opts};
use crate::error::CliError;
use crate::notes_io;
use crate::project_io;
use crate::selectors;
use crate::values;

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    if project.channels.len() >= MAX_CHANNELS {
        return Err(CliError::validation(format!(
            "maximum of {MAX_CHANNELS} channels reached"
        ))
        .with_details(json!({ "max_channels": MAX_CHANNELS })));
    }

    let midi_channel = match values::opt_i64(&invocation.opts, "midi-channel")? {
        Some(value) => {
            let midi_channel = parse_midi_channel(value)?;
            if project
                .channels
                .iter()
                .any(|channel| channel.midi_channel == midi_channel)
            {
                return Err(CliError::conflict(format!(
                    "MIDI channel {midi_channel} is already used"
                ))
                .with_details(json!({ "midi_channel": midi_channel })));
            }
            midi_channel
        }
        None => selectors::smallest_free_midi_channel(&project).ok_or_else(|| {
            CliError::validation(format!("maximum of {MAX_CHANNELS} channels reached"))
        })?,
    };

    let name = resolve_name(&project, &invocation.opts, None)?;
    let program = match values::opt_i64(&invocation.opts, "program")? {
        Some(value) => parse_program(value, midi_channel)?,
        None => 0,
    };
    let volume = resolve_volume(&invocation.opts)?.unwrap_or(0.8);
    let pan = resolve_pan(&invocation.opts)?.unwrap_or(0.0);
    let muted = values::opt_bool(&invocation.opts, "muted")?.unwrap_or(false);
    let solo = values::opt_bool(&invocation.opts, "solo")?.unwrap_or(false);
    let articulation = values::opt_articulation(&invocation.opts)?.unwrap_or_default();

    let id = selectors::smallest_unused_id(project.channels.iter().map(|channel| channel.id));
    let index = project.channels.len();
    project.channels.push(Channel {
        id,
        name,
        midi_channel,
        program,
        volume,
        pan,
        muted,
        solo,
        articulation,
    });
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "channel.add",
        "channel": channel_view(index, &project.channels[index]),
        "changed": true,
    }))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_channel(&project, invocation.opts.require("channel")?)?;

    // Parse and validate every requested field before touching any MIDI file:
    // a rejected command must not leave notes rewritten with the project
    // metadata unchanged.
    let new_midi = values::opt_i64(&invocation.opts, "midi-channel")?
        .map(parse_midi_channel)
        .transpose()?;
    let final_midi = new_midi.unwrap_or(project.channels[index].midi_channel);
    let new_name = if invocation.opts.has("name") {
        Some(resolve_name(&project, &invocation.opts, Some(index))?)
    } else {
        None
    };
    let new_program = match values::opt_i64(&invocation.opts, "program")? {
        Some(value) => Some(parse_program(value, final_midi)?),
        None => None,
    };
    let new_volume = resolve_volume(&invocation.opts)?;
    let new_pan = resolve_pan(&invocation.opts)?;
    let new_muted = values::opt_bool(&invocation.opts, "muted")?;
    let new_solo = values::opt_bool(&invocation.opts, "solo")?;
    let new_articulation = values::opt_articulation(&invocation.opts)?;

    let mut changed = false;
    let mut rewritten_notes = 0usize;

    if let Some(new_midi) = new_midi {
        let old_midi = project.channels[index].midi_channel;
        if new_midi != old_midi {
            if project
                .channels
                .iter()
                .enumerate()
                .any(|(other, channel)| other != index && channel.midi_channel == new_midi)
            {
                return Err(CliError::conflict(format!(
                    "MIDI channel {new_midi} is already used"
                ))
                .with_details(json!({ "midi_channel": new_midi })));
            }
            rewritten_notes = rewrite_channel_notes(&project, &project_path, old_midi, new_midi)?;
            project.channels[index].midi_channel = new_midi;
            project.channels[index].program =
                clamp_program_for_channel(new_midi, project.channels[index].program);
            changed = true;
        }
    }

    if let Some(name) = new_name {
        if project.channels[index].name != name {
            project.channels[index].name = name;
            changed = true;
        }
    }
    if let Some(program) = new_program {
        if project.channels[index].program != program {
            project.channels[index].program = program;
            changed = true;
        }
    }
    if let Some(volume) = new_volume {
        if project.channels[index].volume != volume {
            project.channels[index].volume = volume;
            changed = true;
        }
    }
    if let Some(pan) = new_pan {
        if project.channels[index].pan != pan {
            project.channels[index].pan = pan;
            changed = true;
        }
    }
    if let Some(muted) = new_muted {
        if project.channels[index].muted != muted {
            project.channels[index].muted = muted;
            changed = true;
        }
    }
    if let Some(solo) = new_solo {
        if project.channels[index].solo != solo {
            project.channels[index].solo = solo;
            changed = true;
        }
    }
    if let Some(articulation) = new_articulation {
        if project.channels[index].articulation != articulation {
            project.channels[index].articulation = articulation;
            changed = true;
        }
    }

    if changed {
        project_io::save(&project_path, &project)?;
    }

    Ok(json!({
        "ok": true,
        "command": "channel.set",
        "channel": channel_view(index, &project.channels[index]),
        "rewritten_notes": rewritten_notes,
        "changed": changed,
    }))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_channel(&project, invocation.opts.require("channel")?)?;

    let removed = project.channels.remove(index);
    for track in &mut project.tracks {
        if track.linked_channel == Some(removed.id) {
            track.linked_channel = None;
        }
    }
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "channel.delete",
        "channel": channel_view(index, &removed),
        "changed": true,
    }))
}

fn channel_view(index: usize, channel: &Channel) -> Value {
    json!({
        "index": index,
        "id": channel.id,
        "name": channel.name,
        "midi_channel": channel.midi_channel,
        "program": channel.program,
        "volume": project_io::f32_json(channel.volume),
        "pan": project_io::f32_json(channel.pan),
        "muted": channel.muted,
        "solo": channel.solo,
        "articulation": channel.articulation.label(),
    })
}

fn rewrite_channel_notes(
    project: &Project,
    project_path: &std::path::Path,
    old_midi: u8,
    new_midi: u8,
) -> Result<usize, CliError> {
    let bpm = project.bpm;
    let mut rewritten = 0usize;
    for pattern in &project.patterns {
        let path = project_io::pattern_path(project_path, &pattern.file);
        if !path.exists() {
            continue;
        }
        let mut parsed = midi::parse_file(&path).map_err(CliError::io)?;
        let mut count = 0usize;
        for note in &mut parsed.notes {
            if note.channel == old_midi {
                note.channel = new_midi;
                count += 1;
            }
        }
        if count > 0 {
            notes_io::sort(&mut parsed.notes);
            midi::write_notes(&path, &parsed.notes, bpm, parsed.ppq).map_err(CliError::io)?;
            rewritten += count;
        }
    }
    Ok(rewritten)
}

fn resolve_name(project: &Project, opts: &Opts, skip: Option<usize>) -> Result<String, CliError> {
    match opts.get("name") {
        Some(name) => {
            if name.is_empty() {
                return Err(CliError::validation("--name must not be empty").with_field("name"));
            }
            let duplicates: Vec<usize> = project
                .channels
                .iter()
                .enumerate()
                .filter(|(index, channel)| Some(*index) != skip && channel.name == name)
                .map(|(index, _)| index)
                .collect();
            if !duplicates.is_empty() {
                return Err(CliError::conflict(format!(
                    "channel name {name:?} is already used"
                ))
                .with_details(json!({ "name": name, "matches": duplicates })));
            }
            Ok(name.to_owned())
        }
        None => {
            let existing: Vec<String> = project
                .channels
                .iter()
                .map(|channel| channel.name.clone())
                .collect();
            Ok(selectors::smallest_unique_name("Channel", &existing))
        }
    }
}

fn parse_midi_channel(value: i64) -> Result<u8, CliError> {
    if (0..=15).contains(&value) {
        Ok(value as u8)
    } else {
        Err(CliError::validation("--midi-channel must be in 0..=15")
            .with_field("midi-channel"))
    }
}

fn parse_program(value: i64, midi_channel: u8) -> Result<u8, CliError> {
    if !(0..=127).contains(&value) {
        return Err(CliError::validation(format!(
            "--program must be in 0..=127 for MIDI channel {midi_channel}"
        ))
        .with_details(json!({ "program": value, "channel": midi_channel })));
    }
    if midi_channel == 9 && value > 8 {
        return Err(CliError::validation(
            "MIDI channel 9 is GM channel 10 (drums); --program must be in 0..=8",
        )
        .with_details(json!({ "program": value, "channel": midi_channel })));
    }
    Ok(value as u8)
}

fn resolve_volume(opts: &Opts) -> Result<Option<f32>, CliError> {
    match values::opt_f32(opts, "volume")? {
        None => Ok(None),
        Some(value) if (0.0..=1.0).contains(&value) => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--volume must be in 0..=1").with_field("volume")),
    }
}

fn resolve_pan(opts: &Opts) -> Result<Option<f32>, CliError> {
    match values::opt_f32(opts, "pan")? {
        None => Ok(None),
        Some(value) if (-1.0..=1.0).contains(&value) => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--pan must be in -1..=1").with_field("pan")),
    }
}
