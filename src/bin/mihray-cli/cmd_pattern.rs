use std::path::{Path, PathBuf};

use mihray::midi;
use mihray::project::{self, Pattern, Project};
use serde_json::{json, Value};

use crate::args::{Invocation, Opts};
use crate::error::CliError;
use crate::project_io;
use crate::selectors;

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;

    let id = selectors::smallest_unused_id(project.patterns.iter().map(|pattern| pattern.id));
    let name = resolve_name(&project, &invocation.opts, None)?;
    let (file, resolved, created) = resolve_file(
        &project,
        &project_path,
        id,
        invocation.opts.get("file"),
        project.bpm,
    )?;

    let index = project.patterns.len();
    project.patterns.push(Pattern { id, name, file });

    if let Err(error) = project_io::save(&project_path, &project) {
        if created {
            let _ = std::fs::remove_file(&resolved);
        }
        return Err(error);
    }

    Ok(json!({
        "ok": true,
        "command": "pattern.add",
        "pattern": pattern_view(index, &project.patterns[index]),
        "changed": true,
    }))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_pattern(&project, invocation.opts.require("pattern")?)?;

    let mut changed = false;
    if invocation.opts.has("name") {
        let name = resolve_name(&project, &invocation.opts, Some(index))?;
        if project.patterns[index].name != name {
            project.patterns[index].name = name;
            changed = true;
        }
    }
    if let Some(file) = invocation.opts.get("file") {
        if file.trim().is_empty() {
            return Err(CliError::validation("--file must not be empty").with_field("file"));
        }
        let resolved = project_io::pattern_path(&project_path, file);
        if mihray::project::pattern_referenced(&project, &project_path, &resolved, Some(index)) {
            return Err(CliError::conflict(format!(
                "file {file:?} is already referenced by another pattern"
            ))
            .with_details(json!({ "file": file })));
        }
        if project.patterns[index].file != file {
            project.patterns[index].file = file.to_owned();
            changed = true;
        }
    }

    if changed {
        project_io::save(&project_path, &project)?;
    }

    Ok(json!({
        "ok": true,
        "command": "pattern.set",
        "pattern": pattern_view(index, &project.patterns[index]),
        "changed": changed,
    }))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_required(&project_path)?;
    let index = selectors::resolve_pattern(&project, invocation.opts.require("pattern")?)?;

    let removed = project.patterns.remove(index);
    let mut removed_clips = 0usize;
    for track in &mut project.tracks {
        let before = track.clips.len();
        track.clips.retain(|clip| clip.pattern != removed.id);
        removed_clips += before - track.clips.len();
    }
    project_io::save(&project_path, &project)?;

    Ok(json!({
        "ok": true,
        "command": "pattern.delete",
        "pattern": pattern_view(index, &removed),
        "removed_clips": removed_clips,
        "changed": true,
    }))
}

fn pattern_view(index: usize, pattern: &Pattern) -> Value {
    json!({
        "index": index,
        "id": pattern.id,
        "name": pattern.name,
        "file": pattern.file,
    })
}

fn resolve_name(project: &Project, opts: &Opts, skip: Option<usize>) -> Result<String, CliError> {
    match opts.get("name") {
        Some(name) => {
            if name.is_empty() {
                return Err(CliError::validation("--name must not be empty").with_field("name"));
            }
            let duplicates: Vec<usize> = project
                .patterns
                .iter()
                .enumerate()
                .filter(|(index, pattern)| Some(*index) != skip && pattern.name == name)
                .map(|(index, _)| index)
                .collect();
            if !duplicates.is_empty() {
                return Err(CliError::conflict(format!(
                    "pattern name {name:?} is already used"
                ))
                .with_details(json!({ "name": name, "matches": duplicates })));
            }
            Ok(name.to_owned())
        }
        None => {
            let existing: Vec<String> = project
                .patterns
                .iter()
                .map(|pattern| pattern.name.clone())
                .collect();
            Ok(selectors::smallest_unique_name("Pattern", &existing))
        }
    }
}

fn resolve_file(
    project: &Project,
    project_path: &Path,
    pattern_id: u32,
    requested: Option<&str>,
    bpm: f64,
) -> Result<(String, PathBuf, bool), CliError> {
    if let Some(file) = requested {
        if file.trim().is_empty() {
            return Err(CliError::validation("--file must not be empty").with_field("file"));
        }
        let resolved = project_io::pattern_path(project_path, file);
        if mihray::project::pattern_referenced(project, project_path, &resolved, None) {
            return Err(CliError::conflict(format!(
                "file {file:?} is already referenced by another pattern"
            ))
            .with_details(json!({ "file": file })));
        }
        let created = if resolved.exists() {
            false
        } else {
            create_empty_midi(&resolved, bpm)?;
            true
        };
        return Ok((file.to_owned(), resolved, created));
    }

    let mut attempt = 0usize;
    loop {
        let candidate = project::pattern_file_name(pattern_id as usize, attempt);
        let resolved = project_io::pattern_path(project_path, &candidate);
        if !resolved.exists()
            && !mihray::project::pattern_referenced(project, project_path, &resolved, None)
        {
            create_empty_midi(&resolved, bpm)?;
            return Ok((candidate, resolved, true));
        }
        attempt += 1;
        if attempt > 10_000 {
            return Err(CliError::internal("unable to find a unique pattern file name"));
        }
    }
}

fn create_empty_midi(path: &Path, bpm: f64) -> Result<(), CliError> {
    project::ensure_parent_dir(path).map_err(CliError::io)?;
    midi::write_notes(path, &[], bpm, 480).map_err(CliError::io)
}
