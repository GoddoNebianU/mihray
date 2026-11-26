mod common;

use common::*;
use serde_json::{json, Value};

fn parsed_notes(path: &std::path::Path) -> Vec<mihray::midi::MidiNote> {
    mihray::midi::parse_file(path)
        .expect("reparse written midi")
        .notes
}

fn channels_of(value: &Value) -> Vec<u64> {
    value["notes"]
        .as_array()
        .expect("notes array")
        .iter()
        .map(|note| note["channel"].as_u64().expect("channel"))
        .collect()
}

fn keys_of(value: &Value) -> Vec<u64> {
    value["notes"]
        .as_array()
        .expect("notes array")
        .iter()
        .map(|note| note["key"].as_u64().expect("key"))
        .collect()
}

fn two_channel_project(dir: &std::path::Path) {
    add_channel(dir, &["--name", "A"]);
    add_channel(dir, &["--name", "B"]);
    add_pattern(dir, &["--name", "P"]);
}

#[test]
fn notes_get_round_trip() {
    let dir = TempDir::new("get");
    fixture_project(&dir.path);
    let value = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "Verse"],
    ));
    assert_eq!(value["command"].as_str(), Some("notes.get"));
    assert_eq!(value["bpm"].as_f64(), Some(120.0));
    assert_eq!(value["file_bpm"].as_f64(), Some(120.0));
    assert_eq!(value["ppq"].as_u64(), Some(480));
    assert_eq!(value["note_count"].as_u64(), Some(2));
    assert!(value.get("changed").is_none());
    assert!(value.get("channel").is_none());
    assert_eq!(value["pattern"]["index"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["id"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["name"].as_str(), Some("Verse"));
    assert_eq!(value["pattern"]["file"].as_str(), Some("midi/a.mid"));

    let notes = value["notes"].as_array().expect("notes array");
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0]["key"].as_u64(), Some(60));
    assert_eq!(notes[0]["velocity"].as_u64(), Some(100));
    assert_eq!(notes[0]["start"].as_f64(), Some(0.0));
    assert_eq!(notes[0]["length"].as_f64(), Some(1.0));
    assert_eq!(notes[0]["channel"].as_u64(), Some(0));
    assert_eq!(notes[1]["key"].as_u64(), Some(64));
    assert_eq!(notes[1]["velocity"].as_u64(), Some(90));
    assert_eq!(notes[1]["start"].as_f64(), Some(1.0));
    assert_eq!(notes[1]["length"].as_f64(), Some(0.5));
}

#[test]
fn notes_get_with_channel_filters_and_unknown_channel_is_not_found() {
    let dir = TempDir::new("get-channel");
    two_channel_project(&dir.path);
    let notes = notes_json(&[
        note(0, 60, 100, 0.0, 1.0),
        note(1, 36, 110, 0.0, 2.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P", "--notes", &notes],
    ));

    let filtered = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(filtered["note_count"].as_u64(), Some(1));
    assert_eq!(filtered["channel"]["index"].as_u64(), Some(0));
    assert_eq!(filtered["channel"]["id"].as_u64(), Some(0));
    assert_eq!(filtered["channel"]["name"].as_str(), Some("A"));
    assert_eq!(filtered["channel"]["midi_channel"].as_u64(), Some(0));
    assert_eq!(keys_of(&filtered), vec![60]);

    let ghost = run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "Ghost"],
    );
    assert_err(&ghost, "NOT_FOUND", 3);
}

#[test]
fn notes_set_scoped_preserves_other_channels() {
    let dir = TempDir::new("set-scoped");
    two_channel_project(&dir.path);
    let initial = notes_json(&[
        note(0, 60, 100, 0.0, 1.0),
        note(0, 62, 100, 1.0, 1.0),
        note(1, 36, 110, 0.0, 2.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P", "--notes", &initial],
    ));

    let replacement = notes_json(&[note_without_channel(72, 80, 0.0, 2.0)]);
    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--notes",
            &replacement,
        ],
    ));
    assert_eq!(value["command"].as_str(), Some("notes.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["note_count"].as_u64(), Some(2));
    assert_eq!(value["channel"]["name"].as_str(), Some("A"));
    assert_eq!(channels_of(&value), vec![0, 1]);
    assert_eq!(keys_of(&value), vec![72, 36]);

    let scoped = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(scoped["note_count"].as_u64(), Some(1));
    assert_eq!(channels_of(&scoped), vec![0]);
    assert_eq!(keys_of(&scoped), vec![72]);

    let all = assert_ok(&run_cli(&dir.path, &["notes", "get", "--pattern", "P"]));
    assert_eq!(all["note_count"].as_u64(), Some(2));
    assert_eq!(keys_of(&all), vec![72, 36]);
    assert_eq!(channels_of(&all), vec![0, 1]);

    let written = parsed_notes(&dir.path.join("midi/pattern01.mid"));
    assert_eq!(written.len(), 2);
    assert_eq!(written[0].channel, 0);
    assert_eq!(written[0].key, 72);
    assert_eq!(written[1].channel, 1);
    assert_eq!(written[1].key, 36);
}

#[test]
fn notes_set_without_channel_replaces_whole_pattern() {
    let dir = TempDir::new("set-all");
    fixture_project(&dir.path);

    let both = notes_json(&[
        note(0, 61, 100, 0.0, 1.0),
        note(1, 40, 90, 0.0, 1.0),
    ]);
    let value = assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "Verse", "--notes", &both],
    ));
    assert_eq!(value["note_count"].as_u64(), Some(2));
    assert_eq!(channels_of(&value), vec![0, 1]);

    let single = notes_json(&[note(0, 62, 100, 0.0, 1.0)]);
    let value = assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "Verse", "--notes", &single],
    ));
    assert_eq!(value["note_count"].as_u64(), Some(1));
    assert_eq!(keys_of(&value), vec![62]);

    let written = parsed_notes(&dir.path.join("midi/a.mid"));
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].channel, 0);
    assert_eq!(written[0].key, 62);
}

#[test]
fn notes_add_scoped_and_sorted_canonically() {
    let dir = TempDir::new("add");
    add_channel(&dir.path, &["--name", "A"]);
    add_channel(&dir.path, &["--name", "B"]);
    add_channel(&dir.path, &["--name", "C"]);
    add_pattern(&dir.path, &["--name", "P"]);

    let existing = notes_json(&[
        note(0, 60, 100, 1.0, 1.0),
        note(2, 70, 100, 0.0, 1.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P", "--notes", &existing],
    ));

    let extra = notes_json(&[
        note(1, 64, 100, 0.0, 2.0),
        note(1, 64, 100, 0.0, 1.0),
        note(1, 65, 100, 0.0, 1.0),
    ]);
    let value = assert_ok(&run_cli(
        &dir.path,
        &["notes", "add", "--pattern", "P", "--notes", &extra],
    ));
    assert_eq!(value["command"].as_str(), Some("notes.add"));
    assert_eq!(value["note_count"].as_u64(), Some(5));
    // (start, channel, key, length)
    assert_eq!(channels_of(&value), vec![1, 1, 1, 2, 0]);
    assert_eq!(keys_of(&value), vec![64, 64, 65, 70, 60]);
    let lengths: Vec<f64> = value["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["length"].as_f64().unwrap())
        .collect();
    assert_eq!(lengths, vec![1.0, 2.0, 1.0, 1.0, 1.0]);

    let scoped = notes_json(&[note_without_channel(67, 80, 0.0, 0.5)]);
    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "add",
            "--pattern",
            "P",
            "--channel",
            "B",
            "--notes",
            &scoped,
        ],
    ));
    assert_eq!(value["note_count"].as_u64(), Some(6));
    assert_eq!(channels_of(&value), vec![1, 1, 1, 1, 2, 0]);
    assert_eq!(keys_of(&value), vec![64, 64, 65, 67, 70, 60]);

    let scoped = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "B"],
    ));
    assert_eq!(scoped["note_count"].as_u64(), Some(4));
    assert_eq!(channels_of(&scoped), vec![1, 1, 1, 1]);
    assert_eq!(keys_of(&scoped), vec![64, 64, 65, 67]);
}

#[test]
fn notes_transpose_scoped_and_global() {
    let dir = TempDir::new("transpose");
    two_channel_project(&dir.path);
    let notes = notes_json(&[
        note(0, 0, 100, 0.0, 1.0),
        note(1, 127, 100, 0.0, 1.0),
        note(0, 60, 100, 1.0, 1.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P", "--notes", &notes],
    ));

    let scoped = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "transpose",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--semitones",
            "-10",
        ],
    ));
    assert_eq!(scoped["command"].as_str(), Some("notes.transpose"));
    assert_eq!(scoped["clamped"].as_u64(), Some(1));
    assert_eq!(scoped["note_count"].as_u64(), Some(3));
    assert_eq!(channels_of(&scoped), vec![0, 1, 0]);
    assert_eq!(keys_of(&scoped), vec![0, 127, 50]);

    let a = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(keys_of(&a), vec![0, 50]);
    let other = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "B"],
    ));
    assert_eq!(keys_of(&other), vec![127], "channel B must be untouched");

    let global = assert_ok(&run_cli(
        &dir.path,
        &["notes", "transpose", "--pattern", "P", "--semitones", "10"],
    ));
    assert_eq!(global["clamped"].as_u64(), Some(1));
    assert_eq!(global["note_count"].as_u64(), Some(3));
    assert_eq!(channels_of(&global), vec![0, 1, 0]);
    assert_eq!(keys_of(&global), vec![10, 127, 60]);

    let a = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(keys_of(&a), vec![10, 60]);
    let b = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "B"],
    ));
    assert_eq!(keys_of(&b), vec![127]);
}

#[test]
fn notes_clear_scoped_and_full() {
    let dir = TempDir::new("clear");
    two_channel_project(&dir.path);
    let notes = notes_json(&[
        note(0, 60, 100, 0.0, 1.0),
        note(0, 62, 100, 1.0, 1.0),
        note(1, 36, 110, 0.0, 2.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P", "--notes", &notes],
    ));

    let scoped = assert_ok(&run_cli(
        &dir.path,
        &["notes", "clear", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(scoped["command"].as_str(), Some("notes.clear"));
    assert_eq!(scoped["changed"].as_bool(), Some(true));
    assert_eq!(scoped["note_count"].as_u64(), Some(1));
    assert_eq!(keys_of(&scoped), vec![36]);
    assert_eq!(channels_of(&scoped), vec![1]);
    let empty = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(empty["note_count"].as_u64(), Some(0));
    let remaining = assert_ok(&run_cli(&dir.path, &["notes", "get", "--pattern", "P"]));
    assert_eq!(remaining["note_count"].as_u64(), Some(1));
    assert_eq!(keys_of(&remaining), vec![36]);
    assert_eq!(channels_of(&remaining), vec![1]);

    let full = assert_ok(&run_cli(
        &dir.path,
        &["notes", "clear", "--pattern", "P"],
    ));
    assert_eq!(full["note_count"].as_u64(), Some(0));
    assert_eq!(full["changed"].as_bool(), Some(true));
    assert!(parsed_notes(&dir.path.join("midi/pattern01.mid")).is_empty());
}

#[test]
fn notes_ppq_is_preserved_and_overridable() {
    let dir = TempDir::new("ppq");
    add_channel(&dir.path, &["--name", "A"]);
    add_pattern(&dir.path, &["--name", "P"]);
    let notes = notes_json(&[note_without_channel(60, 100, 0.0, 1.0)]);

    let set = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--notes",
            &notes,
            "--ppq",
            "96",
        ],
    ));
    assert_eq!(set["ppq"].as_u64(), Some(96));
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/pattern01.mid")).unwrap();
    assert_eq!(parsed.ppq, 96);

    let add = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "add",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--notes",
            &notes,
        ],
    ));
    assert_eq!(add["ppq"].as_u64(), Some(96));

    let transpose = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "transpose",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--semitones",
            "2",
        ],
    ));
    assert_eq!(transpose["ppq"].as_u64(), Some(96));

    let clear = assert_ok(&run_cli(
        &dir.path,
        &["notes", "clear", "--pattern", "P", "--channel", "A"],
    ));
    assert_eq!(clear["ppq"].as_u64(), Some(96));

    let reset = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "P",
            "--channel",
            "A",
            "--notes",
            &notes,
            "--ppq",
            "480",
        ],
    ));
    assert_eq!(reset["ppq"].as_u64(), Some(480));
    assert_eq!(
        mihray::midi::parse_file(&dir.path.join("midi/pattern01.mid"))
            .unwrap()
            .ppq,
        480
    );

    for bad in ["0", "32768"] {
        let out = run_cli(
            &dir.path,
            &[
                "notes",
                "set",
                "--pattern",
                "P",
                "--channel",
                "A",
                "--notes",
                &notes,
                "--ppq",
                bad,
            ],
        );
        assert_err(&out, "VALIDATION", 4);
    }
}

#[test]
fn notes_set_creates_missing_pattern_file() {
    let dir = TempDir::new("set-missing");
    let mut project = project_with(
        vec![raw_channel(0, "A", 0)],
        vec![raw_pattern(0, "P", "midi/missing.mid")],
        Vec::new(),
    );
    project["bpm"] = json!(90.0);
    write_project(&dir.path, &project);

    let notes = notes_json(&[note_without_channel(60, 100, 0.0, 1.0)]);
    let value = assert_ok(&run_cli(
        &dir.path,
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
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["bpm"].as_f64(), Some(90.0));
    assert!((value["file_bpm"].as_f64().unwrap() - 90.0).abs() < 0.01);
    assert_eq!(value["ppq"].as_u64(), Some(480));

    let midi = dir.path.join("midi/missing.mid");
    assert!(midi.exists(), "missing pattern file should be created");
    let parsed = mihray::midi::parse_file(&midi).unwrap();
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.notes[0].channel, 0);
    assert_eq!(parsed.notes[0].key, 60);
    assert!((parsed.bpm - 90.0).abs() < 0.01);
    assert_eq!(parsed.ppq, 480);
}

#[test]
fn notes_set_reads_stdin_and_container_object() {
    let dir = TempDir::new("stdin-container");
    fixture_project(&dir.path);
    let project = dir.path.to_str().unwrap();

    let input = notes_json(&[note_without_channel(55, 99, 0.0, 1.0)]);
    let out = run_stdin(
        &dir.path,
        &[
            "-p",
            project,
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes-file",
            "-",
        ],
        &input,
    );
    let value = assert_ok(&out);
    assert_eq!(value["note_count"].as_u64(), Some(1));
    assert_eq!(keys_of(&value), vec![55]);

    let container = json!({
        "notes": [note_without_channel(56, 77, 0.0, 1.0)]
    });
    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes",
            &container.to_string(),
        ],
    ));
    assert_eq!(keys_of(&value), vec![56]);

    let written = parsed_notes(&dir.path.join("midi/a.mid"));
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].key, 56);
    assert_eq!(written[0].channel, 0);
}

#[test]
fn notes_get_reports_project_and_file_bpm() {
    let dir = TempDir::new("notes-bpm");
    fixture_project(&dir.path);
    assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "90"],
    ));

    let get = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "Verse"],
    ));
    assert_eq!(get["bpm"].as_f64(), Some(90.0));
    assert_eq!(get["file_bpm"].as_f64(), Some(120.0));
    assert_eq!(get["ppq"].as_u64(), Some(480));

    let notes = notes_json(&[
        note_without_channel(60, 100, 0.0, 1.0),
        note_without_channel(64, 90, 1.0, 0.5),
    ]);
    let first = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes",
            &notes,
        ],
    ));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["bpm"].as_f64(), Some(90.0));
    assert!((first["file_bpm"].as_f64().unwrap() - 90.0).abs() < 0.01);
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/a.mid")).unwrap();
    assert!(
        (parsed.bpm - 90.0).abs() < 0.01,
        "written file bpm should follow project bpm, got {}",
        parsed.bpm
    );
    assert_eq!(parsed.ppq, 480);

    let second = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes",
            &notes,
        ],
    ));
    assert_eq!(
        second["changed"].as_bool(),
        Some(false),
        "identical notes at the same project BPM must not rewrite/report changed"
    );

    assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "100"],
    ));
    let third = assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes",
            &notes,
        ],
    ));
    assert_eq!(
        third["changed"].as_bool(),
        Some(true),
        "a project BPM change must be stamped into the pattern file"
    );
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/a.mid")).unwrap();
    assert!((parsed.bpm - 100.0).abs() < 0.01);
}

#[test]
fn notes_get_missing_pattern_file_is_not_found() {
    let dir = TempDir::new("notes-missing-file");
    write_project(
        &dir.path,
        &project_with(
            vec![raw_channel(0, "A", 0)],
            vec![raw_pattern(0, "P", "midi/nope.mid")],
            Vec::new(),
        ),
    );
    let out = run_cli(&dir.path, &["notes", "get", "--pattern", "P"]);
    let value = assert_err(&out, "NOT_FOUND", 3);
    assert_eq!(value["error"]["details"]["file"].as_str(), Some("midi/nope.mid"));
    assert!(!dir.path.join("midi/nope.mid").exists());
}
