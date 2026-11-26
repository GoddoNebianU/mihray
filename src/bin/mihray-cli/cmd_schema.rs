use mihray::project::{Articulation, MAX_CHANNELS};
use serde_json::{json, Value};

use crate::args::VERSION_LINE;
use crate::error::CliError;

pub fn run() -> Result<Value, CliError> {
    let articulations: Vec<&str> = Articulation::ALL.iter().map(|a| a.label()).collect();
    Ok(json!({
        "ok": true,
        "command": "schema",
        "version": VERSION_LINE,
        "model": {
            "channels": "independent instruments; one MIDI channel each (0..=15, unique)",
            "patterns": "named MIDI files; multiple clips may share a pattern",
            "tracks": "timeline lanes holding clips; optional linked_channel",
            "clips": "a pattern placed on a lane; start/length/offset are beats",
            "notes": "notes belong to patterns and carry a MIDI channel"
        },
        "notes": {
            "units": "beats (quarter notes)",
            "item": {
                "key": "integer 0..=127",
                "velocity": "integer 1..=127",
                "start": "finite number >= 0",
                "length": "finite number > 0",
                "channel": "optional integer 0..=15; defaults to --channel when given"
            },
            "container": [
                "JSON array of note items",
                { "notes": ["JSON array of note items"] }
            ],
            "unknown_fields": "rejected",
            "trailing_garbage": "rejected",
            "channel_scoping": "with --channel, notes set/add/transpose/clear and get operate on that channel only; without it, notes set/add require an explicit channel on every note"
        },
        "selectors": {
            "index": "bare decimal, 0-based",
            "name": "@name or bare non-numeric exact name",
            "numeric_names": "must be prefixed with @",
            "clip": "clip selection is an index within its track only",
            "ambiguity": "CONFLICT when a name matches more than one item",
            "missing": "NOT_FOUND with details.available"
        },
        "articulation": {
            "values": articulations,
            "case_insensitive": true
        },
        "channels": {
            "max": MAX_CHANNELS,
            "midi_channel": "unique integer 0..=15; defaults to the smallest free slot",
            "program": "0..=127, or 0..=8 when midi_channel is 9 (GM drums)",
            "volume": "0..=1",
            "pan": "-1..=1"
        },
        "commands": {
            "info": "read-only, lock-free project summary",
            "schema": "this document",
            "channel add": "[--name NAME] [--midi-channel N] [--program N] [--volume F] [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]",
            "channel set": "--channel <SEL> [--name NAME] [--midi-channel N] [--program N] [--volume F] [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]",
            "channel delete": "--channel <SEL>",
            "pattern add": "[--name NAME] [--file PATH]",
            "pattern set": "--pattern <SEL> [--name NAME] [--file PATH]",
            "pattern delete": "--pattern <SEL>",
            "track add": "[--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>]",
            "track set": "--track <SEL> [--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>|none]",
            "track delete": "--track <SEL>",
            "clip add": "--track <SEL> --pattern <SEL> [--start BEATS] [--length BEATS|auto] [--offset BEATS] [--muted BOOL]",
            "clip set": "--track <SEL> --clip <INDEX> [--pattern <SEL>] [--start BEATS] [--length BEATS|auto] [--offset BEATS] [--muted BOOL]",
            "clip delete": "--track <SEL> --clip <INDEX>",
            "notes get": "--pattern <SEL> [--channel <SEL>]",
            "notes set": "--pattern <SEL> [--channel <SEL>] (--notes <JSON>|--notes-file <PATH|->) [--ppq N]",
            "notes add": "--pattern <SEL> [--channel <SEL>] (--notes <JSON>|--notes-file <PATH|->) [--ppq N]",
            "notes transpose": "--pattern <SEL> [--channel <SEL>] --semitones <I32>",
            "notes clear": "--pattern <SEL> [--channel <SEL>]",
            "project set": "[--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]",
            "export": "--output <PATH> [--format wav|mp3] [--start S] [--end S] [--sample-rate HZ]",
            "score check": "--input <PATH> [--lenient]",
            "score apply": "--pattern <SEL> --channel <SEL> --input <PATH> [--part NAME] [--lenient]",
            "score render": "--input <PATH> --output <PATH> [--lenient] [--velocity N]"
        },
        "score": {
            "input": "ScoreScript v2 text file",
            "lenient": "bare flag that suppresses overlap errors",
            "check": "parse and report bpm/key/ppq/time_signature/bars/parts/warnings",
            "apply": "replace one channel's notes in a pattern with one part; ignores %tempo/%cc/%pitchbend/mix",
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
