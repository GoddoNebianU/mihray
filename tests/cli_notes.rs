mod common;

use common::*;
use serde_json::json;

fn parsed_notes(path: &std::path::Path) -> Vec<mihray::midi::MidiNote> {
    mihray::midi::parse_file(path)
        .expect("reparse written midi")
        .notes
}

#[test]
fn notes_get_round_trip() {
    let dir = TempDir::new("get");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "0",
            "--scene",
            "0",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("notes.get"));
    assert_eq!(value["bpm"].as_f64(), Some(120.0));
    assert_eq!(value["ppq"].as_u64(), Some(480));
    assert_eq!(value["note_count"].as_u64(), Some(2));
    assert_eq!(value["track"]["name"].as_str(), Some("Piano"));
    assert_eq!(value["track"]["index"].as_u64(), Some(0));
    assert_eq!(value["scene"]["name"].as_str(), Some("Verse"));
    let keys: Vec<i64> = value["notes"]
        .as_array()
        .expect("notes array")
        .iter()
        .map(|note| note["key"].as_i64().expect("key"))
        .collect();
    assert_eq!(keys, vec![60, 64]);
}

#[test]
fn notes_set_replaces_and_reparses() {
    let dir = TempDir::new("set");
    fixture_project(&dir.path);
    let notes = r#"[{"key":72,"velocity":110,"start":0.0,"length":2.0},{"key":64,"velocity":80,"start":2.0,"length":1.0}]"#;
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes",
            notes,
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("notes.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["note_count"].as_u64(), Some(2));

    let written = parsed_notes(&dir.path.join("midi/a.mid"));
    assert_eq!(written.len(), 2);
    assert_eq!(written[0].key, 72);
    assert!((written[0].length - 2.0).abs() < 1e-6);
    assert_eq!(written[1].key, 64);
    assert!((written[1].start - 2.0).abs() < 1e-6);
}

#[test]
fn notes_add_appends_and_sorts_by_start_key_length() {
    let dir = TempDir::new("add");
    fixture_project(&dir.path);
    let extra = r#"[{"key":65,"velocity":90,"start":2.0,"length":1.0},{"key":62,"velocity":90,"start":0.0,"length":1.0}]"#;
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "add",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes",
            extra,
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("notes.add"));
    assert_eq!(value["note_count"].as_u64(), Some(4));
    let written = parsed_notes(&dir.path.join("midi/a.mid"));
    let order: Vec<(u8, f64)> = written.iter().map(|n| (n.key, n.start)).collect();
    assert_eq!(
        order,
        vec![(60, 0.0), (62, 0.0), (64, 1.0), (65, 2.0)]
    );
}

#[test]
fn notes_transpose_clamps_and_reports_count() {
    let dir = TempDir::new("transpose");
    let midi = dir.path.join("midi/t.mid");
    let notes = vec![
        mihray::midi::MidiNote {
            key: 0,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        mihray::midi::MidiNote {
            key: 127,
            velocity: 100,
            start: 1.0,
            length: 1.0,
        },
    ];
    mihray::midi::write_notes(&midi, &notes, 120.0, 480).unwrap();
    write_project(
        &dir.path,
        &project_with(vec![track("Keys", "Take", "midi/t.mid")]),
    );

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "transpose",
            "--track",
            "0",
            "--scene",
            "0",
            "--semitones",
            "-10",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["clamped"].as_u64(), Some(1));
    let written = parsed_notes(&midi);
    assert_eq!(written[0].key, 0);
    assert_eq!(written[1].key, 117);
}

#[test]
fn notes_clear_writes_empty_file() {
    let dir = TempDir::new("clear");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "clear",
            "--track",
            "0",
            "--scene",
            "0",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["note_count"].as_u64(), Some(0));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert!(parsed_notes(&dir.path.join("midi/a.mid")).is_empty());
}

#[test]
fn notes_set_creates_missing_scene_file_with_defaults() {
    let dir = TempDir::new("set-missing");
    write_project(
        &dir.path,
        &project_with(vec![track("Piano", "Verse", "midi/missing.mid")]),
    );
    let notes = r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0}]"#;
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes",
            notes,
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["changed"].as_bool(), Some(true));
    let midi = dir.path.join("midi/missing.mid");
    assert!(midi.exists(), "scene file should be created");
    let parsed = mihray::midi::parse_file(&midi).unwrap();
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.bpm, 120.0);
    assert_eq!(parsed.ppq, 480);
}

#[test]
fn notes_set_reads_stdin_dash() {
    let dir = TempDir::new("stdin");
    fixture_project(&dir.path);
    let input = r#"[{"key":55,"velocity":99,"start":0.0,"length":1.0}]"#;
    let out = run_stdin(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes-file",
            "-",
        ],
        input,
    );
    let value = assert_ok(&out);
    assert_eq!(value["note_count"].as_u64(), Some(1));
    let written = parsed_notes(&dir.path.join("midi/a.mid"));
    assert_eq!(written[0].key, 55);
}

#[test]
fn notes_set_accepts_container_object() {
    let dir = TempDir::new("container");
    fixture_project(&dir.path);
    let notes = json!({"notes": [{"key":61, "velocity": 77, "start": 0.0, "length": 1.0}]});
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes",
            &notes.to_string(),
        ],
    );
    assert_ok(&out);
    assert_eq!(parsed_notes(&dir.path.join("midi/a.mid"))[0].key, 61);
}
