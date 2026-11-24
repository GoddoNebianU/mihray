use super::{export_project, AudioFormat, ExportOptions, DEFAULT_SAMPLE_RATE};
use crate::midi::{self, MidiNote};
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
            scenes: vec![Scene {
                name: "Verse".to_owned(),
                file: "midi/a.mid".to_owned(),
                start: 0.0,
            }],
        }],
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
