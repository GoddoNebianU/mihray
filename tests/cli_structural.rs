mod common;

use common::*;
use serde_json::{json, Value};

fn bare_track(name: &str) -> Value {
    json!({
        "name": name,
        "program": 0,
        "volume": 0.8,
        "muted": false,
        "scenes": []
    })
}

#[test]
fn info_missing_project_reports_defaults() {
    let dir = TempDir::new("info-missing");
    let out = run(&dir.path, &["-p", dir.path.to_str().unwrap(), "info"]);
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("info"));
    assert_eq!(value["exists"].as_bool(), Some(false));
    assert!(value["path"].as_str().unwrap().ends_with("project.json"));
    assert!(value["path"].as_str().unwrap().starts_with('/'));
    assert_eq!(
        value["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
    assert_eq!(value["loop"].as_bool(), Some(false));
    assert_eq!(value["tracks"].as_array().map(Vec::len), Some(0));
}

#[test]
fn info_fixture_reports_scene_details() {
    let dir = TempDir::new("info");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "info"],
    );
    let value = assert_ok(&out);
    assert_eq!(value["exists"].as_bool(), Some(true));
    let tracks = value["tracks"].as_array().expect("tracks");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["name"].as_str(), Some("Piano"));
    assert_eq!(tracks[0]["index"].as_u64(), Some(0));
    assert_eq!(tracks[0]["program"].as_u64(), Some(0));
    let scenes = tracks[0]["scenes"].as_array().expect("scenes");
    assert_eq!(scenes.len(), 1);
    assert_eq!(scenes[0]["file_exists"].as_bool(), Some(true));
    assert_eq!(scenes[0]["note_count"].as_u64(), Some(2));
    let duration = scenes[0]["duration"].as_f64().expect("duration");
    assert!((duration - 0.75).abs() < 0.01, "duration {duration}");
}

#[test]
fn scene_add_creates_unique_files_and_updates_project() {
    let dir = TempDir::new("scene-add");
    write_project(&dir.path, &project_with(vec![bare_track("Drums")]));

    let first = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "scene", "add", "--track", "0"],
    ));
    assert_eq!(first["command"].as_str(), Some("scene.add"));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["scene"]["name"].as_str(), Some("Scene 1"));
    assert_eq!(
        first["scene"]["file"].as_str(),
        Some("midi/track01_scene01.mid")
    );
    let first_midi = dir.path.join("midi/track01_scene01.mid");
    assert!(first_midi.exists());
    assert!(mihray::midi::parse_file(&first_midi).unwrap().notes.is_empty());
    let project = read_project(&dir.path);
    assert_eq!(project["tracks"][0]["scenes"].as_array().map(Vec::len), Some(1));

    let second = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "scene", "add", "--track", "0"],
    ));
    assert_eq!(second["scene"]["name"].as_str(), Some("Scene 2"));
    assert_eq!(
        second["scene"]["file"].as_str(),
        Some("midi/track01_scene02.mid")
    );
    assert_ne!(second["scene"]["file"], first["scene"]["file"]);
    let project = read_project(&dir.path);
    assert_eq!(project["tracks"][0]["scenes"].as_array().map(Vec::len), Some(2));
}

#[test]
fn scene_add_duplicate_file_is_conflict() {
    let dir = TempDir::new("scene-dup");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "scene",
            "add",
            "--track",
            "0",
            "--file",
            "midi/a.mid",
        ],
    );
    assert_err(&out, "CONFLICT", 6);
}

#[test]
fn scene_set_updates_fields_without_moving_file() {
    let dir = TempDir::new("scene-set");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "scene",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--name",
            "Chorus",
            "--start",
            "2.5",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("scene.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["scene"]["name"].as_str(), Some("Chorus"));
    assert_eq!(value["scene"]["start"].as_f64(), Some(2.5));
    let project = read_project(&dir.path);
    assert_eq!(project["tracks"][0]["scenes"][0]["name"].as_str(), Some("Chorus"));
    assert_eq!(project["tracks"][0]["scenes"][0]["file"].as_str(), Some("midi/a.mid"));

    let moved = assert_ok(&run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "scene",
            "set",
            "--track",
            "0",
            "--scene",
            "0",
            "--file",
            "midi/elsewhere.mid",
        ],
    ));
    assert_eq!(moved["scene"]["file"].as_str(), Some("midi/elsewhere.mid"));
    assert!(
        !dir.path.join("midi/elsewhere.mid").exists(),
        "scene set must not create the file"
    );
}

#[test]
fn track_add_creates_default_project_and_defaults() {
    let dir = TempDir::new("track-add");
    let first = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "track", "add"],
    ));
    assert_eq!(first["command"].as_str(), Some("track.add"));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["track"]["index"].as_u64(), Some(0));
    assert_eq!(first["track"]["name"].as_str(), Some("Track 1"));
    assert_eq!(first["track"]["program"].as_u64(), Some(0));
    assert_eq!(first["track"]["volume"].as_f64(), Some(0.8));
    assert_eq!(first["track"]["muted"].as_bool(), Some(false));
    assert!(dir.path.join("project.json").exists());

    let second = assert_ok(&run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "track", "add"],
    ));
    assert_eq!(second["track"]["name"].as_str(), Some("Track 2"));
    assert_eq!(read_project(&dir.path)["tracks"].as_array().map(Vec::len), Some(2));
}

#[test]
fn track_add_cap_is_validation_error() {
    let dir = TempDir::new("track-cap");
    let tracks: Vec<Value> = (1..=mihray::project::MAX_TRACKS)
        .map(|n| bare_track(&format!("Track {n}")))
        .collect();
    write_project(&dir.path, &project_with(tracks));
    let out = run(
        &dir.path,
        &["-p", dir.path.to_str().unwrap(), "track", "add"],
    );
    assert_err(&out, "VALIDATION", 4);
}

#[test]
fn track_add_index_nine_restricts_program() {
    let dir = TempDir::new("track-nine");
    let tracks: Vec<Value> = (1..=9).map(|n| bare_track(&format!("Track {n}"))).collect();
    write_project(&dir.path, &project_with(tracks));

    let bad = run(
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
    assert_err(&bad, "VALIDATION", 4);
    assert_eq!(
        read_project(&dir.path)["tracks"].as_array().map(Vec::len),
        Some(9),
        "failed add must not mutate project"
    );

    let good = assert_ok(&run(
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
    assert_eq!(good["track"]["index"].as_u64(), Some(9));
    assert_eq!(good["track"]["program"].as_u64(), Some(5));
}

#[test]
fn track_set_updates_and_preserves_other_fields() {
    let dir = TempDir::new("track-set");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "track",
            "set",
            "--track",
            "0",
            "--name",
            "Lead",
            "--program",
            "40",
            "--volume",
            "0.5",
            "--muted",
            "true",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["track"]["name"].as_str(), Some("Lead"));
    assert_eq!(value["track"]["program"].as_u64(), Some(40));
    assert_eq!(value["track"]["volume"].as_f64(), Some(0.5));
    assert_eq!(value["track"]["muted"].as_bool(), Some(true));
    let project = read_project(&dir.path);
    assert_eq!(project["tracks"][0]["scenes"].as_array().map(Vec::len), Some(1));
}

#[test]
fn project_set_loop_updates_project() {
    let dir = TempDir::new("project-set");
    fixture_project(&dir.path);
    let out = run(
        &dir.path,
        &[
            "-p",
            dir.path.to_str().unwrap(),
            "project",
            "set",
            "--loop",
            "true",
        ],
    );
    let value = assert_ok(&out);
    assert_eq!(value["command"].as_str(), Some("project.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["loop"].as_bool(), Some(true));
    let project = read_project(&dir.path);
    assert_eq!(project["loop_playback"].as_bool(), Some(true));
    assert_eq!(
        project["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
}

#[test]
fn help_exits_zero_and_mentions_every_command() {
    let dir = TempDir::new("help");
    let out = run(&dir.path, &["--help"]);
    assert!(out.status.success(), "help must exit 0");
    assert!(out.stderr.is_empty());
    let text = stdout_text(&out);
    for needle in [
        "info",
        "schema",
        "notes get",
        "notes set",
        "notes add",
        "notes transpose",
        "notes clear",
        "scene add",
        "scene set",
        "track add",
        "track set",
        "project set",
        "--track",
        "--scene",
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
    let out = run(&dir.path, &["--version"]);
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert_eq!(stdout_text(&out).trim(), "mihray-cli 0.1.0");
}

#[test]
fn schema_is_valid_json_describing_contract() {
    let dir = TempDir::new("schema");
    let value = assert_ok(&run(&dir.path, &["schema"]));
    assert_eq!(value["command"].as_str(), Some("schema"));
    assert!(value["notes"]["item"].is_object());
    assert!(value["notes"]["container"].is_array());
    assert!(value["selectors"].is_object());
    assert!(value["commands"].is_object());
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
    let value = assert_ok(&run(
        &dir.path,
        &["info", "-p", dir.path.to_str().unwrap()],
    ));
    assert_eq!(value["exists"].as_bool(), Some(true));

    let joined = format!("--project={}", dir.path.to_str().unwrap());
    let value = assert_ok(&run(&dir.path, &[joined.as_str(), "info"]));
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
    assert!(
        value["path"]
            .as_str()
            .unwrap()
            .ends_with("project.json")
    );
}
