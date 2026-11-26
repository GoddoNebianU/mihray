use super::{
    build_events, channel_settings, export_project, timeline_end, AudioFormat, ExportOptions,
    Snapshot, DEFAULT_SAMPLE_RATE,
};
use crate::midi::{self, MidiNote, NoteEvent, ParsedMidi};
use crate::project::{
    self, Articulation, Channel, Clip, Pattern, Project, Track, DEFAULT_SOUNDFONT,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "mihray-render-{}-{}-{}",
        std::process::id(),
        nanos,
        tag
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn note(channel: u8, key: u8, start: f64, length: f64) -> MidiNote {
    MidiNote {
        channel,
        key,
        velocity: 100,
        start,
        length,
    }
}

fn channel(id: u32, name: &str, midi_channel: u8) -> Channel {
    Channel {
        id,
        name: name.to_owned(),
        midi_channel,
        ..Channel::default()
    }
}

fn pattern(id: u32, name: &str, file: &str) -> Pattern {
    Pattern {
        id,
        name: name.to_owned(),
        file: file.to_owned(),
    }
}

fn clip(pattern: u32, start: f64, offset: f64, length: Option<f64>) -> Clip {
    Clip {
        pattern,
        start,
        length,
        offset,
        muted: false,
    }
}

fn lane(id: u32, name: &str, channel_id: u32, clips: Vec<Clip>) -> Track {
    Track {
        id,
        name: name.to_owned(),
        linked_channel: Some(channel_id),
        clips,
        ..Track::default()
    }
}

fn parsed(notes: Vec<MidiNote>, duration_beats: f64) -> ParsedMidi {
    let mut midi = ParsedMidi::default();
    midi.notes = notes;
    midi.duration_beats = duration_beats;
    midi
}

fn snapshot_with(
    bpm: f64,
    project: Project,
    patterns: HashMap<u32, ParsedMidi>,
) -> Snapshot {
    Snapshot {
        soundfont: PathBuf::new(),
        bpm,
        project,
        patterns,
    }
}

fn tiny_project(dir: &Path) -> PathBuf {
    let notes = vec![note(0, 60, 0.0, 1.0), note(0, 64, 1.0, 0.5)];
    midi::write_notes(&dir.join("midi/a.mid"), &notes, 120.0, 480).unwrap();
    let project = Project {
        soundfont: DEFAULT_SOUNDFONT.to_owned(),
        loop_playback: false,
        channels: vec![channel(0, "Piano", 0)],
        patterns: vec![pattern(0, "Verse", "midi/a.mid")],
        tracks: vec![lane(0, "Piano", 0, vec![clip(0, 0.0, 0.0, None)])],
        ..Project::default()
    };
    let path = dir.join("project.json");
    project::save(&path, &project).unwrap();
    path
}

fn options(output: PathBuf) -> ExportOptions {
    ExportOptions {
        output,
        format: AudioFormat::Wav,
        start: 0.0,
        end: None,
        sample_rate: DEFAULT_SAMPLE_RATE,
        tail_seconds: 0.2,
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn note_on_times(events: &[super::ScheduledEvent]) -> Vec<(u8, f64)> {
    events
        .iter()
        .filter_map(|scheduled| match scheduled.event {
            NoteEvent::NoteOn { .. } => Some((scheduled.channel, scheduled.time)),
            _ => None,
        })
        .collect()
}

fn note_off_times(events: &[super::ScheduledEvent]) -> Vec<f64> {
    events
        .iter()
        .filter_map(|scheduled| match scheduled.event {
            NoteEvent::NoteOff { .. } => Some(scheduled.time),
            _ => None,
        })
        .collect()
}

#[test]
fn exports_valid_non_silent_wav() {
    if !Path::new(DEFAULT_SOUNDFONT).exists() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = unique_dir("wav");
    let project_path = tiny_project(&dir);
    let output = dir.join("out.wav");

    let report = export_project(&project_path, &options(output)).unwrap();
    let bytes = std::fs::read(&report.output).unwrap();

    assert!(bytes.len() > 44);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(read_u16(&bytes, 20), 1, "PCM");
    assert_eq!(read_u16(&bytes, 22), 2, "stereo");
    assert_eq!(read_u32(&bytes, 24), DEFAULT_SAMPLE_RATE);
    assert_eq!(read_u16(&bytes, 34), 16, "16-bit");
    assert_eq!(&bytes[36..40], b"data");
    let data_len = read_u32(&bytes, 40) as u64;
    assert_eq!(data_len, report.frames * 4);
    assert_eq!(bytes.len() as u64, 44 + data_len);
    assert!(report.bytes > 44);
    assert!(bytes[44..].iter().any(|byte| *byte != 0), "silent wav");

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn rejects_empty_timeline() {
    let dir = unique_dir("empty");
    let path = dir.join("project.json");
    project::save(
        &path,
        &Project {
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            tracks: Vec::new(),
            ..Project::default()
        },
    )
    .unwrap();

    let result = export_project(&path, &options(dir.join("out.wav")));
    assert!(result.is_err());

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn validates_options() {
    let dir = unique_dir("validate");
    let project_path = dir.join("project.json");

    let mut end_before_start = options(dir.join("a.wav"));
    end_before_start.end = Some(0.0);
    assert!(export_project(&project_path, &end_before_start).is_err());

    let mut bad_rate = options(dir.join("b.wav"));
    bad_rate.sample_rate = 1000;
    assert!(export_project(&project_path, &bad_rate).is_err());

    let mut empty_output = options(PathBuf::new());
    empty_output.sample_rate = DEFAULT_SAMPLE_RATE;
    assert!(export_project(&project_path, &empty_output).is_err());

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn mp3_export_if_ffmpeg_available() {
    if !Path::new(DEFAULT_SOUNDFONT).exists() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let ffmpeg = Command::new("ffmpeg").arg("-version").output();
    if !ffmpeg.is_ok_and(|output| output.status.success()) {
        eprintln!("skip: ffmpeg unavailable");
        return;
    }
    let dir = unique_dir("mp3");
    let project_path = tiny_project(&dir);
    let output = dir.join("out.mp3");

    let mut export = options(output);
    export.format = AudioFormat::Mp3;
    let report = export_project(&project_path, &export).unwrap();
    let len = std::fs::metadata(&report.output).unwrap().len();

    assert!(len > 1000);
    assert_eq!(report.bytes, len);

    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn build_events_retimes_beats_with_project_bpm() {
    let mut patterns = HashMap::new();
    patterns.insert(0, parsed(vec![note(0, 60, 1.0, 1.0)], 4.0));
    let project = Project {
        channels: vec![channel(0, "Piano", 0)],
        tracks: vec![lane(0, "L", 0, vec![clip(0, 2.0, 0.0, None)])],
        ..Project::default()
    };

    let slow = build_events(&snapshot_with(60.0, project.clone(), patterns.clone()));
    let fast = build_events(&snapshot_with(120.0, project, patterns));

    assert_eq!(note_on_times(&slow), vec![(0, 3.0)]);
    assert_eq!(note_on_times(&fast), vec![(0, 1.5)]);
}

#[test]
fn muted_lane_is_excluded() {
    let mut patterns = HashMap::new();
    patterns.insert(0, parsed(vec![note(0, 60, 0.0, 1.0)], 4.0));
    patterns.insert(1, parsed(vec![note(1, 62, 0.0, 1.0)], 4.0));
    let mut project = Project {
        channels: vec![channel(0, "A", 0), channel(1, "B", 1)],
        tracks: vec![
            lane(0, "A", 0, vec![clip(0, 0.0, 0.0, None)]),
            lane(1, "B", 1, vec![clip(1, 0.0, 0.0, None)]),
        ],
        ..Project::default()
    };
    project.tracks[0].muted = true;

    let events = build_events(&snapshot_with(120.0, project, patterns));
    assert_eq!(note_on_times(&events), vec![(1, 0.0)]);
}

#[test]
fn solo_lane_is_the_only_audible_lane() {
    let mut patterns = HashMap::new();
    patterns.insert(0, parsed(vec![note(0, 60, 0.0, 1.0)], 4.0));
    patterns.insert(1, parsed(vec![note(1, 62, 0.0, 1.0)], 4.0));
    patterns.insert(2, parsed(vec![note(2, 64, 0.0, 1.0)], 4.0));
    let mut project = Project {
        channels: vec![
            channel(0, "A", 0),
            channel(1, "B", 1),
            channel(2, "C", 2),
        ],
        tracks: vec![
            lane(0, "A", 0, vec![clip(0, 0.0, 0.0, None)]),
            lane(1, "B", 1, vec![clip(1, 0.0, 0.0, None)]),
            lane(2, "C", 2, vec![clip(2, 0.0, 0.0, None)]),
        ],
        ..Project::default()
    };
    project.tracks[1].solo = true;

    let events = build_events(&snapshot_with(120.0, project, patterns));
    assert_eq!(note_on_times(&events), vec![(1, 0.0)]);
}

#[test]
fn staccato_shortens_duration() {
    let mut patterns = HashMap::new();
    patterns.insert(0, parsed(vec![note(0, 60, 0.0, 1.0)], 4.0));

    let sustain_channel = Channel {
        articulation: Articulation::Sustain,
        ..channel(0, "Sustain", 0)
    };
    let staccato_channel = Channel {
        articulation: Articulation::Staccato,
        ..channel(0, "Staccato", 0)
    };
    let project_for = |ch: Channel| Project {
        channels: vec![ch],
        tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
        ..Project::default()
    };

    let sustain = build_events(&snapshot_with(
        120.0,
        project_for(sustain_channel),
        patterns.clone(),
    ));
    let staccato = build_events(&snapshot_with(
        120.0,
        project_for(staccato_channel),
        patterns,
    ));

    assert_eq!(note_off_times(&sustain), vec![0.5]);
    assert_eq!(note_off_times(&staccato), vec![0.25]);
}

#[test]
fn per_channel_program_and_settings_are_applied() {
    let mut piano = channel(0, "Piano", 0);
    piano.program = 40;
    let mut drums = channel(1, "Drums", 9);
    drums.program = 42;
    drums.volume = 2.0;
    drums.pan = -5.0;
    let project = Project {
        channels: vec![piano, drums],
        ..Project::default()
    };

    let settings = channel_settings(&project);
    assert_eq!(settings[0].midi_channel, 0);
    assert_eq!(settings[0].program, 40);
    assert_eq!(settings[1].midi_channel, 9);
    assert_eq!(settings[1].program, 8, "drum channel clamps to kit 0..=8");
    assert!((settings[1].volume - 1.0).abs() < f32::EPSILON);
    assert!((settings[1].pan + 1.0).abs() < f32::EPSILON);
}

#[test]
fn timeline_end_uses_clip_window() {
    let mut patterns = HashMap::new();
    patterns.insert(0, parsed(vec![note(0, 60, 0.0, 1.0)], 4.0));

    let windowed = Project {
        channels: vec![channel(0, "Piano", 0)],
        tracks: vec![lane(0, "L", 0, vec![clip(0, 1.0, 1.0, Some(1.0))])],
        ..Project::default()
    };
    assert!((timeline_end(&snapshot_with(120.0, windowed, patterns.clone())) - 1.0).abs() < 1e-9);

    let full = Project {
        channels: vec![channel(0, "Piano", 0)],
        tracks: vec![lane(0, "L", 0, vec![clip(0, 1.0, 1.0, None)])],
        ..Project::default()
    };
    assert!((timeline_end(&snapshot_with(120.0, full, patterns)) - 2.0).abs() < 1e-9);
}
