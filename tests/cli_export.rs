mod common;

use std::path::Path;
use std::process::Command;

use common::*;

#[test]
fn export_wav_from_fixture() {
    if !Path::new(mihray::project::DEFAULT_SOUNDFONT).exists() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-wav");
    fixture_project(&dir.path);

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "export",
            "--output",
            "mix.wav",
        ],
    );
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("export"));
    assert_eq!(value["format"].as_str(), Some("wav"));
    assert_eq!(value["sample_rate"].as_u64(), Some(44_100));
    assert!(value["frames"].as_u64().unwrap_or(0) > 0);
    assert!(value["bytes"].as_u64().unwrap_or(0) > 44);

    let output = value["output"].as_str().expect("output path");
    assert!(output.starts_with('/'), "expected absolute path: {output}");
    let path = Path::new(output);
    assert!(path.exists(), "missing export output");
    let bytes = std::fs::read(path).expect("read export output");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(bytes.len() as u64, value["bytes"].as_u64().unwrap());
}

#[test]
fn export_missing_output_is_usage() {
    let dir = TempDir::new("export-usage");
    let out = run(&dir.path, &["export"]);
    assert_err(&out, "USAGE", 2);
}

#[test]
fn export_format_conflict_is_validation() {
    let dir = TempDir::new("export-conflict");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "export",
            "--output",
            "mix.mp3",
            "--format",
            "wav",
        ],
    );
    assert_err(&out, "VALIDATION", 4);
}

#[test]
fn mp3_export_if_ffmpeg_available() {
    let ffmpeg = Command::new("ffmpeg").arg("-version").output();
    if !ffmpeg.is_ok_and(|output| output.status.success()) {
        eprintln!("skip: ffmpeg unavailable");
        return;
    }
    if !Path::new(mihray::project::DEFAULT_SOUNDFONT).exists() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-mp3");
    fixture_project(&dir.path);

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "export",
            "--output",
            "mix.mp3",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["format"].as_str(), Some("mp3"));

    let output = value["output"].as_str().expect("output path");
    let path = Path::new(output);
    let len = std::fs::metadata(path).expect("mp3 output").len();
    assert!(len > 1000, "mp3 too small: {len}");
    assert_eq!(len, value["bytes"].as_u64().unwrap());
}
