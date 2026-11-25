use super::{
    build_events, export_project, scene_duration_seconds, timeline_end, AudioFormat, ExportOptions,
    SceneData, Snapshot, TrackSettings, DEFAULT_SAMPLE_RATE,
};
use crate::midi::{self, MidiNote, NoteEvent, TimedEvent};
use crate::project::{self, Project, Scene, Track, DEFAULT_SOUNDFONT};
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

fn tiny_project(dir: &Path) -> PathBuf {
    let notes = vec![
        MidiNote {
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        MidiNote {
            key: 64,
            velocity: 90,
            start: 1.0,
            length: 0.5,
        },
    ];
    midi::write_notes(&dir.join("midi/a.mid"), &notes, 120.0, 480).unwrap();
    let project = Project {
        soundfont: DEFAULT_SOUNDFONT.to_owned(),
        loop_playback: false,
        tracks: vec![Track {
            name: "Piano".to_owned(),
            program: 0,
            volume: 0.8,
            muted: false,
            solo: false,
            channel: None,
            scenes: vec![Scene {
                name: "Verse".to_owned(),
                file: "midi/a.mid".to_owned(),
                start: 0.0,
            }],
        }],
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

fn settings(program: u8, solo: bool, muted: bool, channel: u8) -> TrackSettings {
    TrackSettings {
        program,
        volume: 0.8,
        muted,
        solo,
        channel,
    }
}

fn snapshot_with(bpm: f64, scenes: Vec<SceneData>, tracks: Vec<TrackSettings>) -> Snapshot {
    Snapshot {
        soundfont: PathBuf::new(),
        bpm,
        scenes,
        tracks,
    }
}

fn note_on_scene(track: usize, beat: f64, key: u8) -> SceneData {
    SceneData {
        track,
        start: 0.0,
        duration_beats: beat,
        events: vec![TimedEvent {
            time: 99.0,
            beat,
            event: NoteEvent::NoteOn {
                key,
                velocity: 100,
            },
        }],
    }
}

#[test]
fn build_events_retimes_beats_with_project_bpm() {
    let scene = || SceneData {
        track: 0,
        start: 2.0,
        duration_beats: 4.0,
        events: vec![TimedEvent {
            time: 99.0,
            beat: 1.0,
            event: NoteEvent::NoteOn {
                key: 60,
                velocity: 100,
            },
        }],
    };
    let tracks = vec![settings(0, false, false, 0)];

    let slow = build_events(&snapshot_with(60.0, vec![scene()], tracks.clone()));
    let fast = build_events(&snapshot_with(120.0, vec![scene()], tracks));

    assert!((slow[0].time - 3.0).abs() < 1e-9);
    assert!((fast[0].time - 2.5).abs() < 1e-9);
}

#[test]
fn build_events_skips_tracks_silenced_by_mute_or_solo() {
    let tracks = vec![
        settings(0, false, false, 0),
        settings(0, true, false, 1),
        settings(0, false, false, 2),
    ];
    let scenes = vec![
        note_on_scene(0, 0.0, 60),
        note_on_scene(1, 0.0, 62),
        note_on_scene(2, 0.0, 64),
    ];

    let events = build_events(&snapshot_with(120.0, scenes, tracks));

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].track, 1);
    assert_eq!(
        events[0].event,
        NoteEvent::NoteOn {
            key: 62,
            velocity: 100
        }
    );
}

#[test]
fn scene_duration_and_timeline_end_follow_project_bpm() {
    assert!((scene_duration_seconds(4.0, 60.0) - 4.0).abs() < 1e-9);
    assert!((scene_duration_seconds(4.0, 120.0) - 2.0).abs() < 1e-9);
    assert!((scene_duration_seconds(4.0, 0.0) - 2.0).abs() < 1e-9);

    let scene = |start: f64, duration_beats: f64| SceneData {
        track: 0,
        start,
        duration_beats,
        events: Vec::new(),
    };
    let slow = snapshot_with(
        60.0,
        vec![scene(1.0, 2.0)],
        vec![settings(0, false, false, 0)],
    );
    let fast = snapshot_with(
        120.0,
        vec![scene(1.0, 2.0)],
        vec![settings(0, false, false, 0)],
    );
    assert!((timeline_end(&slow) - 3.0).abs() < 1e-9);
    assert!((timeline_end(&fast) - 2.0).abs() < 1e-9);
}
