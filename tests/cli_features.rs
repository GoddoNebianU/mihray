mod common;

use common::*;
use serde_json::{json, Value};

fn raw_track(name: &str, channel: Option<u8>) -> Value {
    let mut track = json!({
        "name": name,
        "program": 0,
        "volume": 0.8,
        "muted": false,
        "scenes": []
    });
    if let Some(channel) = channel {
        track["channel"] = json!(channel);
    }
    track
}

fn project_doc(bpm: f64, key: &str, tracks: Vec<Value>) -> Value {
    json!({
        "soundfont": mihray::project::DEFAULT_SOUNDFONT,
        "loop_playback": false,
        "bpm": bpm,
        "key": key,
        "tracks": tracks
    })
}

#[test]
fn track_delete_removes_metadata_and_preserves_midi() {
    let dir = TempDir::new("track-delete");
    fixture_project(&dir.path);
    let midi = dir.path.join("midi/a.mid");
    assert!(midi.exists(), "fixture midi should exist");

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "delete",
            "--track",
            "0",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("track.delete"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["track"]["index"].as_u64(), Some(0));
    assert_eq!(value["track"]["name"].as_str(), Some("Piano"));
    assert_eq!(value["track"]["channel"].as_u64(), Some(0));
    assert_eq!(value["track"]["scene_count"].as_u64(), Some(1));

    assert!(midi.exists(), "track delete must not delete the .mid file");
    assert_eq!(
        read_project(&dir.path)["tracks"].as_array().map(Vec::len),
        Some(0)
    );

    let again = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "delete",
            "--track",
            "0",
        ],
    );
    assert_err(&again, "NOT_FOUND", 3);
}

#[test]
fn scene_delete_removes_metadata_and_preserves_file() {
    let dir = TempDir::new("scene-delete");
    fixture_project(&dir.path);
    let midi = dir.path.join("midi/a.mid");

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "scene",
            "delete",
            "--track",
            "0",
            "--scene",
            "0",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("scene.delete"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["track"]["index"].as_u64(), Some(0));
    assert_eq!(value["scene"]["index"].as_u64(), Some(0));
    assert_eq!(value["scene"]["name"].as_str(), Some("Verse"));
    assert_eq!(value["scene"]["file"].as_str(), Some("midi/a.mid"));

    assert!(midi.exists(), "scene delete must not delete the .mid file");
    assert_eq!(
        read_project(&dir.path)["tracks"][0]["scenes"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );

    let again = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "scene",
            "delete",
            "--track",
            "0",
            "--scene",
            "0",
        ],
    );
    assert_err(&again, "NOT_FOUND", 3);
}

#[test]
fn track_delete_keeps_stable_channels_and_reuses_freed_channel() {
    let dir = TempDir::new("track-delete-channels");
    write_project(
        &dir.path,
        &project_with(vec![
            raw_track("A", None),
            raw_track("B", None),
            raw_track("C", None),
        ]),
    );

    let deleted = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "delete",
            "--track",
            "1",
        ],
    ));
    assert_eq!(deleted["track"]["name"].as_str(), Some("B"));
    assert_eq!(deleted["track"]["channel"].as_u64(), Some(1));

    let info = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "info"],
    ));
    let tracks = info["tracks"].as_array().expect("tracks");
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0]["name"].as_str(), Some("A"));
    assert_eq!(tracks[0]["channel"].as_u64(), Some(0));
    assert_eq!(tracks[1]["name"].as_str(), Some("C"));
    assert_eq!(
        tracks[1]["channel"].as_u64(),
        Some(2),
        "remaining tracks must keep their stable channel after deleting a middle track"
    );

    let added = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "track", "add"],
    ));
    assert_eq!(
        added["track"]["channel"].as_u64(),
        Some(1),
        "track add reuses the smallest free channel"
    );
}

#[test]
fn track_solo_add_set_and_info() {
    let dir = TempDir::new("track-solo");
    let added = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "add",
            "--name",
            "Lead",
            "--solo",
            "true",
        ],
    ));
    assert_eq!(added["track"]["solo"].as_bool(), Some(true));
    assert_eq!(added["track"]["channel"].as_u64(), Some(0));

    let info = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "info"],
    ));
    assert_eq!(info["tracks"][0]["solo"].as_bool(), Some(true));
    assert_eq!(info["tracks"][0]["channel"].as_u64(), Some(0));

    let off = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "0",
            "--solo",
            "false",
        ],
    ));
    assert_eq!(off["changed"].as_bool(), Some(true));
    assert_eq!(off["track"]["solo"].as_bool(), Some(false));
    assert_eq!(
        read_project(&dir.path)["tracks"][0]["solo"].as_bool(),
        Some(false)
    );
}

#[test]
fn project_set_bpm_and_key_and_validation() {
    let dir = TempDir::new("project-bpm-key");
    fixture_project(&dir.path);

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "project",
            "set",
            "--bpm",
            "90",
            "--key",
            "Dm",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("project.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["bpm"].as_f64(), Some(90.0));
    assert_eq!(value["key"].as_str(), Some("Dm"));
    let project = read_project(&dir.path);
    assert_eq!(project["bpm"].as_f64(), Some(90.0));
    assert_eq!(project["key"].as_str(), Some("Dm"));

    let info = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "info"],
    ));
    assert_eq!(info["bpm"].as_f64(), Some(90.0));
    assert_eq!(info["key"].as_str(), Some("Dm"));

    for bad in [("--bpm", "10"), ("--bpm", "500"), ("--key", "H")] {
        let out = run(
            &dir.path,
            &[
                "-p",
                dir.path.to_str().unwrap(),
                "project",
                "set",
                bad.0,
                bad.1,
            ],
        );
        assert_err(&out, "VALIDATION", 4);
    }
    let project = read_project(&dir.path);
    assert_eq!(project["bpm"].as_f64(), Some(90.0));
    assert_eq!(project["key"].as_str(), Some("Dm"));

    let empty = run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "project", "set"],
    );
    assert_err(&empty, "USAGE", 2);
}

#[test]
fn project_set_bootstraps_missing_project() {
    let dir = TempDir::new("project-bootstrap");
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "project",
            "set",
            "--bpm",
            "100",
            "--key",
            "G",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["bpm"].as_f64(), Some(100.0));
    assert_eq!(value["key"].as_str(), Some("G"));
    let project = read_project(&dir.path);
    assert_eq!(project["bpm"].as_f64(), Some(100.0));
    assert_eq!(project["key"].as_str(), Some("G"));
    assert_eq!(
        project["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
    assert_eq!(project["loop_playback"].as_bool(), Some(false));
}

#[test]
fn legacy_project_defaults_bpm_key_and_channels() {
    let dir = TempDir::new("legacy-defaults");
    std::fs::write(
        dir.path.join("project.json"),
        r#"{"tracks":[{"name":"A","scenes":[]},{"name":"B","scenes":[]}]}"#,
    )
    .unwrap();

    let info = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "info"],
    ));
    assert_eq!(info["bpm"].as_f64(), Some(120.0));
    assert_eq!(info["key"].as_str(), Some("C"));
    let tracks = info["tracks"].as_array().expect("tracks");
    assert_eq!(tracks[0]["channel"].as_u64(), Some(0));
    assert_eq!(tracks[1]["channel"].as_u64(), Some(1));
    assert_eq!(tracks[0]["solo"].as_bool(), Some(false));
    assert_eq!(tracks[1]["solo"].as_bool(), Some(false));
}

#[test]
fn notes_get_reports_project_bpm_and_file_bpm() {
    let dir = TempDir::new("notes-bpm");
    let notes = vec![mihray::midi::MidiNote {
        key: 60,
        velocity: 100,
        start: 0.0,
        length: 1.0,
    }];
    mihray::midi::write_notes(&dir.path.join("midi/a.mid"), &notes, 120.0, 480).unwrap();
    write_project(
        &dir.path,
        &project_doc(90.0, "C", vec![track("Piano", "Verse", "midi/a.mid")]),
    );

    let get = assert_ok(&run(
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
    ));
    assert_eq!(get["bpm"].as_f64(), Some(90.0));
    assert_eq!(get["file_bpm"].as_f64(), Some(120.0));
    assert_eq!(get["ppq"].as_u64(), Some(480));

    let set = assert_ok(&run(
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
            r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0}]"#,
        ],
    ));
    assert_eq!(
        set["bpm"].as_f64(),
        Some(90.0),
        "notes set must write project bpm"
    );
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/a.mid")).unwrap();
    assert!(
        (parsed.bpm - 90.0).abs() < 0.01,
        "written file bpm should follow project bpm, got {}",
        parsed.bpm
    );
    assert_eq!(parsed.ppq, 480);
}

#[test]
fn notes_bpm_option_is_usage_error() {
    let dir = TempDir::new("notes-bpm-usage");
    fixture_project(&dir.path);
    let set = run(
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
            "--bpm",
            "100",
        ],
    );
    assert_err(&set, "USAGE", 2);

    let add = run(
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
            "[]",
            "--bpm",
            "100",
        ],
    );
    assert_err(&add, "USAGE", 2);
}

#[test]
fn track_add_orders_channels_and_applies_drum_rule_by_channel() {
    let dir = TempDir::new("track-channels");
    for _ in 0..9 {
        assert_ok(&run(
            &dir.path,
            &["-p", dir.path.to_str().unwrap(), "track", "add"],
        ));
    }

    let drum = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "add",
            "--program",
            "20",
        ],
    );
    assert_err(&drum, "VALIDATION", 4);
    assert_eq!(
        read_project(&dir.path)["tracks"].as_array().map(Vec::len),
        Some(9),
        "failed add must not mutate the project"
    );

    let drums = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "add",
            "--program",
            "5",
        ],
    ));
    assert_eq!(drums["track"]["index"].as_u64(), Some(9));
    assert_eq!(
        drums["track"]["channel"].as_u64(),
        Some(9),
        "tenth track takes the smallest free channel (9)"
    );

    let melodic = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "add",
            "--program",
            "20",
        ],
    ));
    assert_eq!(
        melodic["track"]["channel"].as_u64(),
        Some(10),
        "next track takes channel 10 and accepts any program"
    );
    assert_eq!(melodic["track"]["program"].as_u64(), Some(20));
}

#[test]
fn track_set_program_drum_rule_uses_effective_channel_not_index() {
    let dir = TempDir::new("track-drum-effective");
    write_project(
        &dir.path,
        &project_with(vec![
            raw_track("DrumChannel", Some(9)),
            raw_track("Melodic", Some(0)),
        ]),
    );

    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "0",
            "--program",
            "20",
        ],
    );
    assert_err(&out, "VALIDATION", 4);

    let allowed = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "1",
            "--program",
            "20",
        ],
    );
    assert_ok(&allowed);

    let drums = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "0",
            "--program",
            "5",
        ],
    ));
    assert_eq!(drums["track"]["program"].as_u64(), Some(5));
}

#[test]
fn scene_add_creates_empty_midi_at_project_bpm() {
    let dir = TempDir::new("scene-add-project-bpm");
    let mut project = project_with(vec![raw_track("Piano", None)]);
    project["bpm"] = json!(90.0);
    write_project(&dir.path, &project);

    let out = run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "scene", "add", "--track", "0"],
    );
    let value = assert_ok(&out);
    let file = value["scene"]["file"].as_str().expect("scene file");
    let parsed = mihray::midi::parse_file(&dir.path.join(file)).expect("parse scene midi");
    assert!(
        (parsed.bpm - 90.0).abs() < 1e-3,
        "scene midi bpm {} should follow project bpm",
        parsed.bpm
    );
}

#[test]
fn info_duration_uses_project_bpm() {
    let dir = TempDir::new("info-project-bpm");
    fixture_project(&dir.path);
    assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "project", "set", "--bpm", "60"],
    ));

    let info = assert_ok(&run(&dir.path, &["-p", dir.path.to_str().unwrap(), "info"]));
    let duration = info["tracks"][0]["scenes"][0]["duration"]
        .as_f64()
        .expect("duration");
    // Fixture notes end at beat 1.5; at 60 BPM that is 1.5 s.
    assert!(
        (duration - 1.5).abs() < 0.02,
        "duration {duration} should use project bpm"
    );
}

#[test]
fn notes_set_repeated_identical_call_is_unchanged_at_project_bpm() {
    let dir = TempDir::new("notes-repeat-unchanged");
    fixture_project(&dir.path);
    assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "project", "set", "--bpm", "90"],
    ));
    let notes = r#"[{"key":60,"velocity":100,"start":0.0,"length":1.0}]"#;
    let first = assert_ok(&run(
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
    ));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert!((first["file_bpm"].as_f64().unwrap() - 90.0).abs() < 1e-3);

    let second = assert_ok(&run(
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
    ));
    assert_eq!(
        second["changed"].as_bool(),
        Some(false),
        "identical notes at the same project BPM must not rewrite/report changed"
    );
}
