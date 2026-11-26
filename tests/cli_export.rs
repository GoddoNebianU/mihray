mod common;

use std::path::Path;
use std::process::Command;

use common::*;

fn soundfont_available() -> bool {
    Path::new(mihray::project::DEFAULT_SOUNDFONT).exists()
}

fn riff(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).expect("read export output");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    bytes
}

/// RMS of the 16-bit PCM data chunk (stereo or mono, interleaved samples).
fn wav_rms(bytes: &[u8]) -> f64 {
    assert_eq!(&bytes[36..40], b"data");
    let len = u32::from_le_bytes(bytes[40..44].try_into().expect("data length")) as usize;
    let data = &bytes[44..44 + len];
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for chunk in data.chunks_exact(2) {
        let sample = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
        sum += sample * sample;
        count += 1;
    }
    assert!(count > 0, "wav data chunk is empty");
    (sum / count as f64).sqrt()
}

/// Channel A + pattern P with four 1-beat notes (ends at beat 4) + lane L.
fn audible_project(dir: &Path) {
    add_channel(dir, &["--name", "A"]);
    add_pattern(dir, &["--name", "P"]);
    add_lane(dir, &["--name", "L"]);
    let notes = notes_json(&[
        note_without_channel(60, 120, 0.0, 1.0),
        note_without_channel(64, 120, 1.0, 1.0),
        note_without_channel(67, 120, 2.0, 1.0),
        note_without_channel(72, 120, 3.0, 1.0),
    ]);
    assert_ok(&run_cli(
        dir,
        &[
            "notes",
            "set",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--notes",
            &notes,
        ],
    ));
    add_clip(dir, &["--track", "L", "--pattern", "P"]);
}

#[test]
fn export_wav_from_fixture() {
    if !soundfont_available() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-wav");
    fixture_project(&dir.path);

    let out = run_cli(
        &dir.path,
        &["export", "--output", "mix.wav"],
    );
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("export"));
    assert_eq!(value["format"].as_str(), Some("wav"));
    assert_eq!(value["sample_rate"].as_u64(), Some(44_100));
    assert_eq!(value["start"].as_f64(), Some(0.0));
    assert_eq!(value["end"].as_f64(), Some(0.75));
    assert_eq!(value["duration"].as_f64(), Some(2.75));
    assert_eq!(value["frames"].as_u64(), Some(121_275));
    assert!(value["bytes"].as_u64().unwrap_or(0) > 44);

    let output = value["output"].as_str().expect("output path");
    assert!(output.starts_with('/'), "expected absolute path: {output}");
    let bytes = riff(Path::new(output));
    assert_eq!(bytes.len() as u64, value["bytes"].as_u64().unwrap());
    assert_eq!(bytes.len() as u64, value["frames"].as_u64().unwrap() * 4 + 44);
}

#[test]
fn export_missing_output_is_usage() {
    let dir = TempDir::new("export-usage");
    let out = run_cli(&dir.path, &["export"]);
    assert_err(&out, "USAGE", 2);
}

#[test]
fn export_missing_project_is_not_found() {
    let dir = TempDir::new("export-missing-project");
    let out = run_cli(&dir.path, &["export", "--output", "mix.wav"]);
    assert_err(&out, "NOT_FOUND", 3);
}

#[test]
fn export_format_conflict_is_validation() {
    let dir = TempDir::new("export-conflict");
    fixture_project(&dir.path);
    let out = run_cli(
        &dir.path,
        &["export", "--output", "mix.mp3", "--format", "wav"],
    );
    assert_err(&out, "VALIDATION", 4);
}

#[test]
fn export_uses_the_clip_timeline() {
    if !soundfont_available() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-clips");
    audible_project(&dir.path);
    // Move the clip so its window end is beat 8 + 4 = 12 -> 6 s at 120 BPM.
    assert_ok(&run_cli(
        &dir.path,
        &["clip", "set", "--track", "L", "--clip", "0", "--start", "8"],
    ));

    let value = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "timeline.wav"],
    ));
    assert_eq!(value["start"].as_f64(), Some(0.0));
    assert_eq!(value["end"].as_f64(), Some(6.0));
    assert_eq!(value["duration"].as_f64(), Some(8.0));
    assert_eq!(value["frames"].as_u64(), Some(352_800));
    let path = Path::new(value["output"].as_str().expect("output"));
    assert!(path.exists());
    assert_eq!(riff(path).len() as u64, value["bytes"].as_u64().unwrap());

    // Explicit --end and --start control the rendered window.
    let window = assert_ok(&run_cli(
        &dir.path,
        &[
            "export", "--output", "window.wav", "--start", "2", "--end", "3",
        ],
    ));
    assert_eq!(window["start"].as_f64(), Some(2.0));
    assert_eq!(window["end"].as_f64(), Some(3.0));
    assert_eq!(window["duration"].as_f64(), Some(3.0));
    assert_eq!(window["frames"].as_u64(), Some(132_300));

    // Project BPM is the only tempo authority.
    assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "60"],
    ));
    let slow = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "slow.wav"],
    ));
    assert_eq!(slow["end"].as_f64(), Some(12.0));
    assert_eq!(slow["duration"].as_f64(), Some(14.0));
}

#[test]
fn export_excludes_muted_lane_and_muted_clip() {
    if !soundfont_available() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-mute");
    audible_project(&dir.path);

    let audible = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "audible.wav"],
    ));
    let audible_bytes = riff(Path::new(audible["output"].as_str().unwrap()));
    let audible_rms = wav_rms(&audible_bytes);
    assert!(
        audible_rms > 1.0,
        "expected audible signal, RMS was {audible_rms}"
    );

    assert_ok(&run_cli(
        &dir.path,
        &["track", "set", "--track", "L", "--muted", "true"],
    ));
    let muted_lane = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "muted-lane.wav"],
    ));
    assert!(muted_lane["bytes"].as_u64().unwrap() > 44);
    let muted_lane_bytes = riff(Path::new(muted_lane["output"].as_str().unwrap()));
    let muted_lane_rms = wav_rms(&muted_lane_bytes);
    assert!(
        muted_lane_rms < 0.5,
        "muted lane should be silent, RMS was {muted_lane_rms}"
    );

    assert_ok(&run_cli(
        &dir.path,
        &["track", "set", "--track", "L", "--muted", "false"],
    ));
    assert_ok(&run_cli(
        &dir.path,
        &["clip", "set", "--track", "L", "--clip", "0", "--muted", "true"],
    ));
    let muted_clip = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "muted-clip.wav"],
    ));
    let muted_clip_bytes = riff(Path::new(muted_clip["output"].as_str().unwrap()));
    let muted_clip_rms = wav_rms(&muted_clip_bytes);
    assert!(
        muted_clip_rms < 0.5,
        "muted clip should be silent, RMS was {muted_clip_rms}"
    );

    // Unmuting the clip makes it audible again.
    assert_ok(&run_cli(
        &dir.path,
        &["clip", "set", "--track", "L", "--clip", "0", "--muted", "false"],
    ));
    let again = assert_ok(&run_cli(
        &dir.path,
        &["export", "--output", "audible-again.wav"],
    ));
    let again_bytes = riff(Path::new(again["output"].as_str().unwrap()));
    assert!(wav_rms(&again_bytes) > 1.0);
}

#[test]
fn mp3_export_if_ffmpeg_available() {
    let ffmpeg = Command::new("ffmpeg").arg("-version").output();
    if !ffmpeg.is_ok_and(|output| output.status.success()) {
        eprintln!("skip: ffmpeg unavailable");
        return;
    }
    if !soundfont_available() {
        eprintln!("skip: soundfont missing");
        return;
    }
    let dir = TempDir::new("export-mp3");
    fixture_project(&dir.path);

    let out = run_cli(
        &dir.path,
        &["export", "--output", "mix.mp3"],
    );
    let value = assert_ok(&out);
    assert_eq!(value["format"].as_str(), Some("mp3"));

    let output = value["output"].as_str().expect("output path");
    let path = Path::new(output);
    let len = std::fs::metadata(path).expect("mp3 output").len();
    assert!(len > 1000, "mp3 too small: {len}");
    assert_eq!(len, value["bytes"].as_u64().unwrap());
}
