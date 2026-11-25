use crate::args::{Command, Opts};
use crate::error::CliError;

pub fn validate_requirements(command: Command, opts: &Opts) -> Result<(), CliError> {
    match command {
        Command::NotesGet | Command::NotesClear => {
            opts.require("track")?;
            opts.require("scene")?;
        }
        Command::NotesTranspose => {
            opts.require("track")?;
            opts.require("scene")?;
            opts.require("semitones")?;
        }
        Command::NotesSet | Command::NotesAdd => {
            opts.require("track")?;
            opts.require("scene")?;
            if opts.has("notes") == opts.has("notes-file") {
                return Err(CliError::usage(
                    "use exactly one of --notes or --notes-file",
                ));
            }
        }
        Command::SceneAdd => {
            opts.require("track")?;
        }
        Command::SceneSet => {
            opts.require("track")?;
            opts.require("scene")?;
            if !opts.has("name") && !opts.has("file") && !opts.has("start") {
                return Err(CliError::usage(
                    "scene set requires at least one of --name, --file, --start",
                ));
            }
        }
        Command::SceneDelete => {
            opts.require("track")?;
            opts.require("scene")?;
        }
        Command::TrackSet => {
            opts.require("track")?;
            if !opts.has("name")
                && !opts.has("program")
                && !opts.has("volume")
                && !opts.has("muted")
                && !opts.has("solo")
            {
                return Err(CliError::usage(
                    "track set requires at least one of --name, --program, --volume, --muted, --solo",
                ));
            }
        }
        Command::TrackDelete => {
            opts.require("track")?;
        }
        Command::ProjectSet => {
            if !opts.has("loop") && !opts.has("soundfont") && !opts.has("bpm") && !opts.has("key") {
                return Err(CliError::usage(
                    "project set requires at least one of --loop, --soundfont, --bpm, --key",
                ));
            }
        }
        Command::Export => {
            opts.require("output")?;
        }
        Command::ScoreCheck => {
            opts.require("input")?;
        }
        Command::ScoreApply => {
            opts.require("input")?;
            opts.require("track")?;
            opts.require("scene")?;
        }
        Command::ScoreRender => {
            opts.require("input")?;
            opts.require("output")?;
        }
        Command::Info | Command::Schema | Command::TrackAdd => {}
    }
    Ok(())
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
