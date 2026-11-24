use std::path::Path;

use mihray::midi;
use mihray::project::{self, Project, Scene};
use serde_json::{json, Value};

use crate::args::Invocation;
use crate::error::CliError;
use crate::project_io;

pub fn run(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    let absolute = project_io::absolute(&project_path);
    let (exists, project) = match project_io::load_optional(&project_path)? {
        Some(project) => (true, project),
        None => (false, Project::default()),
    };

    let tracks: Vec<Value> = project
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let scenes: Vec<Value> = track
                .scenes
                .iter()
                .enumerate()
                .map(|(scene_index, scene)| scene_info(&project_path, scene_index, scene))
                .collect();
            json!({
                "index": index,
                "name": track.name,
                "program": track.program,
                "volume": project_io::f32_json(track.volume),
                "muted": track.muted,
                "scenes": scenes,
            })
        })
        .collect();

    Ok(json!({
        "ok": true,
        "command": "info",
        "exists": exists,
        "path": absolute.display().to_string(),
        "soundfont": project.soundfont,
        "loop": project.loop_playback,
        "tracks": tracks,
    }))
}

fn scene_info(project_path: &Path, scene_index: usize, scene: &Scene) -> Value {
    let path = project::resolve(project_path, &scene.file);
    let (file_exists, note_count, duration, file_error) = match midi::parse_file(&path) {
        Ok(parsed) => (true, parsed.notes.len(), parsed.duration, None),
        Err(error) => {
            if path.exists() {
                (true, 0, 0.0, Some(error))
            } else {
                (false, 0, 0.0, None)
            }
        }
    };

    let mut info = json!({
        "index": scene_index,
        "name": scene.name,
        "file": scene.file,
        "start": project_io::f32_json(scene.start),
        "note_count": note_count,
        "duration": duration,
        "file_exists": file_exists,
    });
    if let Some(error) = file_error {
        info["file_error"] = Value::String(error);
    }
    info
}
