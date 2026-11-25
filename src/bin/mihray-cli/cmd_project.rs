use mihray::project;
use serde_json::{json, Value};

use crate::args::{self, Invocation};
use crate::error::CliError;
use crate::project_io;

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    if !invocation.opts.has("loop")
        && !invocation.opts.has("soundfont")
        && !invocation.opts.has("bpm")
        && !invocation.opts.has("key")
    {
        return Err(CliError::usage(
            "project set requires at least one of --loop, --soundfont, --bpm, --key",
        ));
    }

    let mut changed = false;
    if let Some(loop_playback) = args::opt_bool(&invocation.opts, "loop")? {
        if project.loop_playback != loop_playback {
            project.loop_playback = loop_playback;
            changed = true;
        }
    }
    if let Some(soundfont) = invocation.opts.get("soundfont") {
        if soundfont.is_empty() {
            return Err(CliError::validation("--soundfont must not be empty").with_field("soundfont"));
        }
        if project.soundfont.as_str() != soundfont {
            project.soundfont = soundfont.to_owned();
            changed = true;
        }
    }
    if let Some(bpm) = args::opt_f64(&invocation.opts, "bpm")? {
        if !(20.0..=400.0).contains(&bpm) {
            return Err(
                CliError::validation("--bpm must be in 20..=400").with_field("bpm")
            );
        }
        if project.bpm != bpm {
            project.bpm = bpm;
            changed = true;
        }
    }
    if let Some(key) = invocation.opts.get("key") {
        if !project::is_valid_key(key) {
            return Err(CliError::validation(format!(
                "--key must be one of {}",
                project::KEY_SIGNATURES.join(", ")
            ))
            .with_field("key"));
        }
        if project.key != key {
            project.key = key.to_owned();
            changed = true;
        }
    }

    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "project.set",
        "loop": project.loop_playback,
        "soundfont": project.soundfont,
        "bpm": project.bpm,
        "key": project.key,
        "changed": changed,
    }))
}
