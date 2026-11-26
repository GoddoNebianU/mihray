#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const EXE: &str = env!("CARGO_BIN_EXE_mihray-cli");

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique, self-cleaning temporary directory. Safe for parallel test runs.
pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "mihray-cli-test-{}-{}-{}-{}",
            std::process::id(),
            nanos,
            count,
            tag
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub fn project_path(&self) -> PathBuf {
        self.path.join("project.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Run the CLI with `-p <dir>` prepended so the temp project is targeted.
pub fn run_cli(dir: &Path, args: &[&str]) -> Output {
    let project = dir.to_str().expect("temp dir path is utf-8");
    let mut full: Vec<&str> = Vec::with_capacity(args.len() + 2);
    full.push("-p");
    full.push(project);
    full.extend_from_slice(args);
    Command::new(EXE)
        .args(&full)
        .current_dir(dir)
        .output()
        .expect("spawn mihray-cli")
}

/// Alias kept for tests that prefer the shorter name.
pub fn run(dir: &Path, args: &[&str]) -> Output {
    run_cli(dir, args)
}

/// Raw invocation: no implicit `-p`, used for env/MIHRAY_PROJECT tests.
pub fn run_env(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(EXE);
    cmd.args(args).current_dir(dir);
    for (key, value) in envs {
        cmd.env(key, value);
    }
    cmd.output().expect("spawn mihray-cli")
}

/// Raw invocation with stdin, used for `--notes-file -`.
pub fn run_stdin(dir: &Path, args: &[&str], input: &str) -> Output {
    use std::io::Write;
    let mut child = Command::new(EXE)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn mihray-cli with stdin");
    child
        .stdin
        .as_mut()
        .expect("child stdin")
        .write_all(input.as_bytes())
        .expect("write stdin");
    child.wait_with_output().expect("wait for child")
}

pub fn stdout_text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Assert a successful run: exit 0, empty stderr, exactly one JSON object.
pub fn assert_ok(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "expected success, got {:?}; stderr={}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stderr.is_empty(),
        "success must not write stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = stdout_text(out);
    assert!(text.ends_with('\n'), "stdout must end with newline: {text:?}");
    let value: Value = serde_json::from_str(text.trim()).expect("stdout is one JSON object");
    assert!(value["ok"].as_bool().unwrap_or(false), "ok must be true: {value}");
    value
}

/// Assert a failure: given exit code, empty stdout, one JSON object on stderr.
pub fn assert_err(out: &Output, code: &str, exit: i32) -> Value {
    assert_eq!(
        out.status.code(),
        Some(exit),
        "unexpected exit code; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stdout.is_empty(),
        "errors must not write stdout: {:?}",
        stdout_text(out)
    );
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(text.ends_with('\n'), "stderr must end with newline: {text:?}");
    let value: Value = serde_json::from_str(text.trim()).expect("stderr is one JSON object");
    assert_eq!(value["ok"].as_bool(), Some(false));
    assert_eq!(value["error"]["code"].as_str(), Some(code));
    assert!(
        value["error"]["message"].as_str().is_some_and(|m| !m.is_empty()),
        "error message required: {value}"
    );
    assert!(
        value["error"]["details"].is_object(),
        "error details must be an object: {value}"
    );
    value
}

pub fn read_project(dir: &Path) -> Value {
    let text = std::fs::read_to_string(dir.join("project.json")).expect("read project.json");
    serde_json::from_str(&text).expect("project.json is valid JSON")
}

pub fn write_project(dir: &Path, value: &Value) {
    let text = serde_json::to_string_pretty(value).expect("serialize project");
    std::fs::write(dir.join("project.json"), text).expect("write project.json");
}

// ---------------------------------------------------------------------------
// v2 project constructors: version, channels[], patterns[], tracks[].clips[]
// ---------------------------------------------------------------------------

pub fn empty_project() -> Value {
    json!({
        "version": mihray::project::PROJECT_VERSION,
        "soundfont": mihray::project::DEFAULT_SOUNDFONT,
        "loop_playback": false,
        "bpm": 120.0,
        "key": "C",
        "channels": [],
        "patterns": [],
        "tracks": [],
    })
}

pub fn project_with(channels: Vec<Value>, patterns: Vec<Value>, tracks: Vec<Value>) -> Value {
    let mut project = empty_project();
    project["channels"] = json!(channels);
    project["patterns"] = json!(patterns);
    project["tracks"] = json!(tracks);
    project
}

pub fn raw_channel(id: u32, name: &str, midi_channel: u8) -> Value {
    json!({
        "id": id,
        "name": name,
        "midi_channel": midi_channel,
        "program": 0,
        "volume": 0.8,
        "pan": 0.0,
        "muted": false,
        "solo": false,
        "articulation": "sustain",
    })
}

pub fn raw_pattern(id: u32, name: &str, file: &str) -> Value {
    json!({ "id": id, "name": name, "file": file })
}

pub fn raw_clip(
    pattern: u32,
    start: f64,
    length: Option<f64>,
    offset: f64,
    muted: bool,
) -> Value {
    json!({
        "pattern": pattern,
        "start": start,
        "length": length,
        "offset": offset,
        "muted": muted,
    })
}

pub fn raw_track(id: u32, name: &str, linked_channel: Option<u32>, clips: Vec<Value>) -> Value {
    json!({
        "id": id,
        "name": name,
        "muted": false,
        "solo": false,
        "linked_channel": linked_channel,
        "clips": clips,
    })
}

pub fn midi_note(
    channel: u8,
    key: u8,
    velocity: u8,
    start: f64,
    length: f64,
) -> mihray::midi::MidiNote {
    mihray::midi::MidiNote {
        channel,
        key,
        velocity,
        start,
        length,
    }
}

pub fn write_midi(
    dir: &Path,
    file: &str,
    notes: &[mihray::midi::MidiNote],
    bpm: f64,
    ppq: u16,
) -> PathBuf {
    let path = dir.join(file);
    mihray::midi::write_notes(&path, notes, bpm, ppq).expect("write fixture midi");
    path
}

pub fn write_empty_midi(path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create midi parent");
    }
    mihray::midi::write_notes(path, &[], 120.0, 480).expect("write empty midi");
}

/// Build one note object for notes JSON.
pub fn note(channel: u8, key: u8, velocity: u8, start: f64, length: f64) -> Value {
    json!({
        "key": key,
        "velocity": velocity,
        "start": start,
        "length": length,
        "channel": channel,
    })
}

/// Build a note object that omits `channel` (requires `--channel`).
pub fn note_without_channel(key: u8, velocity: u8, start: f64, length: f64) -> Value {
    json!({
        "key": key,
        "velocity": velocity,
        "start": start,
        "length": length,
    })
}

pub fn notes_json(notes: &[Value]) -> String {
    serde_json::to_string(notes).expect("serialize notes JSON")
}

// ---------------------------------------------------------------------------
// CLI convenience helpers
// ---------------------------------------------------------------------------

pub fn add_channel(dir: &Path, args: &[&str]) -> Value {
    let mut full: Vec<&str> = vec!["channel", "add"];
    full.extend_from_slice(args);
    assert_ok(&run_cli(dir, &full))
}

pub fn add_pattern(dir: &Path, args: &[&str]) -> Value {
    let mut full: Vec<&str> = vec!["pattern", "add"];
    full.extend_from_slice(args);
    assert_ok(&run_cli(dir, &full))
}

pub fn add_lane(dir: &Path, args: &[&str]) -> Value {
    let mut full: Vec<&str> = vec!["track", "add"];
    full.extend_from_slice(args);
    assert_ok(&run_cli(dir, &full))
}

pub fn add_clip(dir: &Path, args: &[&str]) -> Value {
    let mut full: Vec<&str> = vec!["clip", "add"];
    full.extend_from_slice(args);
    assert_ok(&run_cli(dir, &full))
}

/// A one-channel/one-pattern/one-lane project whose pattern file holds two
/// channel-0 notes (ends at beat 1.5, i.e. 0.75 s at 120 BPM).
pub fn fixture_project(dir: &Path) -> Value {
    let notes = vec![
        midi_note(0, 60, 100, 0.0, 1.0),
        midi_note(0, 64, 90, 1.0, 0.5),
    ];
    write_midi(dir, "midi/a.mid", &notes, 120.0, 480);
    let project = project_with(
        vec![raw_channel(0, "Piano", 0)],
        vec![raw_pattern(0, "Verse", "midi/a.mid")],
        vec![raw_track(
            0,
            "Piano",
            Some(0),
            vec![raw_clip(0, 0.0, None, 0.0, false)],
        )],
    );
    write_project(dir, &project);
    project
}
