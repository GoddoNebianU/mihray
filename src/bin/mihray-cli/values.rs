use mihray::project::Articulation;

use crate::args::{Command, Opts};
use crate::error::CliError;

pub fn validate_requirements(command: Command, opts: &Opts) -> Result<(), CliError> {
    match command {
        Command::Info
        | Command::Schema
        | Command::ChannelAdd
        | Command::PatternAdd
        | Command::TrackAdd => {}
        Command::ChannelSet => {
            opts.require("channel")?;
            require_one(
                opts,
                &[
                    "name",
                    "midi-channel",
                    "program",
                    "volume",
                    "pan",
                    "muted",
                    "solo",
                    "articulation",
                ],
                "channel set requires at least one of --name, --midi-channel, --program, --volume, --pan, --muted, --solo, --articulation",
            )?;
        }
        Command::ChannelDelete => {
            opts.require("channel")?;
        }
        Command::PatternSet => {
            opts.require("pattern")?;
            require_one(
                opts,
                &["name", "file"],
                "pattern set requires at least one of --name, --file",
            )?;
        }
        Command::PatternDelete => {
            opts.require("pattern")?;
        }
        Command::TrackSet => {
            opts.require("track")?;
            require_one(
                opts,
                &["name", "muted", "solo", "linked-channel"],
                "track set requires at least one of --name, --muted, --solo, --linked-channel",
            )?;
        }
        Command::TrackDelete => {
            opts.require("track")?;
        }
        Command::ClipAdd => {
            opts.require("track")?;
            opts.require("pattern")?;
        }
        Command::ClipSet => {
            opts.require("track")?;
            opts.require("clip")?;
            require_one(
                opts,
                &["pattern", "start", "length", "offset", "muted"],
                "clip set requires at least one of --pattern, --start, --length, --offset, --muted",
            )?;
        }
        Command::ClipDelete => {
            opts.require("track")?;
            opts.require("clip")?;
        }
        Command::NotesGet | Command::NotesClear => {
            opts.require("pattern")?;
        }
        Command::NotesTranspose => {
            opts.require("pattern")?;
            opts.require("semitones")?;
        }
        Command::NotesSet | Command::NotesAdd => {
            opts.require("pattern")?;
            if opts.has("notes") == opts.has("notes-file") {
                return Err(CliError::usage(
                    "use exactly one of --notes or --notes-file",
                ));
            }
        }
        Command::ProjectSet => {
            require_one(
                opts,
                &["loop", "soundfont", "bpm", "key"],
                "project set requires at least one of --loop, --soundfont, --bpm, --key",
            )?;
        }
        Command::Export => {
            opts.require("output")?;
        }
        Command::ScoreCheck => {
            opts.require("input")?;
        }
        Command::ScoreApply => {
            opts.require("pattern")?;
            opts.require("channel")?;
            opts.require("input")?;
        }
        Command::ScoreRender => {
            opts.require("input")?;
            opts.require("output")?;
        }
    }
    Ok(())
}

fn require_one(opts: &Opts, names: &[&str], message: &str) -> Result<(), CliError> {
    if names.iter().any(|name| opts.has(name)) {
        Ok(())
    } else {
        Err(CliError::usage(message))
    }
}

pub fn opt_f64(opts: &Opts, name: &str) -> Result<Option<f64>, CliError> {
    match opts.get(name) {
        None => Ok(None),
        Some(text) => match text.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Some(value)),
            _ => Err(CliError::validation(format!(
                "--{name} must be a finite number"
            ))
            .with_field(name)),
        },
    }
}

pub fn opt_f32(opts: &Opts, name: &str) -> Result<Option<f32>, CliError> {
    match opts.get(name) {
        None => Ok(None),
        Some(text) => match text.parse::<f32>() {
            Ok(value) if value.is_finite() => Ok(Some(value)),
            _ => Err(CliError::validation(format!(
                "--{name} must be a finite number"
            ))
            .with_field(name)),
        },
    }
}

pub fn opt_i64(opts: &Opts, name: &str) -> Result<Option<i64>, CliError> {
    match opts.get(name) {
        None => Ok(None),
        Some(text) => text.parse::<i64>().map(Some).map_err(|_| {
            CliError::validation(format!("--{name} must be an integer")).with_field(name)
        }),
    }
}

pub fn opt_i32(opts: &Opts, name: &str) -> Result<Option<i32>, CliError> {
    match opts.get(name) {
        None => Ok(None),
        Some(text) => text.parse::<i32>().map(Some).map_err(|_| {
            CliError::validation(format!("--{name} must be an integer")).with_field(name)
        }),
    }
}

pub fn opt_bool(opts: &Opts, name: &str) -> Result<Option<bool>, CliError> {
    match opts.get(name) {
        None => Ok(None),
        Some(text) => match text.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(Some(true)),
            "false" | "0" | "no" => Ok(Some(false)),
            _ => Err(CliError::validation(format!(
                "--{name} must be one of true/false/1/0/yes/no"
            ))
            .with_field(name)),
        },
    }
}

/// Parse `--articulation`, rejecting unknown labels instead of silently
/// falling back to sustain. Matching is case-insensitive.
pub fn opt_articulation(opts: &Opts) -> Result<Option<Articulation>, CliError> {
    let Some(raw) = opts.get("articulation") else {
        return Ok(None);
    };
    Articulation::ALL
        .iter()
        .copied()
        .find(|articulation| articulation.label().eq_ignore_ascii_case(raw))
        .map(Some)
        .ok_or_else(|| {
            let labels: Vec<&str> = Articulation::ALL.iter().map(|a| a.label()).collect();
            CliError::validation(format!(
                "--articulation must be one of {}",
                labels.join(", ")
            ))
            .with_details(serde_json::json!({ "field": "articulation", "available": labels }))
        })
}
