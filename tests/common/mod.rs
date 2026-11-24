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

pub fn run(dir: &Path, args: &[&str]) -> Output {
    run_env(dir, args, &[])
}

pub fn run_env(dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(EXE);
    cmd.args(args).current_dir(dir);
    for (key, value) in envs {
        cmd.env(key, value);
    }
    cmd.output().expect("spawn mihray-cli")
}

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

/// A single-track project whose scene file contains two notes.
pub fn fixture_project(dir: &Path) -> Value {
    let notes = vec![
        mihray::midi::MidiNote {
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 1.0,
        },
        mihray::midi::MidiNote {
            key: 64,
            velocity: 90,
            start: 1.0,
            length: 0.5,
        },
    ];
    let midi_path = dir.join("midi/a.mid");
    mihray::midi::write_notes(&midi_path, &notes, 120.0, 480).expect("write fixture midi");
    let project = json!({
        "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
        "loop_playback": false,
        "tracks": [{
            "name": "Piano",
            "program": 0,
            "volume": 0.8,
            "muted": false,
            "scenes": [{
                "name": "Verse",
                "file": "midi/a.mid",
                "start": 0.0
            }]
        }]
    });
    write_project(dir, &project);
    project
}

pub fn track(name: &str, scene_name: &str, file: &str) -> Value {
    json!({
        "name": name,
        "program": 0,
        "volume": 0.8,
        "muted": false,
        "scenes": [{
            "name": scene_name,
            "file": file,
            "start": 0.0
        }]
    })
}

pub fn project_with(tracks: Vec<Value>) -> Value {
    json!({
        "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
        "loop_playback": false,
        "tracks": tracks
    })
}

pub fn write_empty_midi(path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create midi parent");
    }
    mihray::midi::write_notes(path, &[], 120.0, 480).expect("write empty midi");
}
