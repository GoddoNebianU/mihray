mod common;

use std::path::{Path, PathBuf};

use common::*;
use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(relative: &str) -> String {
    repo_root()
        .join("tests/fixtures/score")
        .join(relative)
        .to_str()
        .expect("fixture path is utf-8")
        .to_owned()
}

fn example(name: &str) -> String {
    repo_root()
        .join("scores/examples")
        .join(name)
        .to_str()
        .expect("example path is utf-8")
        .to_owned()
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("path is utf-8")
}

/// Build a one-track/one-scene project at a fixed project bpm via the CLI.
fn build_piano_project(dir: &Path, bpm: &str) -> String {
    let base = path_str(dir);
    assert_ok(&run(
        dir,
        &["-p", base, "track", "add", "--name", "Piano"],
    ));
    assert_ok(&run(
        dir,
        &["-p", base, "scene", "add", "--track", "Piano"],
    ));
    assert_ok(&run(
        dir,
        &["-p", base, "project", "set", "--bpm", bpm],
    ));
    dir.join("project.json")
        .to_str()
        .expect("project path")
        .to_owned()
}

#[test]
fn score_check_reports_example_structure() {
    let dir = TempDir::new("score-check");
    let input = example("lydian_flute.v2.txt");
    let out = run(&dir.path, &["score", "check", "--input", &input]);
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("score.check"));
    let reported_input = value["input"].as_str().expect("input path");
    assert!(reported_input.starts_with('/'), "input must be absolute");
    assert_eq!(value["bpm"].as_f64(), Some(76.0));
    assert_eq!(value["key"].as_str(), Some("G"));
    assert_eq!(value["ppq"].as_u64(), Some(480));
    assert_eq!(value["lenient"].as_bool(), Some(false));
    assert_eq!(
        value["time_signature"],
        serde_json::json!([4, 4])
    );
    assert_eq!(value["note_count"].as_u64(), Some(867));
    assert!(value["total_ticks"].as_i64().unwrap_or(0) > 0);
    assert!(value["bars"].as_u64().unwrap_or(0) > 0);
    assert!(value["warnings"].is_array());

    let parts = value["parts"].as_array().expect("parts");
    let names: Vec<&str> = parts
        .iter()
        .map(|part| part["name"].as_str().expect("part name"))
        .collect();
    assert_eq!(names, vec!["flute", "harp", "strings", "cello"]);
    let flute = &parts[0];
    assert_eq!(flute["program"].as_u64(), Some(73));
    assert_eq!(flute["channel"].as_i64(), Some(1));
    assert_eq!(flute["midi_channel"].as_i64(), Some(0));
    assert_eq!(flute["is_drums"].as_bool(), Some(false));
    assert!(flute["note_count"].as_u64().unwrap_or(0) > 0);
}

#[test]
fn score_check_rejects_bad_bar_sum() {
    let dir = TempDir::new("score-bad");
    let input = fixture("errors/bad-bar-sum.v2.txt");
    let out = run(&dir.path, &["score", "check", "--input", &input]);
    let value = assert_err(&out, "VALIDATION", 4);
    let errors = value["error"]["details"]["errors"]
        .as_array()
        .expect("details.errors array");
    assert!(!errors.is_empty(), "expected non-empty errors: {value}");
}

#[test]
fn score_check_lenient_accepts_overlap() {
    let dir = TempDir::new("score-lenient");
    let input = fixture("errors/overlap-strict.v2.txt");

    let strict = run(&dir.path, &["score", "check", "--input", &input]);
    assert_err(&strict, "VALIDATION", 4);

    let lenient = run(
        &dir.path,
        &["score", "check", "--input", &input, "--lenient"],
    );
    let value = assert_ok(&lenient);
    assert_eq!(value["lenient"].as_bool(), Some(true));
    assert_eq!(value["note_count"].as_u64(), Some(2));
}

#[test]
fn score_check_missing_input_is_io() {
    let dir = TempDir::new("score-missing");
    let missing = dir.path.join("does-not-exist.v2.txt");
    let out = run(
        &dir.path,
        &["score", "check", "--input", path_str(&missing)],
    );
    assert_err(&out, "IO", 5);
}

#[test]
fn score_render_writes_type1_midi() {
    let dir = TempDir::new("score-render");
    let input = example("lydian_flute.v2.txt");
    let output = dir.path.join("rendered.mid");
    let out = run(
        &dir.path,
        &[
            "score",
            "render",
            "--input",
            &input,
            "--output",
            path_str(&output),
        ],
    );
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("score.render"));
    assert_eq!(value["ppq"].as_u64(), Some(480));
    assert_eq!(value["note_count"].as_u64(), Some(867));
    assert!(value["total_ticks"].as_i64().unwrap_or(0) > 0);
    assert!(value["parts"].is_array());
    let reported_output = value["output"].as_str().expect("output path");
    assert!(reported_output.starts_with('/'), "output must be absolute");

    let bytes = std::fs::read(&output).expect("rendered midi");
    assert_eq!(&bytes[0..4], b"MThd", "must be a standard MIDI file");
    // Header chunk: MThd, length(4), format(2 big-endian), tracks(2), division(2).
    assert_eq!(&bytes[8..10], &[0, 1], "must be a type-1 MIDI file");
    assert_eq!(value["bytes"].as_u64(), Some(bytes.len() as u64));

    let parsed = mihray::midi::parse_file(&output).expect("parse rendered midi");
    assert_eq!(parsed.ppq, 480);
    assert_eq!(parsed.notes.len(), 867);
}

#[test]
fn score_render_rejects_bad_velocity() {
    let dir = TempDir::new("score-velocity");
    let input = example("lydian_flute.v2.txt");
    let output = dir.path.join("rendered.mid");
    let out = run(
        &dir.path,
        &[
            "score",
            "render",
            "--input",
            &input,
            "--output",
            path_str(&output),
            "--velocity",
            "200",
        ],
    );
    assert_err(&out, "VALIDATION", 4);
}

#[test]
fn score_apply_replaces_scene_notes_with_part() {
    let dir = TempDir::new("score-apply");
    let project = build_piano_project(&dir.path, "100");
    let input = fixture("inputs/features.v2.txt");

    let out = run(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--track",
            "Piano",
            "--scene",
            "0",
            "--part",
            "piano",
        ],
    );
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("score.apply"));
    assert_eq!(value["track"]["index"].as_u64(), Some(0));
    assert_eq!(value["track"]["name"].as_str(), Some("Piano"));
    assert_eq!(value["scene"]["index"].as_u64(), Some(0));
    assert_eq!(value["part"].as_str(), Some("piano"));
    assert_eq!(value["note_count"].as_u64(), Some(10));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["bpm"].as_f64(), Some(100.0));
    assert_eq!(value["ppq"].as_u64(), Some(480));

    let collected = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            &project,
            "notes",
            "get",
            "--track",
            "Piano",
            "--scene",
            "0",
        ],
    ));
    // project tempo is the transport authority; the score's own 96 bpm is ignored.
    assert_eq!(collected["bpm"].as_f64(), Some(100.0));
    assert_eq!(collected["ppq"].as_u64(), Some(480));
    let notes = collected["notes"].as_array().expect("notes");
    assert_eq!(notes.len(), 10);
    let keys: Vec<i64> = notes
        .iter()
        .map(|note| note["key"].as_i64().expect("key"))
        .collect();
    assert_eq!(keys, vec![60, 60, 62, 64, 65, 67, 67, 60, 64, 67]);
}

#[test]
fn score_apply_without_part_on_multipart_is_validation() {
    let dir = TempDir::new("score-apply-multi");
    let project = build_piano_project(&dir.path, "120");
    let input = fixture("inputs/features.v2.txt");

    let out = run(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--track",
            "Piano",
            "--scene",
            "0",
        ],
    );
    let value = assert_err(&out, "VALIDATION", 4);
    let available = value["error"]["details"]["available"]
        .as_array()
        .expect("available parts");
    let names: Vec<&str> = available.iter().filter_map(Value::as_str).collect();
    assert_eq!(names, vec!["piano", "bass", "kit"]);
}

#[test]
fn score_apply_unknown_part_is_not_found() {
    let dir = TempDir::new("score-apply-unknown");
    let project = build_piano_project(&dir.path, "120");
    let input = fixture("inputs/features.v2.txt");

    let out = run(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--track",
            "Piano",
            "--scene",
            "0",
            "--part",
            "nope",
        ],
    );
    let value = assert_err(&out, "NOT_FOUND", 3);
    assert!(value["error"]["details"]["available"].is_array());
}

#[test]
fn score_apply_repeated_is_unchanged_and_bpm_change_is_changed() {
    let dir = TempDir::new("score-apply-changed");
    let project = build_piano_project(&dir.path, "100");
    let input = fixture("inputs/features.v2.txt");
    let apply = |dir: &TempDir, project: &str| {
        run(
            &dir.path,
            &[
                "-p",
                project,
                "score",
                "apply",
                "--input",
                &input,
                "--track",
                "Piano",
                "--scene",
                "0",
                "--part",
                "piano",
            ],
        )
    };

    let first = assert_ok(&apply(&dir, &project));
    assert_eq!(first["changed"].as_bool(), Some(true));
    let second = assert_ok(&apply(&dir, &project));
    assert_eq!(
        second["changed"].as_bool(),
        Some(false),
        "identical notes, tempo, and PPQ must not rewrite/report changed"
    );

    assert_ok(&run(
        &dir.path,
        &["-p", &project, "project", "set", "--bpm", "90"],
    ));
    let after_bpm = assert_ok(&apply(&dir, &project));
    assert_eq!(
        after_bpm["changed"].as_bool(),
        Some(true),
        "a project BPM change must be stamped into the scene file"
    );
}
