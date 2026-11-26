mod common;

use std::path::Path;

use common::*;
use serde_json::{json, Value};

fn midi_notes(dir: &Path, file: &str) -> Vec<mihray::midi::MidiNote> {
    mihray::midi::parse_file(&dir.join(file))
        .expect("parse pattern midi")
        .notes
}

#[test]
fn channel_add_defaults_and_unique_midi_channels() {
    let dir = TempDir::new("channel-add");

    let first = add_channel(&dir.path, &[]);
    assert_eq!(first["command"].as_str(), Some("channel.add"));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["channel"]["index"].as_u64(), Some(0));
    assert_eq!(first["channel"]["id"].as_u64(), Some(0));
    assert_eq!(first["channel"]["name"].as_str(), Some("Channel 1"));
    assert_eq!(first["channel"]["midi_channel"].as_u64(), Some(0));
    assert_eq!(first["channel"]["program"].as_u64(), Some(0));
    assert_eq!(first["channel"]["volume"].as_f64(), Some(0.8));
    assert_eq!(first["channel"]["pan"].as_f64(), Some(0.0));
    assert_eq!(first["channel"]["muted"].as_bool(), Some(false));
    assert_eq!(first["channel"]["solo"].as_bool(), Some(false));
    assert_eq!(first["channel"]["articulation"].as_str(), Some("Sustain"));

    let second = add_channel(&dir.path, &[]);
    assert_eq!(second["channel"]["name"].as_str(), Some("Channel 2"));
    assert_eq!(second["channel"]["midi_channel"].as_u64(), Some(1));

    let explicit = add_channel(&dir.path, &["--name", "Aux", "--midi-channel", "7"]);
    assert_eq!(explicit["channel"]["name"].as_str(), Some("Aux"));
    assert_eq!(explicit["channel"]["midi_channel"].as_u64(), Some(7));

    let duplicate = run_cli(
        &dir.path,
        &["channel", "add", "--midi-channel", "7"],
    );
    let value = assert_err(&duplicate, "CONFLICT", 6);
    assert_eq!(value["error"]["details"]["midi_channel"].as_u64(), Some(7));

    let project = read_project(&dir.path);
    assert_eq!(
        project["version"].as_u64(),
        Some(u64::from(mihray::project::PROJECT_VERSION))
    );
    assert_eq!(project["channels"].as_array().map(Vec::len), Some(3));
}

#[test]
fn channel_set_updates_fields_and_reports_unchanged() {
    let dir = TempDir::new("channel-set");
    add_channel(&dir.path, &["--name", "A"]);

    let args = [
        "channel",
        "set",
        "--channel",
        "A",
        "--name",
        "Lead",
        "--midi-channel",
        "4",
        "--program",
        "40",
        "--volume",
        "0.5",
        "--pan",
        "0.25",
        "--muted",
        "true",
        "--solo",
        "true",
        "--articulation",
        "STACCATO",
    ];
    let value = assert_ok(&run_cli(&dir.path, &args));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["rewritten_notes"].as_u64(), Some(0));
    assert_eq!(value["channel"]["index"].as_u64(), Some(0));
    assert_eq!(value["channel"]["name"].as_str(), Some("Lead"));
    assert_eq!(value["channel"]["midi_channel"].as_u64(), Some(4));
    assert_eq!(value["channel"]["program"].as_u64(), Some(40));
    assert_eq!(value["channel"]["volume"].as_f64(), Some(0.5));
    assert_eq!(value["channel"]["pan"].as_f64(), Some(0.25));
    assert_eq!(value["channel"]["muted"].as_bool(), Some(true));
    assert_eq!(value["channel"]["solo"].as_bool(), Some(true));
    assert_eq!(value["channel"]["articulation"].as_str(), Some("Staccato"));

    let project = read_project(&dir.path);
    assert_eq!(project["channels"][0]["articulation"].as_str(), Some("staccato"));

    let mut repeat_args = args;
    repeat_args[3] = "Lead";
    let repeat = assert_ok(&run_cli(&dir.path, &repeat_args));
    assert_eq!(
        repeat["changed"].as_bool(),
        Some(false),
        "identical channel settings must not report changed"
    );
}

#[test]
fn channel_set_midi_channel_rewrites_notes_across_patterns() {
    let dir = TempDir::new("channel-rewrite");
    add_channel(&dir.path, &["--name", "A"]);
    add_channel(&dir.path, &["--name", "B"]);
    add_pattern(&dir.path, &["--name", "P1"]);
    add_pattern(&dir.path, &["--name", "P2"]);

    let mixed = notes_json(&[
        note(0, 60, 100, 0.0, 1.0),
        note(1, 36, 110, 0.0, 2.0),
        note(0, 62, 100, 2.0, 1.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "P1", "--notes", &mixed],
    ));
    let scoped = notes_json(&[note_without_channel(70, 90, 0.0, 1.0)]);
    assert_ok(&run_cli(
        &dir.path,
        &[
            "notes",
            "set",
            "--pattern",
            "P2",
            "--channel",
            "A",
            "--notes",
            &scoped,
        ],
    ));

    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "channel",
            "set",
            "--channel",
            "A",
            "--midi-channel",
            "3",
        ],
    ));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(
        value["rewritten_notes"].as_u64(),
        Some(3),
        "two notes in P1 plus one in P2 move from channel 0 to 3"
    );
    assert_eq!(value["channel"]["midi_channel"].as_u64(), Some(3));

    let p1 = assert_ok(&run_cli(&dir.path, &["notes", "get", "--pattern", "P1"]));
    let channels: Vec<u64> = p1["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["channel"].as_u64().unwrap())
        .collect();
    assert_eq!(channels, vec![1, 3, 3]);
    let keys: Vec<u64> = p1["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["key"].as_u64().unwrap())
        .collect();
    assert_eq!(keys, vec![36, 60, 62]);

    let p2 = assert_ok(&run_cli(
        &dir.path,
        &["notes", "get", "--pattern", "P2", "--channel", "A"],
    ));
    assert_eq!(p2["note_count"].as_u64(), Some(1));
    assert_eq!(p2["notes"][0]["channel"].as_u64(), Some(3));

    let conflict = run_cli(
        &dir.path,
        &[
            "channel",
            "set",
            "--channel",
            "B",
            "--midi-channel",
            "3",
        ],
    );
    let value = assert_err(&conflict, "CONFLICT", 6);
    assert_eq!(value["error"]["details"]["midi_channel"].as_u64(), Some(3));
    assert_eq!(
        read_project(&dir.path)["channels"][1]["midi_channel"].as_u64(),
        Some(1)
    );
}

#[test]
fn channel_set_midi_channel_to_drums_clamps_program() {
    let dir = TempDir::new("channel-drum-clamp");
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

    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "channel",
            "set",
            "--channel",
            "A",
            "--midi-channel",
            "9",
        ],
    ));
    assert_eq!(value["channel"]["midi_channel"].as_u64(), Some(9));
    assert_eq!(value["channel"]["program"].as_u64(), Some(8));
    assert_eq!(value["rewritten_notes"].as_u64(), Some(1));

    let project = read_project(&dir.path);
    assert_eq!(project["channels"][0]["program"].as_u64(), Some(8));
    assert_eq!(
        midi_notes(&dir.path, "midi/pattern01.mid")[0].channel,
        9
    );
}

#[test]
fn channel_delete_is_metadata_only_and_reports_orphans() {
    let dir = TempDir::new("channel-delete");
    add_channel(&dir.path, &["--name", "A"]);
    add_channel(&dir.path, &["--name", "B"]);
    add_pattern(&dir.path, &["--name", "Pat"]);
    add_lane(&dir.path, &["--name", "Lane", "--linked-channel", "A"]);
    let notes = notes_json(&[
        note(0, 60, 100, 0.0, 1.0),
        note(0, 62, 100, 1.0, 1.0),
        note(1, 36, 110, 0.0, 2.0),
    ]);
    assert_ok(&run_cli(
        &dir.path,
        &["notes", "set", "--pattern", "Pat", "--notes", &notes],
    ));

    let value = assert_ok(&run_cli(
        &dir.path,
        &["channel", "delete", "--channel", "A"],
    ));
    assert_eq!(value["command"].as_str(), Some("channel.delete"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["channel"]["index"].as_u64(), Some(0));
    assert_eq!(value["channel"]["id"].as_u64(), Some(0));
    assert_eq!(value["channel"]["name"].as_str(), Some("A"));
    assert_eq!(value["channel"]["midi_channel"].as_u64(), Some(0));

    let project = read_project(&dir.path);
    assert_eq!(project["channels"].as_array().map(Vec::len), Some(1));
    assert_eq!(project["channels"][0]["name"].as_str(), Some("B"));
    assert!(
        project["tracks"][0]["linked_channel"].is_null(),
        "deleting a channel must clear track links to it"
    );
    assert!(dir.path.join("midi/pattern01.mid").exists());

    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["orphan_notes"].as_u64(), Some(2));
    assert_eq!(info["patterns"][0]["note_count"].as_u64(), Some(3));
    assert_eq!(info["patterns"][0]["notes_by_channel"], json!({"0": 2, "1": 1}));

    let again = run_cli(&dir.path, &["channel", "delete", "--channel", "A"]);
    assert_err(&again, "NOT_FOUND", 3);

    assert_ok(&run_cli(
        &dir.path,
        &["channel", "delete", "--channel", "B"],
    ));
    let info = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(info["channels"].as_array().map(Vec::len), Some(0));
    assert_eq!(info["orphan_notes"].as_u64(), Some(3));
}

#[test]
fn pattern_add_creates_unique_files_at_project_bpm() {
    let dir = TempDir::new("pattern-add");
    assert_ok(&run_cli(&dir.path, &["project", "set", "--bpm", "90"]));

    let first = add_pattern(&dir.path, &["--name", "Beat"]);
    assert_eq!(first["command"].as_str(), Some("pattern.add"));
    assert_eq!(first["changed"].as_bool(), Some(true));
    assert_eq!(first["pattern"]["index"].as_u64(), Some(0));
    assert_eq!(first["pattern"]["id"].as_u64(), Some(0));
    assert_eq!(first["pattern"]["name"].as_str(), Some("Beat"));
    assert_eq!(first["pattern"]["file"].as_str(), Some("midi/pattern01.mid"));
    let parsed = mihray::midi::parse_file(&dir.path.join("midi/pattern01.mid")).unwrap();
    assert!(parsed.notes.is_empty());
    assert_eq!(parsed.ppq, 480);
    assert!((parsed.bpm - 90.0).abs() < 0.01, "got {}", parsed.bpm);

    let second = add_pattern(&dir.path, &[]);
    assert_eq!(second["pattern"]["name"].as_str(), Some("Pattern 1"));
    assert_eq!(second["pattern"]["file"].as_str(), Some("midi/pattern02.mid"));

    let third = add_pattern(&dir.path, &[]);
    assert_eq!(third["pattern"]["name"].as_str(), Some("Pattern 2"));
    assert_eq!(third["pattern"]["file"].as_str(), Some("midi/pattern03.mid"));

    let duplicate_name = run_cli(&dir.path, &["pattern", "add", "--name", "Beat"]);
    assert_err(&duplicate_name, "CONFLICT", 6);

    let duplicate_file = run_cli(
        &dir.path,
        &["pattern", "add", "--file", "midi/pattern01.mid"],
    );
    let value = assert_err(&duplicate_file, "CONFLICT", 6);
    assert_eq!(
        value["error"]["details"]["file"].as_str(),
        Some("midi/pattern01.mid")
    );
}

#[test]
fn pattern_set_updates_metadata_only() {
    let dir = TempDir::new("pattern-set");
    fixture_project(&dir.path);

    let renamed = assert_ok(&run_cli(
        &dir.path,
        &["pattern", "set", "--pattern", "Verse", "--name", "Chorus"],
    ));
    assert_eq!(renamed["changed"].as_bool(), Some(true));
    assert_eq!(renamed["pattern"]["name"].as_str(), Some("Chorus"));
    assert_eq!(renamed["pattern"]["file"].as_str(), Some("midi/a.mid"));
    assert!(dir.path.join("midi/a.mid").exists());

    let moved = assert_ok(&run_cli(
        &dir.path,
        &[
            "pattern",
            "set",
            "--pattern",
            "Chorus",
            "--file",
            "midi/elsewhere.mid",
        ],
    ));
    assert_eq!(moved["pattern"]["file"].as_str(), Some("midi/elsewhere.mid"));
    assert!(
        !dir.path.join("midi/elsewhere.mid").exists(),
        "pattern set must not create the file"
    );

    let repeat = assert_ok(&run_cli(
        &dir.path,
        &[
            "pattern",
            "set",
            "--pattern",
            "Chorus",
            "--file",
            "midi/elsewhere.mid",
        ],
    ));
    assert_eq!(repeat["changed"].as_bool(), Some(false));

    add_pattern(&dir.path, &["--name", "Other"]);
    let conflict = run_cli(
        &dir.path,
        &[
            "pattern",
            "set",
            "--pattern",
            "Chorus",
            "--file",
            "midi/pattern02.mid",
        ],
    );
    assert_err(&conflict, "CONFLICT", 6);

    let ghost = run_cli(
        &dir.path,
        &["pattern", "set", "--pattern", "Ghost", "--name", "X"],
    );
    assert_err(&ghost, "NOT_FOUND", 3);
}

#[test]
fn pattern_delete_cascades_clips_and_keeps_file() {
    let dir = TempDir::new("pattern-delete");
    add_pattern(&dir.path, &["--name", "Verse"]);
    add_pattern(&dir.path, &["--name", "Other"]);
    add_lane(&dir.path, &["--name", "T1"]);
    add_lane(&dir.path, &["--name", "T2"]);
    add_clip(&dir.path, &["--track", "T1", "--pattern", "Verse"]);
    add_clip(&dir.path, &["--track", "T1", "--pattern", "Other", "--start", "4"]);
    add_clip(&dir.path, &["--track", "T2", "--pattern", "Verse"]);

    let value = assert_ok(&run_cli(
        &dir.path,
        &["pattern", "delete", "--pattern", "Verse"],
    ));
    assert_eq!(value["command"].as_str(), Some("pattern.delete"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["pattern"]["index"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["id"].as_u64(), Some(0));
    assert_eq!(value["pattern"]["name"].as_str(), Some("Verse"));
    assert_eq!(value["removed_clips"].as_u64(), Some(2));

    let project = read_project(&dir.path);
    assert_eq!(project["patterns"].as_array().map(Vec::len), Some(1));
    assert_eq!(project["patterns"][0]["id"].as_u64(), Some(1));
    assert_eq!(project["tracks"][0]["clips"].as_array().map(Vec::len), Some(1));
    assert_eq!(project["tracks"][1]["clips"].as_array().map(Vec::len), Some(0));
    assert!(dir.path.join("midi/pattern01.mid").exists());
    assert!(dir.path.join("midi/pattern02.mid").exists());

    let ghost = run_cli(
        &dir.path,
        &["pattern", "delete", "--pattern", "Ghost"],
    );
    assert_err(&ghost, "NOT_FOUND", 3);
}

#[test]
fn track_add_set_delete_linked_channel_and_flags() {
    let dir = TempDir::new("track-lifecycle");
    add_channel(&dir.path, &["--name", "A"]);
    add_channel(&dir.path, &["--name", "B"]);

    let lane = add_lane(&dir.path, &["--name", "Lane", "--linked-channel", "A"]);
    assert_eq!(lane["command"].as_str(), Some("track.add"));
    assert_eq!(lane["changed"].as_bool(), Some(true));
    assert_eq!(lane["track"]["index"].as_u64(), Some(0));
    assert_eq!(lane["track"]["id"].as_u64(), Some(0));
    assert_eq!(lane["track"]["name"].as_str(), Some("Lane"));
    assert_eq!(lane["track"]["muted"].as_bool(), Some(false));
    assert_eq!(lane["track"]["solo"].as_bool(), Some(false));
    assert_eq!(lane["track"]["linked_channel"].as_u64(), Some(0));
    assert_eq!(lane["track"]["clip_count"].as_u64(), Some(0));

    assert_err(
        &run_cli(&dir.path, &["track", "add", "--name", "Lane"]),
        "CONFLICT",
        6,
    );
    assert_err(
        &run_cli(
            &dir.path,
            &["track", "add", "--linked-channel", "Ghost"],
        ),
        "NOT_FOUND",
        3,
    );

    let unlinked = add_lane(&dir.path, &["--name", "Empty", "--linked-channel", "none"]);
    assert!(unlinked["track"]["linked_channel"].is_null());

    let set_args = [
        "track",
        "set",
        "--track",
        "Lane",
        "--muted",
        "true",
        "--solo",
        "true",
        "--linked-channel",
        "B",
    ];
    let updated = assert_ok(&run_cli(&dir.path, &set_args));
    assert_eq!(updated["changed"].as_bool(), Some(true));
    assert_eq!(updated["track"]["muted"].as_bool(), Some(true));
    assert_eq!(updated["track"]["solo"].as_bool(), Some(true));
    assert_eq!(updated["track"]["linked_channel"].as_u64(), Some(1));

    let repeat = assert_ok(&run_cli(&dir.path, &set_args));
    assert_eq!(repeat["changed"].as_bool(), Some(false));

    let cleared = assert_ok(&run_cli(
        &dir.path,
        &["track", "set", "--track", "Lane", "--linked-channel", "none"],
    ));
    assert!(cleared["track"]["linked_channel"].is_null());
    assert_eq!(cleared["changed"].as_bool(), Some(true));

    assert_err(
        &run_cli(&dir.path, &["track", "set", "--track", "Ghost", "--muted", "true"]),
        "NOT_FOUND",
        3,
    );

    add_pattern(&dir.path, &["--name", "Pat"]);
    add_clip(&dir.path, &["--track", "Lane", "--pattern", "Pat"]);
    let deleted = assert_ok(&run_cli(
        &dir.path,
        &["track", "delete", "--track", "Lane"],
    ));
    assert_eq!(deleted["command"].as_str(), Some("track.delete"));
    assert_eq!(deleted["changed"].as_bool(), Some(true));
    assert_eq!(deleted["removed_clips"].as_u64(), Some(1));
    assert_eq!(deleted["track"]["index"].as_u64(), Some(0));
    assert_eq!(deleted["track"]["name"].as_str(), Some("Lane"));

    let project = read_project(&dir.path);
    assert_eq!(project["tracks"].as_array().map(Vec::len), Some(1));
    assert_eq!(project["tracks"][0]["name"].as_str(), Some("Empty"));
    assert!(dir.path.join("midi/pattern01.mid").exists());

    assert_err(
        &run_cli(&dir.path, &["track", "delete", "--track", "Lane"]),
        "NOT_FOUND",
        3,
    );
}

#[test]
fn project_set_all_fields_and_validation() {
    let dir = TempDir::new("project-set");
    fixture_project(&dir.path);

    let value = assert_ok(&run_cli(
        &dir.path,
        &[
            "project",
            "set",
            "--loop",
            "true",
            "--soundfont",
            "/tmp/custom.sf2",
            "--bpm",
            "90",
            "--key",
            "Dm",
        ],
    ));
    assert_eq!(value["command"].as_str(), Some("project.set"));
    assert_eq!(value["changed"].as_bool(), Some(true));
    assert_eq!(value["loop"].as_bool(), Some(true));
    assert_eq!(value["soundfont"].as_str(), Some("/tmp/custom.sf2"));
    assert_eq!(value["bpm"].as_f64(), Some(90.0));
    assert_eq!(value["key"].as_str(), Some("Dm"));

    let project = read_project(&dir.path);
    assert_eq!(project["loop_playback"].as_bool(), Some(true));
    assert_eq!(project["soundfont"].as_str(), Some("/tmp/custom.sf2"));
    assert_eq!(project["bpm"].as_f64(), Some(90.0));
    assert_eq!(project["key"].as_str(), Some("Dm"));

    let off = assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--loop", "false"],
    ));
    assert_eq!(off["loop"].as_bool(), Some(false));
    assert_eq!(off["changed"].as_bool(), Some(true));

    for (option, bad) in [
        ("--bpm", "10"),
        ("--bpm", "500"),
        ("--bpm", "abc"),
        ("--key", "H"),
        ("--soundfont", ""),
        ("--loop", "maybe"),
    ] {
        let out = run_cli(&dir.path, &["project", "set", option, bad]);
        assert_err(&out, "VALIDATION", 4);
    }
    let project = read_project(&dir.path);
    assert_eq!(project["bpm"].as_f64(), Some(90.0));
    assert_eq!(project["key"].as_str(), Some("Dm"));
    assert_eq!(project["soundfont"].as_str(), Some("/tmp/custom.sf2"));
    assert_eq!(project["loop_playback"].as_bool(), Some(false));

    assert_err(
        &run_cli(&dir.path, &["project", "set"]),
        "USAGE",
        2,
    );
}

#[test]
fn project_set_bootstraps_missing_project() {
    let dir = TempDir::new("project-bootstrap");
    let value = assert_ok(&run_cli(
        &dir.path,
        &["project", "set", "--bpm", "100", "--key", "G"],
    ));
    assert_eq!(value["bpm"].as_f64(), Some(100.0));
    assert_eq!(value["key"].as_str(), Some("G"));
    assert_eq!(value["changed"].as_bool(), Some(true));

    let project = read_project(&dir.path);
    assert_eq!(
        project["version"].as_u64(),
        Some(u64::from(mihray::project::PROJECT_VERSION))
    );
    assert_eq!(project["bpm"].as_f64(), Some(100.0));
    assert_eq!(project["key"].as_str(), Some("G"));
    assert_eq!(
        project["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
    assert_eq!(project["loop_playback"].as_bool(), Some(false));
    assert_eq!(project["channels"], json!([]));
    assert_eq!(project["patterns"], json!([]));
    assert_eq!(project["tracks"], json!([]));
}

#[test]
fn info_fixture_reports_v2_shape() {
    let dir = TempDir::new("info");
    fixture_project(&dir.path);

    let value = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(value["command"].as_str(), Some("info"));
    assert_eq!(value["exists"].as_bool(), Some(true));
    assert_eq!(
        value["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
    assert_eq!(value["loop"].as_bool(), Some(false));
    assert_eq!(value["bpm"].as_f64(), Some(120.0));
    assert_eq!(value["key"].as_str(), Some("C"));
    assert_eq!(value["orphan_notes"].as_u64(), Some(0));
    let duration = value["duration"].as_f64().expect("duration");
    assert!((duration - 0.75).abs() < 0.01, "duration {duration}");

    let channels = value["channels"].as_array().expect("channels");
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0]["index"].as_u64(), Some(0));
    assert_eq!(channels[0]["id"].as_u64(), Some(0));
    assert_eq!(channels[0]["name"].as_str(), Some("Piano"));
    assert_eq!(channels[0]["midi_channel"].as_u64(), Some(0));
    assert_eq!(channels[0]["program"].as_u64(), Some(0));
    assert_eq!(channels[0]["volume"].as_f64(), Some(0.8));
    assert_eq!(channels[0]["pan"].as_f64(), Some(0.0));
    assert_eq!(channels[0]["muted"].as_bool(), Some(false));
    assert_eq!(channels[0]["solo"].as_bool(), Some(false));
    assert_eq!(channels[0]["articulation"].as_str(), Some("Sustain"));

    let patterns = value["patterns"].as_array().expect("patterns");
    assert_eq!(patterns.len(), 1);
    assert_eq!(patterns[0]["index"].as_u64(), Some(0));
    assert_eq!(patterns[0]["id"].as_u64(), Some(0));
    assert_eq!(patterns[0]["name"].as_str(), Some("Verse"));
    assert_eq!(patterns[0]["file"].as_str(), Some("midi/a.mid"));
    assert_eq!(patterns[0]["file_exists"].as_bool(), Some(true));
    assert_eq!(patterns[0]["note_count"].as_u64(), Some(2));
    assert_eq!(patterns[0]["notes_by_channel"], json!({"0": 2}));

    let tracks = value["tracks"].as_array().expect("tracks");
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0]["index"].as_u64(), Some(0));
    assert_eq!(tracks[0]["id"].as_u64(), Some(0));
    assert_eq!(tracks[0]["name"].as_str(), Some("Piano"));
    assert_eq!(tracks[0]["muted"].as_bool(), Some(false));
    assert_eq!(tracks[0]["solo"].as_bool(), Some(false));
    assert_eq!(tracks[0]["linked_channel"].as_u64(), Some(0));
    let clips = tracks[0]["clips"].as_array().expect("clips");
    assert_eq!(clips.len(), 1);
    assert_eq!(clips[0]["index"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_id"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_index"].as_u64(), Some(0));
    assert_eq!(clips[0]["pattern_name"].as_str(), Some("Verse"));
    assert_eq!(clips[0]["start"].as_f64(), Some(0.0));
    assert!(clips[0]["length"].is_null());
    assert_eq!(clips[0]["offset"].as_f64(), Some(0.0));
    assert_eq!(clips[0]["muted"].as_bool(), Some(false));
}

#[test]
fn info_missing_project_reports_defaults() {
    let dir = TempDir::new("info-missing");
    let value = assert_ok(&run_cli(&dir.path, &["info"]));
    assert_eq!(value["command"].as_str(), Some("info"));
    assert_eq!(value["exists"].as_bool(), Some(false));
    let path = value["path"].as_str().expect("path");
    assert!(path.starts_with('/'));
    assert!(path.ends_with("project.json"));
    assert_eq!(
        value["soundfont"].as_str(),
        Some(mihray::project::DEFAULT_SOUNDFONT)
    );
    assert_eq!(value["loop"].as_bool(), Some(false));
    assert_eq!(value["bpm"].as_f64(), Some(120.0));
    assert_eq!(value["key"].as_str(), Some("C"));
    assert_eq!(value["duration"].as_f64(), Some(0.0));
    assert_eq!(value["channels"].as_array().map(Vec::len), Some(0));
    assert_eq!(value["patterns"].as_array().map(Vec::len), Some(0));
    assert_eq!(value["tracks"].as_array().map(Vec::len), Some(0));
    assert_eq!(value["orphan_notes"].as_u64(), Some(0));
}

#[test]
fn legacy_project_is_rejected() {
    let dir = TempDir::new("legacy-rejected");
    std::fs::write(
        dir.path.join("project.json"),
        r#"{"tracks":[{"name":"Piano","scenes":[]}]}"#,
    )
    .unwrap();
    let value = assert_err(&run_cli(&dir.path, &["info"]), "IO", 5);
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("不支持的工程版本"), "{message}");
}
