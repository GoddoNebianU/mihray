use std::collections::{HashMap, HashSet};

use mihray::arrangement;
use mihray::midi::{self, ParsedMidi};
use mihray::project::{self, Project};
use serde_json::{json, Map, Value};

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

    let bpm = if project.bpm.is_finite() && project.bpm > 0.0 {
        project.bpm
    } else {
        project::DEFAULT_BPM
    };

    let mut parsed_by_id: HashMap<u32, ParsedMidi> = HashMap::new();
    let mut pattern_views: Vec<Value> = Vec::with_capacity(project.patterns.len());
    for (index, pattern) in project.patterns.iter().enumerate() {
        let path = project_io::pattern_path(&project_path, &pattern.file);
        let mut note_count = 0usize;
        let mut notes_by_channel = Map::new();
        let mut file_exists = false;
        let mut file_error: Option<String> = None;
        match midi::parse_file(&path) {
            Ok(parsed) => {
                file_exists = true;
                note_count = parsed.notes.len();
                let mut counts: HashMap<u8, usize> = HashMap::new();
                for note in &parsed.notes {
                    *counts.entry(note.channel).or_insert(0) += 1;
                }
                let mut ordered: Vec<(u8, usize)> = counts.into_iter().collect();
                ordered.sort_by_key(|(channel, _)| *channel);
                for (channel, count) in ordered {
                    notes_by_channel.insert(channel.to_string(), json!(count));
                }
                parsed_by_id.insert(pattern.id, parsed);
            }
            Err(error) => {
                if path.exists() {
                    file_exists = true;
                    file_error = Some(error);
                }
            }
        }
        let mut view = json!({
            "index": index,
            "id": pattern.id,
            "name": pattern.name,
            "file": pattern.file,
            "file_exists": file_exists,
            "note_count": note_count,
            "notes_by_channel": Value::Object(notes_by_channel),
        });
        if let Some(error) = file_error {
            view["file_error"] = Value::String(error);
        }
        pattern_views.push(view);
    }

    let duration_beats = arrangement::timeline_end_beats(&project, &parsed_by_id);
    let duration = duration_beats * 60.0 / bpm;

    let known_channels: HashSet<u8> = project
        .channels
        .iter()
        .map(|channel| channel.midi_channel)
        .collect();
    let mut orphan_notes = 0usize;
    for parsed in parsed_by_id.values() {
        for note in &parsed.notes {
            if !known_channels.contains(&note.channel) {
                orphan_notes += 1;
            }
        }
    }

    let channels: Vec<Value> = project
        .channels
        .iter()
        .enumerate()
        .map(|(index, channel)| {
            json!({
                "index": index,
                "id": channel.id,
                "name": channel.name,
                "midi_channel": channel.midi_channel,
                "program": channel.program,
                "volume": project_io::f32_json(channel.volume),
                "pan": project_io::f32_json(channel.pan),
                "muted": channel.muted,
                "solo": channel.solo,
                "articulation": channel.articulation.label(),
            })
        })
        .collect();

    let pattern_index_by_id: HashMap<u32, usize> = project
        .patterns
        .iter()
        .enumerate()
        .map(|(index, pattern)| (pattern.id, index))
        .collect();
    let pattern_name_by_id: HashMap<u32, &str> = project
        .patterns
        .iter()
        .map(|pattern| (pattern.id, pattern.name.as_str()))
        .collect();

    let tracks: Vec<Value> = project
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let clips: Vec<Value> = track
                .clips
                .iter()
                .enumerate()
                .map(|(clip_index, clip)| {
                    json!({
                        "index": clip_index,
                        "pattern_id": clip.pattern,
                        "pattern_index": pattern_index_by_id.get(&clip.pattern),
                        "pattern_name": pattern_name_by_id.get(&clip.pattern).copied(),
                        "start": clip.start,
                        "length": clip.length,
                        "offset": clip.offset,
                        "muted": clip.muted,
                    })
                })
                .collect();
            json!({
                "index": index,
                "id": track.id,
                "name": track.name,
                "muted": track.muted,
                "solo": track.solo,
                "linked_channel": track.linked_channel,
                "clips": clips,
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
        "bpm": project.bpm,
        "key": project.key,
        "duration": duration,
        "channels": channels,
        "patterns": pattern_views,
        "tracks": tracks,
        "orphan_notes": orphan_notes,
    }))
}
