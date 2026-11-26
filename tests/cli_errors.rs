mod common;

use std::path::Path;

use common::*;
use serde_json::json;

fn three_channel_project(dir: &Path) {
    add_channel(dir, &["--name", "A"]);
    add_channel(dir, &["--name", "B"]);
    add_channel(dir, &["--name", "3"]);
}

#[test]
fn selectors_resolve_by_index_and_name() {
    let dir = TempDir::new("sel-index");
    three_channel_project(&dir.path);

    let by_index = assert_ok(&run_cli(
        &dir.path,
        &["channel", "set", "--channel", "1", "--volume", "0.5"],
    ));
    assert_eq!(by_index["channel"]["index"].as_u64(), Some(1));
    assert_eq!(by_index["channel"]["name"].as_str(), Some("B"));

    let by_name = assert_ok(&run_cli(
        &dir.path,
        &["channel", "set", "--channel", "B", "--volume", "0.6"],
    ));
    assert_eq!(by_name["channel"]["index"].as_u64(), Some(1));
    assert_eq!(by_name["channel"]["name"].as_str(), Some("B"));

    let at_name = assert_ok(&run_cli(
        &dir.path,
        &["channel", "set", "--channel", "@3", "--volume", "0.4"],
    ));
    assert_eq!(at_name["channel"]["name"].as_str(), Some("3"));
    assert_eq!(at_name["channel"]["index"].as_u64(), Some(2));
}

#[test]
fn numeric_name_requires_at_prefix() {
    let dir = TempDir::new("sel-numeric");
    three_channel_project(&dir.path);

    // Bare `3` is an index, and this project only has indices 0..=2.
    let index = run_cli(
        &dir.path,
        &["channel", "set", "--channel", "3", "--volume", "0.5"],
    );
    let value = assert_err(&index, "NOT_FOUND", 3);
    assert_eq!(
        value["error"]["details"]["available"].as_array().map(Vec::len),
        Some(3)
    );

    let out_of_range = run_cli(
        &dir.path,
        &["channel", "set", "--channel", "9", "--volume", "0.5"],
    );
    assert_err(&out_of_range, "NOT_FOUND", 3);

    let ghost = run_cli(
        &dir.path,
        &["channel", "set", "--channel", "Ghost", "--volume", "0.5"],
    );
    assert_err(&ghost, "NOT_FOUND", 3);
}

#[test]
fn duplicate_channel_name_is_conflict() {
    let dir = TempDir::new("sel-conflict");
    add_channel(&dir.path, &["--name", "A"]);

    let out = run_cli(&dir.path, &["channel", "add", "--name", "A"]);
    let value = assert_err(&out, "CONFLICT", 6);
    assert_eq!(value["error"]["details"]["matches"], json!([0]));
    assert_eq!(
        read_project(&dir.path)["channels"].as_array().map(Vec::len),
        Some(1),
        "failed add must not mutate the project"
    );
}

#[test]
fn missing_channel_and_pattern_selectors_are_not_found() {
    let dir = TempDir::new("sel-missing");
    fixture_project(&dir.path);

    let channel = run_cli(
        &dir.path,
        &["channel", "set", "--channel", "Ghost", "--volume", "0.5"],
    );
    assert_err(&channel, "NOT_FOUND", 3);

    let pattern = run_cli(&dir.path, &["notes", "get", "--pattern", "7"]);
    let value = assert_err(&pattern, "NOT_FOUND", 3);
    assert_eq!(
        value["error"]["details"]["available"].as_array().map(Vec::len),
        Some(1)
    );

    let track = run_cli(&dir.path, &["track", "set", "--track", "Nope", "--muted", "true"]);
    assert_err(&track, "NOT_FOUND", 3);
}

#[test]
fn notes_get_missing_file_is_not_found() {
    let dir = TempDir::new("missing-file");
    write_project(
        &dir.path,
        &project_with(
            vec![raw_channel(0, "Piano", 0)],
            vec![raw_pattern(0, "Verse", "midi/nope.mid")],
            Vec::new(),
        ),
    );
    let out = run_cli(&dir.path, &["notes", "get", "--pattern", "Verse"]);
    assert_err(&out, "NOT_FOUND", 3);
}

#[test]
fn validation_rejects_bad_note_fields() {
    let dir = TempDir::new("validation");
    fixture_project(&dir.path);
    let cases = [
        r#"[{"key":128,"velocity":100,"start":0.0,"length":1.0}]"#,
        r#"[{"key":60,"velocity":0,"start":0.0,"length":1.0}]"#,
        r#"[{"key":60,"velocity":100,"start":-1.0,"length":1.0}]"#,
        r#"[{"key":60,"velocity":100,"start":0.0,"length":0.0}]"#,
        r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0,"channel":16}]"#,
        r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0,"foo":1}]"#,
        r#"[{"key":"60","velocity":100,"start":0.0,"length":1.0}]"#,
        r#"[{"key":60,"velocity":100,"start":0.0}]"#,
        "[1]",
        "not json at all",
        "[] trailing",
        r#"{"tracks":[]}"#,
        r#"{"notes":{}}"#,
    ];
    for notes in cases {
        let out = run_cli(
            &dir.path,
            &[
                "notes",
                "set",
                "--pattern",
                "Verse",
                "--channel",
                "Piano",
                "--notes",
                notes,
            ],
        );
        assert_err(&out, "VALIDATION", 4);
    }
    // Nothing was written by any rejected command.
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/a.mid")).unwrap();
    assert_eq!(parsed.notes.len(), 2);
    assert!(parsed.notes.iter().all(|note| note.channel == 0));
}

#[test]
fn notes_without_channel_field_require_channel_option() {
    let dir = TempDir::new("validation-channel");
    fixture_project(&dir.path);
    let notes = notes_json(&[note_without_channel(60, 100, 0.0, 1.0)]);

    for verb in ["set", "add"] {
        let out = run_cli(
            &dir.path,
            &["notes", verb, "--pattern", "Verse", "--notes", &notes],
        );
        let value = assert_err(&out, "VALIDATION", 4);
        assert_eq!(value["error"]["details"]["index"].as_u64(), Some(0));
        assert_eq!(value["error"]["details"]["field"].as_str(), Some("channel"));
        assert!(value["error"]["details"]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("required")));
    }
}

#[test]
fn validation_reports_offending_index_and_field() {
    let dir = TempDir::new("validation-detail");
    fixture_project(&dir.path);
    let notes = notes_json(&[
        note_without_channel(60, 100, 0.0, 1.0),
        note_without_channel(200, 100, 0.0, 1.0),
    ]);
    let out = run_cli(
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
    );
    let value = assert_err(&out, "VALIDATION", 4);
    assert_eq!(value["error"]["details"]["index"].as_u64(), Some(1));
    assert_eq!(value["error"]["details"]["field"].as_str(), Some("key"));
}

#[test]
fn bad_articulation_is_validation_with_available_values() {
    let dir = TempDir::new("articulation");
    let out = run_cli(
        &dir.path,
        &["channel", "add", "--name", "A", "--articulation", "wobble"],
    );
    let value = assert_err(&out, "VALIDATION", 4);
    assert_eq!(value["error"]["details"]["field"].as_str(), Some("articulation"));
    assert_eq!(
        value["error"]["details"]["available"],
        json!(["Sustain", "Staccato", "Spiccato", "Tenuto", "Marcato"])
    );

    add_channel(&dir.path, &["--name", "A"]);
    let set = run_cli(
        &dir.path,
        &[
            "channel",
            "set",
            "--channel",
            "A",
            "--articulation",
            "wobble",
        ],
    );
    assert_err(&set, "VALIDATION", 4);
}

#[test]
fn bad_volume_and_pan_are_validation() {
    let dir = TempDir::new("volume-pan");
    for args in [
        vec!["channel", "add", "--volume", "1.5"],
        vec!["channel", "add", "--volume", "-0.1"],
        vec!["channel", "add", "--pan", "1.1"],
        vec!["channel", "add", "--pan", "-1.1"],
        vec!["channel", "add", "--volume", "NaN"],
        vec!["channel", "add", "--pan", "loud"],
    ] {
        let out = run_cli(&dir.path, &args);
        assert_err(&out, "VALIDATION", 4);
    }

    // Inclusive bounds are accepted.
    let channel = add_channel(
        &dir.path,
        &["--name", "Edge", "--volume", "1", "--pan", "-1"],
    );
    assert_eq!(channel["channel"]["volume"].as_f64(), Some(1.0));
    assert_eq!(channel["channel"]["pan"].as_f64(), Some(-1.0));

    for args in [
        vec!["channel", "set", "--channel", "Edge", "--volume", "2"],
        vec!["channel", "set", "--channel", "Edge", "--pan", "-2"],
    ] {
        let out = run_cli(&dir.path, &args);
        let value = assert_err(&out, "VALIDATION", 4);
        assert!(value["error"]["details"]["field"].is_string());
    }
}

#[test]
fn more_than_sixteen_channels_is_validation() {
    let dir = TempDir::new("channel-cap");
    let channels: Vec<_> = (0..16)
        .map(|index| raw_channel(index, &format!("Channel {index}"), index as u8))
        .collect();
    write_project(&dir.path, &project_with(channels, Vec::new(), Vec::new()));

    let out = run_cli(&dir.path, &["channel", "add"]);
    let value = assert_err(&out, "VALIDATION", 4);
    assert_eq!(value["error"]["details"]["max_channels"].as_u64(), Some(16));
    assert_eq!(
        read_project(&dir.path)["channels"].as_array().map(Vec::len),
        Some(16)
    );

    assert_ok(&run_cli(
        &dir.path,
        &["channel", "delete", "--channel", "0"],
    ));
    let added = add_channel(&dir.path, &["--name", "Reused"]);
    assert_eq!(added["channel"]["midi_channel"].as_u64(), Some(0));
}

#[test]
fn drum_program_above_eight_is_validation() {
    let dir = TempDir::new("drum-program");

    let bad = run_cli(
        &dir.path,
        &["channel", "add", "--midi-channel", "9", "--program", "20"],
    );
    let value = assert_err(&bad, "VALIDATION", 4);
    assert_eq!(value["error"]["details"]["channel"].as_u64(), Some(9));
    assert_eq!(value["error"]["details"]["program"].as_u64(), Some(20));

    let too_high = run_cli(&dir.path, &["channel", "add", "--program", "128"]);
    assert_err(&too_high, "VALIDATION", 4);

    let midi_out_of_range = run_cli(
        &dir.path,
        &["channel", "add", "--midi-channel", "16"],
    );
    assert_err(&midi_out_of_range, "VALIDATION", 4);

    let drums = add_channel(
        &dir.path,
        &["--name", "Drums", "--midi-channel", "9", "--program", "8"],
    );
    assert_eq!(drums["channel"]["midi_channel"].as_u64(), Some(9));
    assert_eq!(drums["channel"]["program"].as_u64(), Some(8));

    let set = run_cli(
        &dir.path,
        &["channel", "set", "--channel", "Drums", "--program", "20"],
    );
    assert_err(&set, "VALIDATION", 4);
}

#[test]
fn unknown_command_is_usage_error() {
    let dir = TempDir::new("usage-command");
    let out = run_cli(&dir.path, &["frobnicate"]);
    assert_err(&out, "USAGE", 2);
}

#[test]
fn missing_required_option_is_usage_error() {
    let dir = TempDir::new("usage-required");
    assert_err(&run_cli(&dir.path, &["notes", "get"]), "USAGE", 2);
    assert_err(
        &run_cli(&dir.path, &["channel", "add", "--midi-channel"]),
        "USAGE",
        2,
    );
}

#[test]
fn setter_commands_require_a_field() {
    let dir = TempDir::new("usage-field");
    fixture_project(&dir.path);
    for args in [
        vec!["channel", "set", "--channel", "Piano"],
        vec!["pattern", "set", "--pattern", "Verse"],
        vec!["track", "set", "--track", "Piano"],
        vec!["clip", "set", "--track", "Piano", "--clip", "0"],
        vec!["notes", "add", "--pattern", "Verse"],
        vec!["notes", "transpose", "--pattern", "Verse"],
        vec!["clip", "delete", "--track", "Piano"],
    ] {
        assert_err(&run_cli(&dir.path, &args), "USAGE", 2);
    }
}

#[test]
fn conflicting_notes_sources_is_usage_error() {
    let dir = TempDir::new("usage-both");
    fixture_project(&dir.path);
    let out = run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Verse",
            "--channel",
            "Piano",
            "--notes",
            "[]",
            "--notes-file",
            "x.json",
        ],
    );
    assert_err(&out, "USAGE", 2);
}

#[test]
fn unknown_option_is_usage_error() {
    let dir = TempDir::new("usage-option");
    fixture_project(&dir.path);
    let out = run_cli(&dir.path, &["info", "--bogus", "1"]);
    assert_err(&out, "USAGE", 2);
}

#[test]
fn legacy_scene_commands_are_usage_errors() {
    let dir = TempDir::new("usage-scene");
    fixture_project(&dir.path);
    for args in [
        vec!["scene", "add", "--track", "Piano"],
        vec!["scene", "set", "--track", "Piano", "--scene", "0"],
        vec!["scene", "delete", "--track", "Piano", "--scene", "0"],
    ] {
        assert_err(&run_cli(&dir.path, &args), "USAGE", 2);
    }
}

#[test]
fn notes_bpm_option_is_usage_error() {
    let dir = TempDir::new("usage-bpm");
    fixture_project(&dir.path);
    for verb in ["set", "add"] {
        let out = run_cli(
            &dir.path,
            &[
                "notes",
                verb,
                "--pattern",
                "Verse",
                "--channel",
                "Piano",
                "--notes",
                "[]",
                "--bpm",
                "100",
            ],
        );
        assert_err(&out, "USAGE", 2);
    }
}

#[test]
fn failed_channel_set_does_not_rewrite_notes() {
    let dir = TempDir::new("channel-set-atomic");
    add_channel(&dir.path, &["--name", "A", "--program", "20"]);
    add_pattern(&dir.path, &["--name", "Pat"]);
    let notes = notes_json(&[note_without_channel(60, 100, 0.0, 1.0)]);
    assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "Pat",
            "--channel",
            "A",
            "--notes",
            &notes,
        ],
    ));

    // Moving to drums with an invalid program must fail before rewriting files.
    let out = run_cli(
        &dir.path,
        &[
            "channel",
            "set",
            "--channel",
            "A",
            "--midi-channel",
            "9",
            "--program",
            "30",
        ],
    );
    assert_err(&out, "VALIDATION", 4);

    let get = assert_ok(&run_cli(&dir.path, &["notes", "get", "--pattern", "Pat"]));
    assert_eq!(get["notes"][0]["channel"].as_u64(), Some(0));
    let project = read_project(&dir.path);
    assert_eq!(project["channels"][0]["midi_channel"].as_u64(), Some(0));
    assert_eq!(project["channels"][0]["program"].as_u64(), Some(20));
}

#[test]
fn lock_busy_is_reported_with_exit_five() {
    let dir = TempDir::new("lock");
    fixture_project(&dir.path);
    let project_path = dir.project_path();
    let held = mihray::project::ProjectLock::acquire(&project_path).expect("hold lock");

    let out = run_env(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "Piano",
            "--name",
            "Blocked",
        ],
        &[("MIHRAY_LOCK_TIMEOUT_MS", "100")],
    );
    assert_err(&out, "LOCK_BUSY", 5);

    drop(held);
    let after = assert_ok(&run_cli(
        &dir.path,
        &["track", "set", "--track", "Piano", "--name", "Allowed"],
    ));
    assert_eq!(after["track"]["name"].as_str(), Some("Allowed"));
}
