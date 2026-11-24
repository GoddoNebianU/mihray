use std::collections::HashSet;

use mihray::project::{Project, Track};
use serde_json::json;

use crate::error::CliError;

pub enum Selector<'a> {
    Index(usize),
    Name(&'a str),
}

pub fn parse(raw: &str) -> Selector<'_> {
    if let Some(name) = raw.strip_prefix('@') {
        return Selector::Name(name);
    }
    if !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Selector::Index(raw.parse::<usize>().unwrap_or(usize::MAX));
    }
    Selector::Name(raw)
}

pub fn resolve_track(project: &Project, raw: &str) -> Result<usize, CliError> {
    match parse(raw) {
        Selector::Index(index) => {
            if index < project.tracks.len() {
                Ok(index)
            } else {
                Err(CliError::not_found(format!(
                    "track index {index} out of range; project has {} track(s)",
                    project.tracks.len()
                ))
                .with_details(json!({
                    "selector": raw,
                    "available": project.tracks.len(),
                })))
            }
        }
        Selector::Name(name) => {
            let matches: Vec<usize> = project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.name == name)
                .map(|(index, _)| index)
                .collect();
            resolve_matches("track", raw, name, &matches)
        }
    }
}

pub fn resolve_scene(track: &Track, raw: &str) -> Result<usize, CliError> {
    match parse(raw) {
        Selector::Index(index) => {
            if index < track.scenes.len() {
                Ok(index)
            } else {
                Err(CliError::not_found(format!(
                    "scene index {index} out of range; track has {} scene(s)",
                    track.scenes.len()
                ))
                .with_details(json!({
                    "selector": raw,
                    "available": track.scenes.len(),
                })))
            }
        }
        Selector::Name(name) => {
            let matches: Vec<usize> = track
                .scenes
                .iter()
                .enumerate()
                .filter(|(_, scene)| scene.name == name)
                .map(|(index, _)| index)
                .collect();
            resolve_matches("scene", raw, name, &matches)
        }
    }
}

fn resolve_matches(
    kind: &str,
    raw: &str,
    name: &str,
    matches: &[usize],
) -> Result<usize, CliError> {
    match matches {
        [] => Err(CliError::not_found(format!("no {kind} named {name:?}")).with_details(
            json!({ "selector": raw, "name": name }),
        )),
        [index] => Ok(*index),
        _ => Err(CliError::conflict(format!(
            "{kind} name {name:?} is ambiguous; {} matches",
            matches.len()
        ))
        .with_details(json!({
            "selector": raw,
            "name": name,
            "matches": matches,
        }))),
    }
}

pub fn smallest_unique_name(prefix: &str, existing: &[String]) -> String {
    let taken: HashSet<&str> = existing.iter().map(String::as_str).collect();
    let mut number: u64 = 1;
    loop {
        let candidate = format!("{prefix} {number}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
        number += 1;
    }
}
