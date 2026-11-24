use serde_json::{json, Value};

use crate::args::{self, Invocation};
use crate::error::CliError;
use crate::project_io;

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    if !invocation.opts.has("loop") && !invocation.opts.has("soundfont") {
        return Err(CliError::usage(
            "project set requires at least one of --loop, --soundfont",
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

    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "project.set",
        "loop": project.loop_playback,
        "soundfont": project.soundfont,
        "changed": changed,
    }))
}
