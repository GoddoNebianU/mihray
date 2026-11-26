mod common;

use common::*;
use serde_json::Value;

/// Channel A + pattern P (four 1-beat notes, ends at beat 4) + lane L.
fn duration_fixture(dir: &std::path::Path) {
    add_channel(dir, &["--name", "A"]);
    add_pattern(dir, &["--name", "P"]);
    add_lane(dir, &["--name", "L"]);
    let notes = notes_json(&[
        note_without_channel(60, 100, 0.0, 1.0),
        note_without_channel(62, 100, 1.0, 1.0),
        note_without_channel(64, 100, 2.0, 1.0),
        note_without_channel(65, 100, 3.0, 1.0),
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
}

fn starts(value: &Value) -> Vec<f64> {
    value["tracks"][0]["clips"]
        .as_array()
        .expect("clips")
        .iter()
        .map(|clip| clip["start"].as_f64().expect("start"))
        .collect()
}

#[test]
fn info_reports_clip_fields() {
    let dir = TempDir::new("info-clip");
    fixture_project(&dir.path);

    let value = assert_ok(&run_cli(&dir.path, &["info"]));
    let clips = value["tracks"][0]["clips"].as_array().expect("clips");
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0]["index"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_id"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_index"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_name"].as_str(), Some("Verse"));
    assert_eq!(clips[0]["start"].as_f64(), Some(0.0));
    assert!(clips[0]["length"].is_null());
    assert_eq!(clips[0]["offset"].as_f64(), Some(0.0));
    assert_eq!(clips[0]["muted"].as_bool(), Some(false));
    assert_eq!(value["duration"].as_f64(), Some(0.75));
}

#[test]
fn clip_add_defaults_fields_and_allows_overlap() {
    let dir = TempDir::new("clip-add");
    duration_fixture(&dir.path);

    let first = add_clip(&dir.path, &["--track", "L", "--pattern", "P"]);
    assert_eq!(first["command"].as_str(), Some("clip.add"));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["track"]["index"].as_u64(), Some(0));
    assert_eq!(first["track"]["id"].as_u64(), Some(0));
    assert_eq!(first["track"]["name"].as_str(), Some("L"));
    assert_eq!(first["clip"]["index"].as_u64(), Some(0));
    assert_eq!(first["clip"]["pattern_id"].as_u64(), Some(0));
    assert_eq!(first["clip"]["start"].as_f64(), Some(0.0));
    assert!(first["clip"]["length"].is_null());
    assert_eq!(first["clip"]["offset"].as_f64(), Some(0.0));
    assert_eq!(first["clip"]["muted"].as_bool(), Some(false));

    // Overlapping clips on the same lane are allowed.
    let second = add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "2", "--length", "4", "--offset", "1",
            "--muted", "true",
        ],
    );
    assert_eq!(second["clip"]["index"].as_u64(), Some(1));
    assert_eq!(second["clip"]["start"].as_f64(), Some(2.0));
    assert_eq!(second["clip"]["length"].as_f64(), Some(4.0));
    assert_eq!(second["clip"]["offset"].as_f64(), Some(1.0));
    assert_eq!(second["clip"]["muted"].as_bool(), Some(true));

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["tracks"][0]["clips"].as_array().map(Vec::len), Some(2));
    assert_eq!(starts(&info), vec![0.0, 2.0]);
    // Window of clip 0 is 0..4 beats; clip 1 starts at 2 with an explicit
    // length of 4 from offset 1 -> 2 + 4 = 6 beats at 120 BPM = 3 s.
    assert_eq!(info["duration"].as_f64(), Some(3.0));

    for args in [
        vec!["--track", "L", "--pattern", "P", "--start", "-1"],
        vec!["--track", "L", "--pattern", "P", "--offset", "-0.5"],
        vec!["--track", "L", "--pattern", "P", "--length", "0"],
        vec!["--track", "L", "--pattern", "P", "--length", "-2"],
        vec!["--track", "L", "--pattern", "P", "--length", "nope"],
    ] {
        let mut full = vec!["clip", "add"];
        full.extend(args);
        assert_err(&run_cli(&dir.path, &full), "VALIDATION", 4);
    }
    assert_err(
        &run_cli(
            &dir.path,
            &["clip", "add", "--track", "Ghost", "--pattern", "P"],
        ),
        "NOT_FOUND",
        3,
    );
    assert_err(
        &run_cli(
            &dir.path,
            &["clip", "add", "--track", "L", "--pattern", "Ghost"],
        ),
        "NOT_FOUND",
        3,
    );
}

#[test]
fn clip_set_updates_fields_and_auto_clears_length() {
    let dir = TempDir::new("clip-set");
    fixture_project(&dir.path);

    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "clip", "set", "--track", "Piano", "--clip", "0", "--start", "3", "--offset", "1",
            "--length", "4", "--muted", "true",
        ],
    ));
    assert_eq!(value["command"].as_str(), Some("clip.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["clip"]["index"].as_u64(), Some(0));
    assert_eq!(value["clip"]["start"].as_f64(), Some(3.0));
    assert_eq!(value["clip"]["offset"].as_f64(), Some(1.0));
    assert_eq!(value["clip"]["length"].as_f64(), Some(4.0));
    assert_eq!(value["clip"]["muted"].as_bool(), Some(true));

    let project = read_project(&dir.path);
    assert_eq!(project["tracks"][0]["clips"][0]["start"].as_f64(), Some(3.0));
    assert_eq!(project["tracks"][0]["clips"][0]["offset"].as_f64(), Some(1.0));
    assert_eq!(project["tracks"][0]["clips"][0]["length"].as_f64(), Some(4.0));
    assert_eq!(project["tracks"][0]["clips"][0]["muted"].as_bool(), Some(true));

    let auto = assert_ok(&run_cli(
        &dir.path,
        &[
            "clip", "set", "--track", "Piano", "--clip", "0", "--length", "auto",
        ],
    ));
    assert!(auto["clip"]["length"].is_null());
    assert_eq!(auto["changed"].as_bool(), Some(true));

    let repeat = assert_ok(&run_cli(
        &dir.path,
        &[
            "clip", "set", "--track", "Piano", "--clip", "0", "--length", "auto",
        ],
    ));
    assert_eq!(repeat["changed"].as_bool(), Some(false));

    add_pattern(&dir.path, &["--name", "Other"]);
    let switched = assert_ok(&run_cli(
        &dir.path,
        &[
            "clip", "set", "--track", "Piano", "--clip", "0", "--pattern", "Other",
        ],
    ));
    assert_eq!(switched["clip"]["pattern_id"].as_u64(), Some(1));
    assert_eq!(switched["changed"].as_bool(), Some(true));

    for args in [
        vec!["clip", "set", "--track", "Piano", "--clip", "0", "--start", "-1"],
        vec!["clip", "set", "--track", "Piano", "--clip", "0", "--offset", "-1"],
        vec!["clip", "set", "--track", "Piano", "--clip", "0", "--length", "0"],
    ] {
        assert_err(&run_cli(&dir.path, &args), "VALIDATION", 4);
    }
    assert_err(
        &run_cli(
            &dir.path,
            &["clip", "set", "--track", "Piano", "--clip", "9", "--start", "1"],
        ),
        "NOT_FOUND",
        3,
    );
}

#[test]
fn clip_delete_removes_by_index_and_keeps_patterns() {
    let dir = TempDir::new("clip-delete");
    add_channel(&dir.path, &["--name", "A"]);
    add_pattern(&dir.path, &["--name", "P0"]);
    add_pattern(&dir.path, &["--name", "P1"]);
    add_lane(&dir.path, &["--name", "L"]);
    add_clip(&dir.path, &["--track", "L", "--pattern", "P0"]);
    add_clip(
        &dir.path,
        &["--track", "L", "--pattern", "P1", "--start", "4"],
    );

    let removed = assert_ok(&run_cli(
        &dir.path,
        &["clip", "delete", "--track", "L", "--clip", "0"],
    ));
    assert_eq!(removed["command"].as_str(), Some("clip.delete"));
    assert_eq!(removed["changed"].as_bool(), Some(true));
    assert_eq!(removed["clip"]["index"].as_u64(), Some(0));
    assert_eq!(removed["clip"]["pattern_id"].as_u64(), Some(0));
    assert_eq!(removed["clip"]["start"].as_f64(), Some(0.0));
    assert!(removed["clip"]["length"].is_null());
    assert_eq!(removed["clip"]["offset"].as_f64(), Some(0.0));
    assert_eq!(removed["clip"]["muted"].as_bool(), Some(false));

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    let clips = info["tracks"][0]["clips"].as_array().expect("clips");
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0]["pattern_id"].as_u64(), Some(1));
    assert_eq!(clips[0]["start"].as_f64(), Some(4.0));

    assert_ok(&run_cli(
        &dir.path,
        &["clip", "delete", "--track", "L", "--clip", "0"],
    ));
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["tracks"][0]["clips"].as_array().map(Vec::len), Some(0));
    assert!(dir.path.join("midi/pattern01.mid").exists());
    assert!(dir.path.join("midi/pattern02.mid").exists());

    assert_err(
        &run_cli(
            &dir.path,
            &["clip", "delete", "--track", "L", "--clip", "0"],
        ),
        "NOT_FOUND",
        3,
    );
    assert_err(
        &run_cli(
            &dir.path,
            &["clip", "delete", "--track", "L", "--clip", "nope"],
        ),
        "NOT_FOUND",
        3,
    );
}

#[test]
fn two_clips_can_share_one_pattern() {
    let dir = TempDir::new("clip-sharing");
    duration_fixture(&dir.path);
    add_clip(&dir.path, &["--track", "L", "--pattern", "P"]);
    add_clip(
        &dir.path,
        &["--track", "L", "--pattern", "P", "--start", "8"],
    );

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    let clips = info["tracks"][0]["clips"].as_array().expect("clips");
    assert_eq!(clips.len(), 2);
    for clip in clips {
        assert_eq!(clip["pattern_id"].as_u64(), Some(0));
        assert_eq!(clip["pattern_index"].as_u64(), Some(0));
        assert_eq!(clip["pattern_name"].as_str(), Some("P"));
    }
    // Second window end is 8 + 4 = 12 beats at 120 BPM = 6 s.
    assert_eq!(info["duration"].as_f64(), Some(6.0));
}

#[test]
fn track_and_pattern_ids_are_stable_across_deletes() {
    let dir = TempDir::new("id-stability");
    for name in ["A", "B", "C"] {
        add_channel(&dir.path, &["--name", name]);
    }
    for name in ["P0", "P1", "P2"] {
        add_pattern(&dir.path, &["--name", name]);
    }
    for name in ["L0", "L1", "L2"] {
        add_lane(&dir.path, &["--name", name]);
    }
    add_clip(&dir.path, &["--track", "L2", "--pattern", "P2"]);

    let removed = assert_ok(&run_cli(
        &dir.path,
        &["pattern", "delete", "--pattern", "P1"],
    ));
    assert_eq!(removed["pattern"]["id"].as_u64(), Some(1));
    assert_eq!(removed["removed_clips"].as_u64(), Some(0));

    let removed = assert_ok(&run_cli(
        &dir.path,
        &["track", "delete", "--track", "L1"],
    ));
    assert_eq!(removed["track"]["id"].as_u64(), Some(1));
    assert_eq!(removed["removed_clips"].as_u64(), Some(0));

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    let pattern_ids: Vec<u64> = info["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pattern| pattern["id"].as_u64().unwrap())
        .collect();
    let track_ids: Vec<u64> = info["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| track["id"].as_u64().unwrap())
        .collect();
    assert_eq!(pattern_ids, vec![0, 2]);
    assert_eq!(track_ids, vec![0, 2]);
    assert_eq!(
        info["tracks"][1]["clips"][0]["pattern_id"].as_u64(),
        Some(2),
        "clips keep referencing their pattern id after other deletes"
    );

    let new_pattern = add_pattern(&dir.path, &["--name", "New"]);
    assert_eq!(new_pattern["pattern"]["id"].as_u64(), Some(1));
    assert_eq!(
        new_pattern["pattern"]["file"].as_str(),
        Some("midi/pattern02_2.mid"),
        "reused id avoids overwriting the kept P1 file"
    );
    let new_lane = add_lane(&dir.path, &["--name", "NewLane"]);
    assert_eq!(new_lane["track"]["id"].as_u64(), Some(1));

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    let pattern_ids: Vec<u64> = info["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pattern| pattern["id"].as_u64().unwrap())
        .collect();
    let track_ids: Vec<u64> = info["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|track| track["id"].as_u64().unwrap())
        .collect();
    assert_eq!(pattern_ids, vec![0, 2, 1]);
    assert_eq!(track_ids, vec![0, 2, 1]);
}

#[test]
fn info_duration_is_max_clip_window_end_in_seconds() {
    let dir = TempDir::new("info-duration");
    duration_fixture(&dir.path);

    add_clip(&dir.path, &["--track", "L", "--pattern", "P"]);
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(2.0));

    // 2 + (min(1+1, 4) - 1) = 3 beats, still below the auto clip end (4).
    add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "2", "--offset", "1", "--length", "1",
        ],
    );
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(2.0));

    // 10 + (4 - 2) = 12 beats at 120 BPM = 6 s.
    add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "10", "--offset", "2",
        ],
    );
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(6.0));

    assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "60"],
    ));
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(12.0));

    // Offset beyond the pattern length is an empty window and adds nothing.
    add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "100", "--offset", "99",
        ],
    );
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(12.0));

    // An explicit length is authoritative and may extend past the pattern's
    // natural end: 20 + 100 = 120 beats at 60 BPM = 120 s.
    add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "20", "--length", "100",
        ],
    );
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(120.0));

    assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "120"],
    ));
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(60.0));

    // A silent tail is included as well: offset 0..10 on a 4-beat pattern,
    // placed at 200 -> 210 beats at 120 BPM = 105 s.
    add_clip(
        &dir.path,
        &[
            "--track", "L", "--pattern", "P", "--start", "200", "--offset", "0", "--length", "10",
        ],
    );
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["duration"].as_f64(), Some(105.0));
}

#[test]
fn help_exits_zero_and_mentions_every_command() {
    let dir = TempDir::new("help");
    let out = run_env(&dir.path, &["--help"], &[]);
    assert!(out.status.success(), "help must exit 0");
    assert!(out.stderr.is_empty());
    let text = stdout_text(&out);
    for needle in [
        "info",
        "schema",
        "channel add",
        "channel set",
        "channel delete",
        "pattern add",
        "pattern set",
        "pattern delete",
        "track add",
        "track set",
        "track delete",
        "clip add",
        "clip set",
        "clip delete",
        "notes get",
        "notes set",
        "notes add",
        "notes transpose",
        "notes clear",
        "project set",
        "export",
        "score check",
        "score apply",
        "score render",
        "--pattern",
        "--channel",
        "--clip",
        "--linked-channel",
        "--notes",
        "--notes-file",
        "@name",
        "exit",
        "MIHRAY_PROJECT",
        "MIHRAY_LOCK_TIMEOUT_MS",
    ] {
        assert!(text.contains(needle), "help missing {needle:?}");
    }
}

#[test]
fn version_prints_expected_string() {
    let dir = TempDir::new("version");
    let out = run_env(&dir.path, &["--version"], &[]);
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert_eq!(stdout_text(&out).trim(), "mihray-cli 0.1.0");
}

#[test]
fn schema_describes_the_v2_contract() {
    let dir = TempDir::new("schema");
    let value = assert_ok(&run_cli(&dir.path, &["schema"]));
    assert_eq!(value["command"].as_str(), Some("schema"));
    assert!(value["model"].is_object());
    assert!(value["notes"]["item"].is_object());
    assert_eq!(value["notes"]["units"].as_str(), Some("beats (quarter notes)"));
    assert!(value["notes"]["channel_scoping"].is_string());
    assert!(value["notes"]["container"].is_array());
    assert!(value["selectors"].is_object());
    assert_eq!(value["selectors"]["clip"].as_str(), Some("clip selection is an index within its track only"));
    assert!(value["articulation"]["values"].is_array());
    assert!(value["commands"].is_object());
    assert!(value["commands"]["channel add"].is_string());
    assert!(value["commands"]["pattern add"].is_string());
    assert!(value["commands"]["clip add"].is_string());
    assert!(value["commands"]["score apply"].is_string());
    assert!(value["env"].is_object());
    let exits = &value["exit_codes"];
    assert_eq!(exits["USAGE"].as_i64(), Some(2));
    assert_eq!(exits["NOT_FOUND"].as_i64(), Some(3));
    assert_eq!(exits["VALIDATION"].as_i64(), Some(4));
    assert_eq!(exits["IO"].as_i64(), Some(5));
    assert_eq!(exits["CONFLICT"].as_i64(), Some(6));
    assert_eq!(exits["LOCK_BUSY"].as_i64(), Some(5));
    assert_eq!(exits["INTERNAL"].as_i64(), Some(1));
}

#[test]
fn project_flag_accepts_directory_and_placement_anywhere() {
    let dir = TempDir::new("project-dir");
    fixture_project(&dir.path);
    let path = dir.path.to_str().unwrap();

    let value = assert_ok(&run_env(&dir.path, &["info", "-p", path], &[]));
    assert_eq!(value["exists"].as_bool(), Some(true));

    let joined = format!("--project={path}");
    let value = assert_ok(&run_env(&dir.path, &[joined.as_str(), "info"], &[]));
    assert_eq!(value["exists"].as_bool(), Some(true));

    let joined = format!("-p={path}");
    let value = assert_ok(&run_env(&dir.path, &[joined.as_str(), "info"], &[]));
    assert_eq!(value["exists"].as_bool(), Some(true));
}

#[test]
fn mihray_project_env_is_used_when_flag_absent() {
    let project_dir = TempDir::new("env-project");
    fixture_project(&project_dir.path);
    let other_dir = TempDir::new("env-cwd");
    let project_file = project_dir.project_path();
    let out = run_env(
        &other_dir.path,
        &["info"],
        &[("MIHRAY_PROJECT", project_file.to_str().unwrap())],
    );
    let value = assert_ok(&out);
    assert_eq!(value["exists"].as_bool(), Some(true));
    assert!(value["path"].as_str().unwrap().ends_with("project.json"));
}
