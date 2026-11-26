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

/// Build a one-channel/one-pattern project at a fixed project bpm via the CLI.
fn build_piano_project(dir: &Path, bpm: &str) -> String {
    add_channel(dir, &["--name", "Piano"]);
    add_pattern(dir, &["--name", "PianoPat"]);
    assert_ok(&run_cli(dir, &["project", "set", "--bpm", bpm]));
    dir.join("project.json")
        .to_str()
        .expect("project path")
        .to_owned()
}

#[test]
fn score_check_reports_example_structure() {
    let dir = TempDir::new("score-check");
    let input = example("lydian_flute.v2.txt");
    let out = run_cli(&dir.path, &["score", "check", "--input", &input]);
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("score.check"));
    let reported_input = value["input"].as_str().expect("input path");
    assert!(reported_input.starts_with('/'), "input must be absolute");
    assert_eq!(value["bpm"].as_f64(), Some(76.0));
    assert_eq!(value["key"].as_str(), Some("G"));
    assert_eq!(value["ppq"].as_u64(), Some(480));
    assert_eq!(value["lenient"].as_bool(), Some(false));
    assert_eq!(value["time_signature"], serde_json::json!([4, 4]));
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
    let out = run_cli(&dir.path, &["score", "check", "--input", &input]);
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

    let strict = run_cli(&dir.path, &["score", "check", "--input", &input]);
    assert_err(&strict, "VALIDATION", 4);

    let lenient = run_cli(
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
    let out = run_cli(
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
    let out = run_cli(
        &dir.path,
        &[
            "score", "render", "--input", &input, "--output", path_str(&output),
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
    let out = run_cli(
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
fn score_apply_replaces_only_target_channel_notes() {
    let dir = TempDir::new("score-apply");
    let project = build_piano_project(&dir.path, "100");
    add_channel(&dir.path, &["--name", "Bass"]);
    let input = fixture("inputs/features.v2.txt");

    let original = notes_json(&[
        note(0, 59, 100, 0.0, 1.0),
        note(0, 57, 100, 1.0, 1.0),
        note(1, 36, 100, 0.0, 2.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "PianoPat",
            "--notes",
            &original,
        ],
    ));

    let out = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "PianoPat",
            "--channel",
            "Piano",
            "--part",
            "piano",
        ],
    );
    let value = assert_ok(&out);

    assert_eq!(value["command"].as_str(), Some("score.apply"));
    assert_eq!(value["pattern"]["index"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["id"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["name"].as_str(), Some("PianoPat"));
    assert_eq!(value["pattern"]["file"].as_str(), Some("midi/pattern01.mid"));
    assert_eq!(value["channel"]["index"].as_u64(), Some(0));
    assert_eq!(value["channel"]["id"].as_u64(), Some(0));
    assert_eq!(value["channel"]["name"].as_str(), Some("Piano"));
    assert_eq!(value["channel"]["midi_channel"].as_u64(), Some(0));
    assert_eq!(value["part"].as_str(), Some("piano"));
    assert_eq!(value["note_count"].as_u64(), Some(10));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["bpm"].as_f64(), Some(100.0));
    assert_eq!(value["ppq"].as_u64(), Some(480));

    let collected = assert_ok(&run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "notes",
            "get",
            "--pattern",
            "PianoPat",
            "--channel",
            "Piano",
        ],
    ));
    // Project tempo is the transport authority; the score's own 96 bpm is ignored.
    assert_eq!(collected["bpm"].as_f64(), Some(100.0));
    assert_eq!(collected["ppq"].as_u64(), Some(480));
    let notes = collected["notes"].as_array().expect("notes");
    assert_eq!(notes.len(), 10);
    let keys: Vec<i64> = notes
        .iter()
        .map(|note| note["key"].as_i64().expect("key"))
        .collect();
    assert_eq!(keys, vec![60, 60, 62, 64, 65, 67, 67, 60, 64, 67]);
    assert!(notes.iter().all(|note| note["channel"].as_u64() == Some(0)));
    assert_eq!(notes[0]["velocity"].as_u64(), Some(80));

    // The other channel's notes survive the apply.
    let bass = assert_ok(&run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "notes",
            "get",
            "--pattern",
            "PianoPat",
            "--channel",
            "Bass",
        ],
    ));
    assert_eq!(bass["note_count"].as_u64(), Some(1));
    assert_eq!(bass["notes"][0]["key"].as_u64(), Some(36));
    assert_eq!(bass["notes"][0]["channel"].as_u64(), Some(1));

    let all = assert_ok(&run_cli(
        &dir.path,
        &["-p", &project, "notes", "get", "--pattern", "PianoPat"],
    ));
    assert_eq!(all["note_count"].as_u64(), Some(11));

    let parsed = mihray::midi::parse_file(&dir.path.join("midi/pattern01.mid")).unwrap();
    assert_eq!(parsed.notes.len(), 11);
    assert_eq!(parsed.notes.iter().filter(|note| note.channel == 0).count(), 10);
    assert_eq!(parsed.notes.iter().filter(|note| note.channel == 1).count(), 1);
    assert_eq!(parsed.ppq, 480);
    assert!((parsed.bpm - 100.0).abs() < 0.01);
}

#[test]
fn score_apply_single_part_is_automatic() {
    let dir = TempDir::new("score-apply-single");
    let project = build_piano_project(&dir.path, "120");
    let input = dir.path.join("single.v2.txt");
    std::fs::write(
        &input,
        "%score bpm=90 ts=4/4 key=C\n%part solo program=acoustic_grand_piano channel=1\n%notes solo\nC4:2 D4:2 |\n",
    )
    .unwrap();

    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            path_str(&input),
            "--pattern",
            "PianoPat",
            "--channel",
            "Piano",
        ],
    ));
    assert_eq!(value["part"].as_str(), Some("solo"));
    assert_eq!(value["note_count"].as_u64(), Some(2));
    let notes = assert_ok(&run_cli(
        &dir.path,
        &["-p", &project, "notes", "get", "--pattern", "PianoPat"],
    ));
    let keys: Vec<u64> = notes["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["key"].as_u64().unwrap())
        .collect();
    assert_eq!(keys, vec![60, 62]);
}

#[test]
fn score_apply_without_part_on_multipart_is_validation() {
    let dir = TempDir::new("score-apply-multi");
    let project = build_piano_project(&dir.path, "120");
    let input = fixture("inputs/features.v2.txt");

    let out = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "PianoPat",
            "--channel",
            "Piano",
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

    let out = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "PianoPat",
            "--channel",
            "Piano",
            "--part",
            "nope",
        ],
    );
    let value = assert_err(&out, "NOT_FOUND", 3);
    assert!(value["error"]["details"]["available"].is_array());
}

#[test]
fn score_apply_requires_pattern_and_channel() {
    let dir = TempDir::new("score-apply-usage");
    let project = build_piano_project(&dir.path, "120");
    let input = fixture("inputs/features.v2.txt");

    let no_target = run_cli(
        &dir.path,
        &["-p", &project, "score", "apply", "--input", &input],
    );
    assert_err(&no_target, "USAGE", 2);

    let no_channel = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "PianoPat",
            "--part",
            "piano",
        ],
    );
    assert_err(&no_channel, "USAGE", 2);
}

#[test]
fn score_apply_unknown_pattern_or_channel_is_not_found() {
    let dir = TempDir::new("score-apply-not-found");
    let project = build_piano_project(&dir.path, "120");
    let input = fixture("inputs/features.v2.txt");

    let bad_pattern = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "Ghost",
            "--channel",
            "Piano",
            "--part",
            "piano",
        ],
    );
    assert_err(&bad_pattern, "NOT_FOUND", 3);

    let bad_channel = run_cli(
        &dir.path,
        &[
            "-p",
            &project,
            "score",
            "apply",
            "--input",
            &input,
            "--pattern",
            "PianoPat",
            "--channel",
            "Ghost",
            "--part",
            "piano",
        ],
    );
    assert_err(&bad_channel, "NOT_FOUND", 3);
}

#[test]
fn score_apply_repeated_is_unchanged_and_bpm_change_is_changed() {
    let dir = TempDir::new("score-apply-changed");
    let project = build_piano_project(&dir.path, "100");
    let input = fixture("inputs/features.v2.txt");
    let apply = |dir: &TempDir, project: &str| {
        run_cli(
            &dir.path,
            &[
                "-p",
                project,
                "score",
                "apply",
                "--input",
                &input,
                "--pattern",
                "PianoPat",
                "--channel",
                "Piano",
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

    assert_ok(&run_cli(
        &dir.path,
        &["-p", &project, "project", "set", "--bpm", "90"],
    ));
    let after_bpm = assert_ok(&apply(&dir, &project));
    assert_eq!(
        after_bpm["changed"].as_bool(),
        Some(true),
        "a project BPM change must be stamped into the pattern file"
    );
}
