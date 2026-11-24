use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use mihray::project::{self, Project, ProjectLock};
use serde_json::Value;

use crate::error::CliError;

pub fn resolve_project_path(argument: Option<&str>) -> PathBuf {
    let raw = match argument {
        Some(value) if !value.is_empty() => value.to_owned(),
        _ => std::env::var("MIHRAY_PROJECT").unwrap_or_default(),
    };
    let path = if raw.is_empty() {
        PathBuf::from("project.json")
    } else {
        PathBuf::from(raw)
    };
    if looks_like_dir(&path) {
        path.join("project.json")
    } else {
        path
    }
}

fn looks_like_dir(path: &Path) -> bool {
    path.is_dir() || path.to_string_lossy().ends_with('/')
}

pub fn absolute(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

pub fn load_optional(path: &Path) -> Result<Option<Project>, CliError> {
    if !path.exists() {
        return Ok(None);
    }
    project::load(path).map(Some).map_err(CliError::io)
}

pub fn load_or_default(path: &Path) -> Result<Project, CliError> {
    Ok(load_optional(path)?.unwrap_or_default())
}

pub fn load_required(path: &Path) -> Result<Project, CliError> {
    load_optional(path)?.ok_or_else(|| {
        CliError::not_found(format!("project {} not found", path.display()))
    })
}

pub fn save(path: &Path, project: &Project) -> Result<(), CliError> {
    project::ensure_parent_dir(path).map_err(CliError::io)?;
    project::save(path, project).map_err(CliError::io)
}

pub fn lock(path: &Path) -> Result<ProjectLock, CliError> {
    let timeout = Duration::from_millis(lock_timeout_millis());
    ProjectLock::acquire_timeout(path, timeout).map_err(|message| {
        if message.contains("工程被占用") {
            CliError::lock_busy(message)
        } else {
            CliError::io(message)
        }
    })
}

fn lock_timeout_millis() -> u64 {
    std::env::var("MIHRAY_LOCK_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(5000)
}

pub fn scene_path(project_path: &Path, file: &str) -> PathBuf {
    project::resolve(project_path, file)
}

pub fn scene_referenced(
    project: &Project,
    project_path: &Path,
    target: &Path,
    skip: Option<(usize, usize)>,
) -> bool {
    for (track_index, track) in project.tracks.iter().enumerate() {
        for (scene_index, scene) in track.scenes.iter().enumerate() {
            if skip == Some((track_index, scene_index)) {
                continue;
            }
            let existing = project::resolve(project_path, &scene.file);
            if same_path(&existing, target) {
                return true;
            }
        }
    }
    false
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => normalize(left) == normalize(right),
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
}

pub fn f32_json(value: f32) -> Value {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "0.0".to_owned());
    serde_json::from_str(&text).unwrap_or_else(|_| Value::from(0.0))
}
