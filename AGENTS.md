# mihray — agent guide

mihray is a Rust/egui DAW with up to 16 tracks, General MIDI instruments played through FluidSynth, and a timeline made of scenes whose note data lives in per-scene `.mid` files. The project is a JSON file (`project.json`) that points at those MIDI files; `track`, `scene`, and mixer edits are project metadata, while musical notes live in the MIDI files. `mihray-cli` is the agent-facing, JSON-in/JSON-out interface: it edits `project.json` and `.mid` files directly, while the GUI watches both every 100 ms (`WATCH_INTERVAL` in `src/main.rs`), reloads them without an import step, shows external note edits in an open piano roll, and records each external note write as one in-app undo step. The GUI is the only thing that plays audio; the CLI never opens the audio device. The CLI can also render the project offline to WAV/MP3 (`export`).

## Files and layout

- `project.json` — project settings (`soundfont`, `loop_playback`) and a `tracks` array. Track fields: `name`, `program` (0-based GM program), `volume` (0.0–1.0), `muted`, `scenes`. Scene fields: `name`, `file` (path to a `.mid`), `start` (timeline position in seconds).
- `midi/*.mid` — the actual scene note data. `notes` in the CLI are expressed in **beats**, not seconds.
- `.mihray.lock` — zero-byte advisory lock file next to `project.json` (same directory). Created by the CLI/GUI and kept; do not treat it as project data.
- `src/main.rs` — GUI app, 100 ms watcher, project/MIDI reload, editor save-back.
- `src/editor.rs` — piano-roll editor and in-memory undo/redo history.
- `src/project.rs` — `project.json` load/save, path resolution, `.mihray.lock` locking.
- `src/midi.rs` — MIDI parse/write and beat conversion.
- `src/render.rs` — offline WAV/MP3 renderer (FluidSynth, no audio device).
- `src/bin/mihray-cli/` — CLI implementation (args, selectors, notes JSON, commands, errors).
- `target/debug/mihray`, `target/debug/mihray-cli` — built binaries.
- `tests/` — test suite; do not modify it for composition work.

Minimal `project.json` shape:

```json
{
  "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
  "loop_playback": false,
  "tracks": [
    {
      "name": "Piano",
      "program": 0,
      "volume": 0.8,
      "muted": false,
      "scenes": [
        {
          "name": "Verse",
          "file": "midi/track01_scene01.mid",
          "start": 0.0
        }
      ]
    }
  ]
}
```

Relative scene/soundfont paths resolve from the directory containing `project.json`; absolute paths are allowed. Missing `project.json` fields fall back to defaults (`soundfont` = `/usr/share/soundfonts/FluidR3_GM.sf2`, `loop_playback` = `false`, `tracks` = `[]`; a new track defaults to `program` 0, `volume` 0.8, `muted` false). The CLI enforces a maximum of 16 tracks on `track add`; track index 9 is the GM drum channel (GM channel 10), not an ordinary melodic channel. `program` values are 0-based in the CLI/JSON (the GUI displays them 1-based).

## Build and run

From the repository root:

```bash
cargo build --offline
cargo build --offline --bin mihray-cli

# GUI: first positional argument is the project path; defaults to ./project.json.
./target/debug/mihray /path/to/project.json

# CLI: global options come before or after the command.
./target/debug/mihray-cli --help
./target/debug/mihray-cli -p /path/to/project.json info
```

The GUI creates a default `project.json` at startup if the given path does not exist. The CLI does not run the GUI and does not play audio. Do not run the GUI in headless CI; use the CLI for all automated checks.

## CLI grammar

```text
mihray-cli [GLOBAL OPTIONS] <COMMAND> [OPTIONS]
```

Global options:

- `-p PATH`, `--project PATH`, `-p=PATH`, `--project=PATH` — project file, or a directory containing `project.json`. Default when absent: `$MIHRAY_PROJECT`, otherwise `./project.json`.
- `-h`, `--help` — print help and exit 0; wins over other errors.
- `-V`, `--version` — print `mihray-cli 0.1.0` and exit 0.
- `--` — stop option parsing; remaining tokens are positional.

Path resolution detail: a path that is an existing directory, or ends with `/`, gets `/project.json` appended. A non-existent path without a trailing slash is treated as the project **file** path. For a new demo directory, run `mkdir -p <dir>` first (as the examples below do).

Options are `--name value` or `--name=value`; values beginning with `-` are accepted as the next token (e.g. `--semitones -12`). Unknown options for the chosen command are `USAGE` errors. Commands are space-separated (`notes get`, `scene add`, `track set`, `project set`), not dotted.

## Command reference

| Command | Usage and flags | Defaults / behavior |
|---|---|---|
| `info` | `info` | Read-only, lock-free project summary. Missing project is success with `"exists": false`. |
| `schema` | `schema` | Machine-readable JSON description of notes, selectors, commands, exit codes, env. |
| `notes get` | `--track <SEL> --scene <SEL>` | Read-only, lock-free. Returns sorted notes in beats. Missing scene file is `NOT_FOUND`. |
| `notes set` | `--track <SEL> --scene <SEL> (--notes <JSON> \| --notes-file <PATH\|->) [--bpm F] [--ppq N]` | Replace all notes. Missing scene `.mid` is created with bpm 120 / ppq 480; existing tempo is preserved unless overridden. |
| `notes add` | same as `notes set` | Append notes, then sort by `(start, key, length)`. Missing scene file uses the same creation/default rules. |
| `notes transpose` | `--track <SEL> --scene <SEL> --semitones <I32>` | Shift all keys, clamp to 0..=127, and report `clamped` (number of clamped notes). Preserves bpm/ppq. |
| `notes clear` | `--track <SEL> --scene <SEL>` | Write an empty note list; preserves bpm/ppq. |
| `scene add` | `--track <SEL> [--name NAME] [--file PATH] [--start SECONDS]` | Append a scene. Default name: smallest unique `Scene N`. Default file: unique `midi/trackNN_sceneNN.mid` (with `_2`, `_3`, ... suffix on collision). `--start` default `0.0` seconds. Creates an empty MIDI if the file is missing; never overwrites existing content. |
| `scene set` | `--track <SEL> --scene <SEL> [--name NAME] [--file PATH] [--start SECONDS]` | Update metadata only; at least one flag. Does not create, move, or rewrite the `.mid`. Names must be unique within the track; files must not be referenced by another scene. |
| `track add` | `[--name NAME] [--program N] [--volume F] [--muted BOOL]` | Append a track. Defaults: smallest unique `Track N`, program 0, volume 0.8, muted false. Maximum 16 tracks. At index 9, program must be 0..=8. |
| `track set` | `--track <SEL> [--name NAME] [--program N] [--volume F] [--muted BOOL]` | Update at least one field. Track names are unique project-wide. Volume must be 0.0..=1.0. Program 0..=127, except index 9 uses 0..=8. |
| `project set` | `[--loop BOOL] [--soundfont PATH]` | Update at least one setting. `--loop` accepts `true/false/1/0/yes/no` (case-insensitive). `--soundfont` must be non-empty. Creates `project.json` if missing. |
| `export` | `--output <PATH> [--format wav\|mp3] [--start S] [--end S] [--sample-rate HZ]` | Render the whole timeline offline to WAV (native 16-bit stereo PCM) or MP3 (via ffmpeg). Defaults: start 0, end = timeline end, 44100 Hz, 2 s release tail. |

Command-specific details:

- `track add` and `project set` can bootstrap a missing `project.json` (`track add` creates it as part of saving). `notes *`, `scene add/set`, and `track set` require an existing project with the selected track; a missing track/scene is `NOT_FOUND`. `notes set/add` use the scene entry's `file` to locate the `.mid`, but will create that file if absent.
- `scene add --file PATH` creates an empty MIDI only when `PATH` does not already exist; an existing file is left untouched and is not overwritten. The CLI refuses a `file` already referenced by another scene (`CONFLICT`).
- `scene set --file PATH` only changes the project metadata; it does not create the new file or move the old one.
- Missing `--bpm`/`--ppq` on `notes set/add` preserves the scene file's existing tempo; a missing scene file starts at bpm 120 / ppq 480. `--bpm` must be finite and > 0; `--ppq` must be an integer in 1..=32767.
- `notes transpose` keeps note count and tempo; `clamped` counts notes whose shifted key fell outside 0..=127.
- `scene add --start` and `scene set --start` are in **seconds** on the timeline. `notes` are in **beats**.
- `info`'s `duration` is in seconds. A valid empty MIDI can report a tiny duration (~0.001 s) because of MIDI tick/end-event quantization.

## Audio export (WAV / MP3)

```bash
CLI=./target/debug/mihray-cli
$CLI -p /path/to/project export --output mix.wav
$CLI -p /path/to/project export --output mix.mp3
$CLI -p /path/to/project export --output part.wav --start 4 --end 12 --format wav
```

- **WAV** is rendered natively (16-bit stereo PCM, 44100 Hz by default) and needs no external tool.
- **MP3** renders a temporary WAV and converts it with the system `ffmpeg` (`libmp3lame`, `-q:a 2`). If `ffmpeg` is missing the command fails with a clear error; install ffmpeg or export WAV.
- The rendered length is `end - start + 2 s` (release tail). Default `end` is the timeline end; `--start` skips notes that begin before it. `loop_playback` is ignored: export is one pass.
- Programs, volumes, mutes and overlapping scenes are applied. Track index 9 is the GM drum channel.
- `--format` is inferred from the output extension (`.wav`/`.mp3`) when omitted; a conflicting explicit `--format` is `VALIDATION` (exit 4). A missing/other extension is replaced with the chosen format.
- Output paths are relative to the CLI's cwd. The CLI takes a consistent snapshot under `.mihray.lock`, then renders without opening an audio device, so it is safe while the GUI is open. Export does not modify `project.json` or the `.mid` files.
- Success output includes `output` (absolute), `format`, `start`, `end`, `duration`, `sample_rate`, `frames`, `bytes`.
- **GUI:** the SoundFont row has `Export:` path, a `WAV`/`MP3` selector and an `Export` button. Rendering runs on a background thread; the status shows `导出中…`, `已导出 <n>s` or the error. Relative paths resolve against the project directory.

## Selectors (`<SEL>`)

- Bare decimal string: 0-based index, e.g. `0`, `12`.
- `@name`: exact name, e.g. `@Drums`; use this for numeric names such as `@2`.
- Bare non-numeric string: exact name, e.g. `Piano`.
- Bare decimal always means index. If a track is named `"2"`, `--track 2` selects index 2 (or `NOT_FOUND` if there are fewer than 3 tracks); `--track @2` selects the name `"2"`.
- No match or index out of range: `NOT_FOUND` (exit 3), with details such as `available` or `name`.
- A name matching more than one item: `CONFLICT` (exit 6), with `details.matches` listing indices. Track names are unique project-wide and scene names are unique within a track when created through the CLI, but hand-edited JSON can create ambiguity.

## Notes JSON

`--notes` takes inline JSON; `--notes-file PATH` reads a file, and `--notes-file -` reads stdin. Exactly one of `--notes` or `--notes-file` is required for `notes set`/`notes add`.

Accepted containers:

```json
[
  {"key": 60, "velocity": 100, "start": 0, "length": 1.0}
]
```

or

```json
{"notes": [{"key": 60, "velocity": 100, "start": 0, "length": 1.0}]}
```

Fields:

- `key`: integer `0..=127`.
- `velocity`: integer `1..=127`.
- `start`: finite number `>= 0`, in beats from the scene start.
- `length`: finite number `> 0`, in beats.
- Unknown fields, a non-array `notes` member, a missing `notes` member, non-integer key/velocity, and trailing garbage are rejected with `VALIDATION` and `details.index`/`details.field`/`details.reason` where applicable.

Notes are sorted by `(start, key, length)` in files and CLI output. `notes set` replaces the whole list; `notes add` appends and re-sorts; `notes clear` writes an empty list.

## Output, exit codes, and errors

Success: one compact JSON object on stdout; exit 0. Mutation commands include `"changed": true|false` (true when the file/project content actually changed; `scene add` and `track add` are always true). `notes transpose` also includes `clamped`; `notes get` does not include `changed`.

Failure: stdout is empty; one compact JSON object on stderr:

```json
{"ok":false,"error":{"code":"NOT_FOUND","message":"...","details":{}}}
```

Exit codes:

| Exit | Error code | Meaning |
|---:|---|---|
| 0 | — | Success |
| 1 | `INTERNAL` | Internal/encoding/unexpected failure |
| 2 | `USAGE` | Bad command, missing/unknown option, missing required option, wrong option combination |
| 3 | `NOT_FOUND` | Missing project, missing scene file for `notes get`, unknown/out-of-range selector |
| 4 | `VALIDATION` | Bad value, invalid notes JSON, empty name/path, max tracks, drum-channel program out of range |
| 5 | `IO` | File read/write/parse failure, or a lock error other than busy |
| 5 | `LOCK_BUSY` | Could not acquire `.mihray.lock` within `MIHRAY_LOCK_TIMEOUT_MS` |
| 6 | `CONFLICT` | Duplicate track/scene name, ambiguous selector, or file already referenced |

Malformed MIDI is `IO`. Missing project materializes as `NOT_FOUND` for `notes *`, `scene add/set`, and `track set`; only `track add` and `project set` bootstrap a missing project. On `info`, per-scene MIDI problems are reported as `file_error` instead of failing the command. `LOCK_BUSY` messages may be localized; branch on `error.code`, not on the message text.

## Environment and locking

- `MIHRAY_PROJECT` — default project path when `-p/--project` is absent. Empty means `./project.json`. It is not used by the GUI (the GUI takes its path as its first argument).
- `MIHRAY_LOCK_TIMEOUT_MS` — lock wait for CLI mutations, in milliseconds. Default `5000`; unparsable values also fall back to `5000`. The CLI polls every 10 ms and returns `LOCK_BUSY` (exit 5) on timeout. `info` and `notes get` are lock-free.
- `MIHRAY_FONT` — GUI-only optional path to a `.ttf`/`.ttc` CJK font (the GUI otherwise tries Noto Sans CJK / WenQuanYi). Not used by the CLI.
- `.mihray.lock` lives next to `project.json` and is auto-created (zero bytes). Mutating CLI commands hold it for the whole read-modify-write; the GUI tries to acquire it with a 500 ms timeout while saving the project/editor. The lock prevents concurrent writers from tearing whole files and gives the GUI a consistent snapshot to merge from. The GUI three-way merges non-overlapping `project.json` edits (mixer/name/scene changes from both sides are kept); a true structural conflict keeps the external version and shows an error. Scene note writes are different: if the GUI has not yet observed a CLI write and you save, the external notes win and your in-app edit becomes an undo step (`Ctrl+Z` restores it). Writes to the same file still end last-writer-wins at the OS level. Do not delete or rename the lock file while a process is running.

## Worked example A — melody plus C–G–Am–F arpeggio (run-verified)

This creates `/tmp/mihray-arpeggio/project.json` and its `midi/` directory from scratch, writes a 4-note melody, then adds a 16-note eighth-note arpeggio. The melody and arpeggio overlap; the final expected `note_count` is **20** (4 + 16). Run from the repository root:

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-arpeggio
rm -rf "$DEMO"
mkdir -p "$DEMO"          # pre-create the directory; see path-resolution detail above

$CLI -p "$DEMO" track add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" scene add --track Piano --name Melody
$CLI -p "$DEMO" notes set --track Piano --scene Melody --notes '[{"key":60,"velocity":96,"start":0.0,"length":1.0},{"key":62,"velocity":96,"start":1.0,"length":0.5},{"key":64,"velocity":96,"start":1.5,"length":0.5},{"key":67,"velocity":96,"start":2.0,"length":1.0}]'

# C, G, Am, F — 2 beats per chord, four eighth-note arpeggio notes per chord.
python3 - <<'PY' > /tmp/mihray-arp.json
import json
chords = [[60,64,67,72],[59,62,67,71],[60,64,69,72],[60,65,69,72]]
notes = []
for b, chord in enumerate(chords):
    for i, key in enumerate(chord):
        notes.append({"key": key, "velocity": 80, "start": b*2 + i*0.5, "length": 0.5})
print(json.dumps({"notes": notes}))
PY

$CLI -p "$DEMO" notes add --track Piano --scene Melody --notes-file /tmp/mihray-arp.json
$CLI -p "$DEMO" info
```

Verbatim stdout and exit statuses from the verification run (each command exited 0):

```text
{"changed":true,"command":"track.add","ok":true,"track":{"index":0,"muted":false,"name":"Piano","program":0,"scene_count":0,"volume":0.8}}
EXIT=0
{"changed":true,"command":"scene.add","ok":true,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody","start":0.0},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"bpm":120.0,"changed":true,"command":"notes.set","note_count":4,"notes":[{"key":60,"length":1.0,"start":0.0,"velocity":96},{"key":62,"length":0.5,"start":1.0,"velocity":96},{"key":64,"length":0.5,"start":1.5,"velocity":96},{"key":67,"length":1.0,"start":2.0,"velocity":96}],"ok":true,"ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"bpm":120.0,"changed":true,"command":"notes.add","note_count":20,"notes":[{"key":60,"length":0.5,"start":0.0,"velocity":80},{"key":60,"length":1.0,"start":0.0,"velocity":96},{"key":64,"length":0.5,"start":0.5,"velocity":80},{"key":62,"length":0.5,"start":1.0,"velocity":96},{"key":67,"length":0.5,"start":1.0,"velocity":80},{"key":64,"length":0.5,"start":1.5,"velocity":96},{"key":72,"length":0.5,"start":1.5,"velocity":80},{"key":59,"length":0.5,"start":2.0,"velocity":80},{"key":67,"length":1.0,"start":2.0,"velocity":96},{"key":62,"length":0.5,"start":2.5,"velocity":80},{"key":67,"length":0.5,"start":3.0,"velocity":80},{"key":71,"length":0.5,"start":3.5,"velocity":80},{"key":60,"length":0.5,"start":4.0,"velocity":80},{"key":64,"length":0.5,"start":4.5,"velocity":80},{"key":69,"length":0.5,"start":5.0,"velocity":80},{"key":72,"length":0.5,"start":5.5,"velocity":80},{"key":60,"length":0.5,"start":6.0,"velocity":80},{"key":65,"length":0.5,"start":6.5,"velocity":80},{"key":69,"length":0.5,"start":7.0,"velocity":80},{"key":72,"length":0.5,"start":7.5,"velocity":80}],"ok":true,"ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"command":"info","exists":true,"loop":false,"ok":true,"path":"/tmp/mihray-arpeggio/project.json","soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"index":0,"muted":false,"name":"Piano","program":0,"scenes":[{"duration":4.001041666666667,"file":"midi/track01_scene01.mid","file_exists":true,"index":0,"name":"Melody","note_count":20,"start":0.0}],"volume":0.8}]}
EXIT=0
```

The arpeggio uses eighth notes (`length` 0.5 beat). For sixteenths, use eight notes per chord (repeat the four-note pattern twice) and set both the step and `length` to 0.25 (still 2 beats per chord); the arpeggio count doubles to 32 (36 notes total with the melody).

## Worked example B — three-track arrangement with loop (run-verified)

Piano (GM program 0), Finger Bass (program 33), and Strings 1 (program 48), one `Verse` scene each, then loop on. Piano has 12 notes (four triads), Bass 4 roots, Strings 3 sustained notes; the Strings note write uses `--notes-file -` (stdin).

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-arrangement
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" track add --name Piano --program 0
$CLI -p "$DEMO" track add --name Bass --program 33
$CLI -p "$DEMO" track add --name Strings --program 48

$CLI -p "$DEMO" scene add --track Piano --name Verse
$CLI -p "$DEMO" scene add --track Bass --name Verse
$CLI -p "$DEMO" scene add --track Strings --name Verse

$CLI -p "$DEMO" notes set --track Piano --scene Verse --notes '[{"key":60,"velocity":90,"start":0,"length":2},{"key":64,"velocity":90,"start":0,"length":2},{"key":67,"velocity":90,"start":0,"length":2},{"key":59,"velocity":90,"start":2,"length":2},{"key":62,"velocity":90,"start":2,"length":2},{"key":67,"velocity":90,"start":2,"length":2},{"key":60,"velocity":90,"start":4,"length":2},{"key":64,"velocity":90,"start":4,"length":2},{"key":69,"velocity":90,"start":4,"length":2},{"key":60,"velocity":90,"start":6,"length":2},{"key":65,"velocity":90,"start":6,"length":2},{"key":69,"velocity":90,"start":6,"length":2}]'

$CLI -p "$DEMO" notes set --track Bass --scene Verse --notes '[{"key":36,"velocity":100,"start":0,"length":2},{"key":31,"velocity":100,"start":2,"length":2},{"key":33,"velocity":100,"start":4,"length":2},{"key":29,"velocity":100,"start":6,"length":2}]'

printf '%s\n' '[{"key":48,"velocity":70,"start":0,"length":8},{"key":55,"velocity":70,"start":0,"length":8},{"key":60,"velocity":70,"start":0,"length":8}]' \
  | $CLI -p "$DEMO" notes set --track Strings --scene Verse --notes-file -

$CLI -p "$DEMO" project set --loop true
$CLI -p "$DEMO" info
```

All 11 commands exited 0. The three note writes returned `note_count` 12, 4, and 3; `project set` returned `{"changed":true,"command":"project.set","loop":true,...}`. Final `info` (verbatim):

```text
{"command":"info","exists":true,"loop":true,"ok":true,"path":"/tmp/mihray-arrangement/project.json","soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"index":0,"muted":false,"name":"Piano","program":0,"scenes":[{"duration":4.001041666666667,"file":"midi/track01_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":12,"start":0.0}],"volume":0.8},{"index":1,"muted":false,"name":"Bass","program":33,"scenes":[{"duration":4.001041666666667,"file":"midi/track02_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":4,"start":0.0}],"volume":0.8},{"index":2,"muted":false,"name":"Strings","program":48,"scenes":[{"duration":4.001041666666667,"file":"midi/track03_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":3,"start":0.0}],"volume":0.8}]}
EXIT=0
```

Summary of that `info`: `loop: true`; track 0 `Piano` program 0, scene `Verse` (`midi/track01_scene01.mid`), 12 notes; track 1 `Bass` program 33, scene `Verse` (`midi/track02_scene01.mid`), 4 notes; track 2 `Strings` program 48, scene `Verse` (`midi/track03_scene01.mid`), 3 notes; every scene starts at 0.0 s and has duration ~4.001 s.

## Human + agent live workflow

1. The human starts the GUI and opens the piano roll on the exact track/scene the agent will edit: `./target/debug/mihray /tmp/mihray-arpeggio/project.json`, then opens `Piano / Melody`.
2. The agent runs **one CLI step at a time** against the same project:
   ```bash
   ./target/debug/mihray-cli -p /tmp/mihray-arpeggio notes add --track Piano --scene Melody --notes '[{"key":72,"velocity":80,"start":0,"length":0.5}]'
   ```
3. The watcher notices the new `.mid` within ~100 ms; the piano roll updates in place with the external notes. No restart, re-import, or file-open step is needed. `info`/`notes get` can be used between steps to check state.
4. Each detected external note change becomes one in-app undo snapshot; with one CLI call per step, each call is one undo step. If a step is wrong, `Ctrl+Z` in the piano roll restores the previous notes **and the scene's bpm/ppq**, and immediately writes them back to the `.mid`; `Ctrl+Y` (or `Ctrl+Shift+Z`) redoes. `Ctrl+Z`/`Ctrl+Y` are ignored while a text field has focus.
5. Split edits into more calls if the human needs finer visibility/undo granularity (e.g. add the melody first, then one call per chord). A single call with many notes appears atomically. Multiple writes that land inside the same 100 ms poll coalesce into one observed change/undo step.

The project.json watcher also reloads track/scene/mixer changes while the editor is open; if the edited scene still exists, the editor is retargeted by track/scene index. Deleting the scene, or changing that scene's `file`, closes the editor (undo history is tied to the source `.mid`).

## Agent-closed (batch) workflow

1. Build the whole arrangement with the CLI while the GUI is closed (the examples above are exactly this).
2. Verify with `info` and `notes get`; check `"ok": true` and expected `note_count`.
3. Open the GUI on the finished project. It loads the project and all referenced `.mid` files at startup. There is no import step.
4. Export a deliverable with the CLI `export --output mix.wav|mix.mp3` (or the GUI Export button); this is an offline render and needs no audio device.
5. App-closed CLI edits have **no app-side undo history**. Before destructive calls (`notes set`, `notes clear`, `notes transpose`, or a project overwrite), save a copy of the `.mid` or capture `notes get` JSON first. After the GUI opens, only edits made while the editor is open enter the in-memory undo stack.

## Limitations and pitfalls

- **Beats vs seconds:** all note `start`/`length` values are beats. `scene start` and `info duration` are seconds. Do not write seconds into notes.
- **Undo needs the piano roll open:** undo/redo history is in memory inside the editor (`HISTORY_LIMIT` 100) and snapshots notes plus bpm/ppq. Closing the editor/app discards it. CLI edits made while the app is closed cannot be undone with `Ctrl+Z`. Changing the open scene's `file` closes the editor rather than carrying history to a different file.
- **Concurrent edits:** the GUI three-way merges non-overlapping `project.json` changes (for example: the agent adds a scene while the human tweaks a volume). A true structural conflict keeps the external version and displays an error. A track removal concurrent with any external `project.json` edit is deliberately treated as a conflict (external version kept, error shown) because index-based merging cannot safely reconcile shifted tracks. For scene notes, an unobserved external write wins over a human save and the human's edit is pushed onto the undo stack, so `Ctrl+Z` restores it. Two writes to the exact same file still resolve last-writer-wins at the file level.
- **Numerical names need `@`:** `--track 2` is index 2; `--track @2` is the name `"2"`. The same rule applies to scenes.
- **Drum channel:** track index 9 is GM channel 10 (drums). `--program` there must be 0..=8; values 9..=127 are rejected with `VALIDATION`. There are at most 16 tracks.
- **Tempo preservation has MIDI rounding:** `notes set/add` preserves existing bpm/ppq unless `--bpm`/`--ppq` is given, but MIDI tempo is stored in microseconds. For example, writing `--bpm 90` returns `bpm: 90.0` from that call, while a later `notes get` reports `bpm: 89.999955...` from the file. Treat the read-back value as authoritative and avoid rewriting tempo unless intended.
- **Missing scene file:** `notes set/add` creates it at bpm 120/ppq 480; `notes get` on a missing file returns `NOT_FOUND`. `info` reports `file_exists: false` instead of failing.
- **Project path ambiguity:** a non-existent `-p` path without a trailing slash is a project file, not a directory. Pre-create directories (`mkdir -p`) or use a trailing slash.
- **Do not hand-edit `.mid` files while the app is running:** use the CLI so each change is a clean external step and the undo history stays coherent. Hand edits still hot-reload, but are outside the agent's step-by-step control.
- **Hot reload is ~100 ms:** the GUI watches on a 100 ms interval and also uses that interval for idle repaints. A CLI command returning success means the files are written, not that the GUI has already repainted; wait one or two frames before asserting a visual change.
- **`info` is lock-free:** it can observe a project/scene while another process is saving. For a consistent read under concurrent writes, retry after the writer finishes.
- The CLI never plays audio; realtime playback and instrument loading are GUI/FluidSynth concerns. `export` does load the SoundFont offline to render WAV/MP3, but never opens an audio device.
- **Export encodes into a fixed format:** WAV is 16-bit stereo PCM at the chosen sample rate; MP3 requires `ffmpeg` with `libmp3lame`. A `loop_playback` project exports one pass, not an infinite loop. The 2 s release tail is included in `duration` and `frames`.
