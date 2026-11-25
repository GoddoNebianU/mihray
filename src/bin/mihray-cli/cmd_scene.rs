use std::path::{Path, PathBuf};

use mihray::midi;
use mihray::project::{self, Project, Scene, Track};
use serde_json::{json, Value};

use crate::args::{self, Invocation, Opts};
use crate::error::CliError;
use crate::project_io;
use crate::selectors;

pub fn add(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let name = resolve_scene_name(&project.tracks[track_index], &invocation.opts)?;
    let start = scene_start(&invocation.opts)?.unwrap_or(0.0);
    let scene_index = project.tracks[track_index].scenes.len();
    let (file, resolved, created) = resolve_scene_file(
        &project,
        &project_path,
        track_index,
        scene_index,
        &invocation.opts,
        project.bpm,
    )?;

    project.tracks[track_index].scenes.push(Scene {
        name,
        file,
        start,
    });

    if let Err(error) = project_io::save(&project_path, &project) {
        if created {
            let _ = std::fs::remove_file(&resolved);
        }
        return Err(error);
    }

    let track = &project.tracks[track_index];
    let scene = &track.scenes[scene_index];
    Ok(scene_payload(
        "scene.add",
        track_index,
        track,
        scene_index,
        scene,
        Some(true),
    ))
}

pub fn set(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let scene_index =
        selectors::resolve_scene(&project.tracks[track_index], invocation.opts.require("scene")?)?;

    if !invocation.opts.has("name")
        && !invocation.opts.has("file")
        && !invocation.opts.has("start")
    {
        return Err(CliError::usage(
            "scene set requires at least one of --name, --file, --start",
        ));
    }

    let mut changed = false;
    if let Some(name) = invocation.opts.get("name") {
        if name.is_empty() {
            return Err(CliError::validation("--name must not be empty").with_field("name"));
        }
        let duplicates: Vec<usize> = project.tracks[track_index]
            .scenes
            .iter()
            .enumerate()
            .filter(|(index, scene)| *index != scene_index && scene.name == name)
            .map(|(index, _)| index)
            .collect();
        if !duplicates.is_empty() {
            return Err(CliError::conflict(format!(
                "scene name {name:?} already exists in track"
            ))
            .with_details(json!({ "name": name, "matches": duplicates })));
        }
        if project.tracks[track_index].scenes[scene_index].name != name {
            project.tracks[track_index].scenes[scene_index].name = name.to_owned();
            changed = true;
        }
    }

    if let Some(file) = invocation.opts.get("file") {
        if file.trim().is_empty() {
            return Err(CliError::validation("--file must not be empty").with_field("file"));
        }
        let resolved = project_io::scene_path(&project_path, file);
        if project_io::scene_referenced(
            &project,
            &project_path,
            &resolved,
            Some((track_index, scene_index)),
        ) {
            return Err(CliError::conflict(format!(
                "file {file:?} is already referenced by another scene"
            ))
            .with_details(json!({ "file": file })));
        }
        if project.tracks[track_index].scenes[scene_index].file != file {
            project.tracks[track_index].scenes[scene_index].file = file.to_owned();
            changed = true;
        }
    }

    if let Some(start) = scene_start(&invocation.opts)? {
        let current = project.tracks[track_index].scenes[scene_index].start;
        if current != start {
            project.tracks[track_index].scenes[scene_index].start = start;
            changed = true;
        }
    }

    project_io::save(&project_path, &project)?;
    let track = &project.tracks[track_index];
    let scene = &track.scenes[scene_index];
    Ok(scene_payload(
        "scene.set",
        track_index,
        track,
        scene_index,
        scene,
        Some(changed),
    ))
}

pub fn delete(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let _lock = project_io::lock(&project_path)?;
    let mut project = project_io::load_or_default(&project_path)?;
    let track_index = selectors::resolve_track(&project, invocation.opts.require("track")?)?;
    let scene_index =
        selectors::resolve_scene(&project.tracks[track_index], invocation.opts.require("scene")?)?;

    let scene = project.tracks[track_index].scenes.remove(scene_index);
    project_io::save(&project_path, &project)?;

    let track = &project.tracks[track_index];
    Ok(scene_payload(
        "scene.delete",
        track_index,
        track,
        scene_index,
        &scene,
        Some(true),
    ))
}

fn resolve_scene_name(track: &Track, opts: &Opts) -> Result<String, CliError> {
    match opts.get("name") {
        Some(name) => {
            if name.is_empty() {
                return Err(CliError::validation("--name must not be empty").with_field("name"));
            }
            let duplicates: Vec<usize> = track
                .scenes
                .iter()
                .enumerate()
                .filter(|(_, scene)| scene.name == name)
                .map(|(index, _)| index)
                .collect();
            if !duplicates.is_empty() {
                return Err(CliError::conflict(format!(
                    "scene name {name:?} already exists in track"
                ))
                .with_details(json!({ "name": name, "matches": duplicates })));
            }
            Ok(name.to_owned())
        }
        None => {
            let existing: Vec<String> = track.scenes.iter().map(|scene| scene.name.clone()).collect();
            Ok(selectors::smallest_unique_name("Scene", &existing))
        }
    }
}

fn scene_start(opts: &Opts) -> Result<Option<f32>, CliError> {
    match args::opt_f32(opts, "start")? {
        None => Ok(None),
        Some(value) if value >= 0.0 => Ok(Some(value)),
        Some(_) => Err(CliError::validation("--start must be >= 0").with_field("start")),
    }
}

fn resolve_scene_file(
    project: &Project,
    project_path: &Path,
    track_index: usize,
    scene_index: usize,
    opts: &Opts,
    bpm: f64,
) -> Result<(String, PathBuf, bool), CliError> {
    if let Some(file) = opts.get("file") {
        if file.trim().is_empty() {
            return Err(CliError::validation("--file must not be empty").with_field("file"));
        }
        let resolved = project_io::scene_path(project_path, file);
        if project_io::scene_referenced(project, project_path, &resolved, None) {
            return Err(CliError::conflict(format!(
                "file {file:?} is already referenced by another scene"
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
        let candidate = project::scene_file_name(track_index, scene_index, attempt);
        let resolved = project_io::scene_path(project_path, &candidate);
        if !resolved.exists() && !project_io::scene_referenced(project, project_path, &resolved, None)
        {
            create_empty_midi(&resolved, bpm)?;
            return Ok((candidate, resolved, true));
        }
        attempt += 1;
        if attempt > 10_000 {
            return Err(CliError::internal("unable to find a unique scene file name"));
        }
    }
}

fn create_empty_midi(path: &Path, bpm: f64) -> Result<(), CliError> {
    midi::write_notes(path, &[], bpm, 480).map_err(CliError::io)
}

fn scene_payload(
    command: &str,
    track_index: usize,
    track: &Track,
    scene_index: usize,
    scene: &Scene,
    changed: Option<bool>,
) -> Value {
    let mut payload = json!({
        "ok": true,
        "command": command,
        "track": { "index": track_index, "name": track.name },
        "scene": {
            "index": scene_index,
            "name": scene.name,
            "file": scene.file,
            "start": project_io::f32_json(scene.start),
        },
    });
    if let Some(changed) = changed {
        payload["changed"] = json!(changed);
    }
    payload
}
