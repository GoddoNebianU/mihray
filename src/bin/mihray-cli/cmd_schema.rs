use serde_json::{json, Value};

use crate::args::VERSION_LINE;
use crate::error::CliError;

pub fn run() -> Result<Value, CliError> {
    Ok(json!({
        "ok": true,
        "command": "schema",
        "version": VERSION_LINE,
        "notes": {
            "units": "beats (quarter notes)",
            "item": {
                "key": "integer 0..=127",
                "velocity": "integer 1..=127",
                "start": "finite number >= 0",
                "length": "finite number > 0"
            },
            "container": [
                "JSON array of note items",
                { "notes": ["JSON array of note items"] }
            ],
            "unknown_fields": "rejected",
            "trailing_garbage": "rejected"
        },
        "selectors": {
            "index": "bare decimal, 0-based",
            "name": "@name or bare non-numeric exact name",
            "numeric_names": "must be prefixed with @",
            "ambiguity": "CONFLICT when a name matches more than one item"
        },
        "commands": {
            "info": "project summary; read-only, no lock",
            "schema": "this document",
            "notes get": "--track <SEL> --scene <SEL>",
            "notes set": "--track <SEL> --scene <SEL> (--notes <JSON>|--notes-file <PATH|->) [--ppq N]",
            "notes add": "--track <SEL> --scene <SEL> (--notes <JSON>|--notes-file <PATH|->) [--ppq N]",
            "notes transpose": "--track <SEL> --scene <SEL> --semitones <I32>",
            "notes clear": "--track <SEL> --scene <SEL>",
            "scene add": "--track <SEL> [--name NAME] [--file PATH] [--start SECONDS]",
            "scene set": "--track <SEL> --scene <SEL> [--name NAME] [--file PATH] [--start SECONDS]",
            "scene delete": "--track <SEL> --scene <SEL>",
            "track add": "[--name NAME] [--program N] [--volume F] [--muted BOOL] [--solo BOOL]",
            "track set": "--track <SEL> [--name NAME] [--program N] [--volume F] [--muted BOOL] [--solo BOOL]",
            "track delete": "--track <SEL>",
            "project set": "[--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]",
            "export": "--output <PATH> [--format wav|mp3] [--start S] [--end S] [--sample-rate HZ]",
            "score check": "--input <PATH> [--lenient]",
            "score apply": "--input <PATH> --track <SEL> --scene <SEL> [--part NAME] [--lenient]",
            "score render": "--input <PATH> --output <PATH> [--lenient] [--velocity N]"
        },
        "score": {
            "input": "ScoreScript v2 text file",
            "lenient": "bare flag that suppresses overlap errors",
            "check": "parse and report bpm/key/ppq/time_signature/bars/parts/warnings",
            "apply": "replace a scene's notes with one part; ignores %tempo/%cc/%pitchbend/mix",
            "render": "write one type-1 MIDI file; --velocity integer 0..=127 (default 96)",
            "errors": "parse failures are VALIDATION with details.errors"
        },
        "export": {
            "output": "required path; extension inferred or rewritten to the format",
            "format": "wav or mp3; defaults to the output extension, otherwise wav",
            "start": "timeline start in seconds (default 0)",
            "end": "timeline end in seconds (default: timeline end)",
            "sample_rate": "integer 8000..=192000 (default 44100)",
            "tail_seconds": "release tail rendered after the musical part (default 2.0)",
            "formats": {
                "wav": "native 16-bit PCM stereo, no external tools",
                "mp3": "requires ffmpeg with libmp3lame"
            }
        },
        "exit_codes": {
            "USAGE": 2,
            "NOT_FOUND": 3,
            "VALIDATION": 4,
            "IO": 5,
            "CONFLICT": 6,
            "LOCK_BUSY": 5,
            "INTERNAL": 1
        },
        "env": {
            "MIHRAY_PROJECT": "default project path when -p/--project is absent (default ./project.json)",
            "MIHRAY_LOCK_TIMEOUT_MS": "lock wait in milliseconds (default 5000)"
        }
    }))
}
