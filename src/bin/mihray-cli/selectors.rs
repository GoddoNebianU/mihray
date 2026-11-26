use std::collections::HashSet;

use mihray::project::{Project, Track, MAX_CHANNELS};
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

pub fn resolve_channel(project: &Project, raw: &str) -> Result<usize, CliError> {
    let names: Vec<&str> = project
        .channels
        .iter()
        .map(|channel| channel.name.as_str())
        .collect();
    resolve_by_selector("channel", raw, &names)
}

pub fn resolve_pattern(project: &Project, raw: &str) -> Result<usize, CliError> {
    let names: Vec<&str> = project
        .patterns
        .iter()
        .map(|pattern| pattern.name.as_str())
        .collect();
    resolve_by_selector("pattern", raw, &names)
}

pub fn resolve_track(project: &Project, raw: &str) -> Result<usize, CliError> {
    let names: Vec<&str> = project
        .tracks
        .iter()
        .map(|track| track.name.as_str())
        .collect();
    resolve_by_selector("track", raw, &names)
}

/// `--clip` is a 0-based index within its track; clips have no names.
pub fn resolve_clip(track: &Track, raw: &str) -> Result<usize, CliError> {
    let count = track.clips.len();
    match raw.parse::<usize>() {
        Ok(index) if index < count => Ok(index),
        _ => Err(CliError::not_found(format!(
            "clip selector {raw:?} is not a valid index; track has {count} clip(s)"
        ))
        .with_details(json!({ "selector": raw, "available": count }))),
    }
}

fn resolve_by_selector(kind: &str, raw: &str, names: &[&str]) -> Result<usize, CliError> {
    match parse(raw) {
        Selector::Index(index) => {
            if index < names.len() {
                Ok(index)
            } else {
                Err(CliError::not_found(format!(
                    "{kind} index {index} out of range; project has {} {kind}(s)",
                    names.len()
                ))
                .with_details(json!({ "selector": raw, "available": names })))
            }
        }
        Selector::Name(name) => {
            let matches: Vec<usize> = names
                .iter()
                .enumerate()
                .filter(|(_, candidate)| **candidate == name)
                .map(|(index, _)| index)
                .collect();
            match matches.as_slice() {
                [] => Err(CliError::not_found(format!("no {kind} named {name:?}")).with_details(
                    json!({ "selector": raw, "name": name, "available": names }),
                )),
                [index] => Ok(*index),
                _ => Err(CliError::conflict(format!(
                    "{kind} name {name:?} is ambiguous; {} matches",
                    matches.len()
                ))
                .with_details(json!({ "selector": raw, "name": name, "matches": matches }))),
            }
        }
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

pub fn smallest_unused_id(ids: impl IntoIterator<Item = u32>) -> u32 {
    let used: HashSet<u32> = ids.into_iter().collect();
    let mut candidate = 0u32;
    while used.contains(&candidate) {
        candidate = candidate.saturating_add(1);
    }
    candidate
}

pub fn smallest_free_midi_channel(project: &Project) -> Option<u8> {
    let mut used = [false; MAX_CHANNELS];
    for channel in &project.channels {
        let slot = channel.midi_channel as usize;
        if slot < MAX_CHANNELS {
            used[slot] = true;
        }
    }
    (0..MAX_CHANNELS)
        .find(|&candidate| !used[candidate])
        .map(|candidate| candidate as u8)
}
