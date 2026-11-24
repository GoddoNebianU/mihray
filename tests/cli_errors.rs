mod common;

use common::*;

fn three_track_project(dir: &std::path::Path) {
    for name in ["a", "b", "c"] {
        write_empty_midi(&dir.join(format!("midi/{name}.mid")));
    }
    write_project(
        dir,
        &project_with(vec![
            track("A", "Sa", "midi/a.mid"),
            track("B", "Sb", "midi/b.mid"),
            track("3", "Sc", "midi/c.mid"),
        ]),
    );
}

fn notes_set(dir: &std::path::Path, notes: &str) -> std::process::Output {
    run(
        dir,
        &[
            "-p",
            dir.to_str().unwrap(),
            "notes",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--notes",
            notes,
        ],
    )
}

#[test]
fn selectors_resolve_by_index_and_name() {
    let dir = TempDir::new("sel-index");
    three_track_project(&dir.path);

    let by_index = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "1",
            "--scene",
            "0",
        ],
    ));
    assert_eq!(by_index["track"]["name"].as_str(), Some("B"));

    let by_name = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "B",
            "--scene",
            "0",
        ],
    ));
    assert_eq!(by_name["track"]["index"].as_u64(), Some(1));

    let at_name = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "@3",
            "--scene",
            "0",
        ],
    ));
    assert_eq!(at_name["track"]["name"].as_str(), Some("3"));
    assert_eq!(at_name["track"]["index"].as_u64(), Some(2));
}

#[test]
fn ambiguous_track_name_is_conflict() {
    let dir = TempDir::new("sel-ambiguous");
    write_empty_midi(&dir.path.join("midi/x.mid"));
    write_project(
        &dir.path,
        &project_with(vec![
            track("Dup", "One", "midi/x.mid"),
            track("Dup", "Two", "midi/x.mid"),
        ]),
    );
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "Dup",
            "--scene",
            "0",
        ],
    );
    let value = assert_err(&out, "CONFLICT", 6);
    assert_eq!(
        value["error"]["details"]["matches"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
}

#[test]
fn missing_track_selector_is_not_found() {
    let dir = TempDir::new("sel-missing");
    fixture_project(&dir.path);
    let ghost = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "Ghost",
            "--scene",
            "0",
        ],
    );
    assert_err(&ghost, "NOT_FOUND", 3);

    let out_of_range = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "notes",
            "get",
            "--track",
            "9",
            "--scene",
            "0",
        ],
    );
    assert_err(&out_of_range, "NOT_FOUND", 3);
}

#[test]
fn missing_scene_selector_is_not_found() {
    let dir = TempDir::new("sel-scene");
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
            "7",
        ],
    );
    assert_err(&out, "NOT_FOUND", 3);
}

#[test]
fn notes_get_missing_file_is_not_found() {
    let dir = TempDir::new("missing-file");
    write_project(
        &dir.path,
        &project_with(vec![track("Piano", "Verse", "midi/nope.mid")]),
    );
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
        r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0,"foo":1}]"#,
        "not json at all",
    ];
    for notes in cases {
        let out = notes_set(&dir.path, notes);
        assert_err(&out, "VALIDATION", 4);
    }
    // Nothing was written by any rejected command.
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/a.mid")).unwrap();
    assert_eq!(parsed.notes.len(), 2);
}

#[test]
fn validation_reports_offending_index_and_field() {
    let dir = TempDir::new("validation-detail");
    fixture_project(&dir.path);
    let out = notes_set(
        &dir.path,
        r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0},{"key":999,"velocity":100,"start":0.0,"length":1.0}]"#,
    );
    let value = assert_err(&out, "VALIDATION", 4);
    assert_eq!(value["error"]["details"]["index"].as_u64(), Some(1));
    assert_eq!(value["error"]["details"]["field"].as_str(), Some("key"));
}

#[test]
fn unknown_command_is_usage_error() {
    let dir = TempDir::new("usage-command");
    let out = run(&dir.path, &["frobnicate"]);
    assert_err(&out, "USAGE", 2);
}

#[test]
fn missing_required_option_is_usage_error() {
    let dir = TempDir::new("usage-required");
    let out = run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "notes", "get", "--track", "0"],
    );
    assert_err(&out, "USAGE", 2);
}

#[test]
fn conflicting_notes_sources_is_usage_error() {
    let dir = TempDir::new("usage-both");
    fixture_project(&dir.path);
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
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "info",
            "--bogus",
            "1",
        ],
    );
    assert_err(&out, "USAGE", 2);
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
            "0",
            "--name",
            "Blocked",
        ],
        &[("MIHRAY_LOCK_TIMEOUT_MS", "100")],
    );
    assert_err(&out, "LOCK_BUSY", 5);

    drop(held);
    let after = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "0",
            "--name",
            "Allowed",
        ],
    ));
    assert_eq!(after["track"]["name"].as_str(), Some("Allowed"));
}
