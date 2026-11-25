# mihray - agent guide

mihray is a Rust/egui DAW with up to 16 tracks, General MIDI instruments played through FluidSynth, and a timeline made of scenes whose note data lives in per-scene `.mid` files. The project is a JSON file (`project.json`) that points at those MIDI files; `track`, `scene`, mixer, transport, and key edits are project metadata, while musical notes live in the MIDI files. `mihray-cli` is the agent-facing, JSON-in/JSON-out interface: it edits `project.json` and `.mid` files directly, while the GUI watches both every 100 ms (`WATCH_INTERVAL` in `src/main.rs`), reloads them without an import step, shows external note edits in an open piano roll, and records each external note write as one in-app undo step. The GUI is the only thing that plays audio; the CLI never opens the audio device. The CLI can also render the project offline to WAV/MP3 (`export`) and parse/apply/render ScoreScript v2 scores (`score check/apply/render`).

`Project.bpm` is the single transport authority. Playback, offline render, the piano roll, timeline scene width, ghost notes, and `info` duration all schedule a beat at `scene.start + beat * 60 / project.bpm`. The tempo stored inside a scene `.mid` is metadata only; it is never used for scheduling. Note writes stamp the project BPM into the file. `Project.key` is project metadata and an exact ScoreScript key-signature whitelist entry; it is never used to transpose notes.

## Files and layout

- `project.json` - project settings (`soundfont`, `loop_playback`, `bpm`, `key`) and a `tracks` array. Track fields: `name`, `program` (0-based GM program), `volume` (0.0-1.0), `muted`, `solo`, `channel` (optional stable MIDI channel 0..=15), `scenes`. Scene fields: `name`, `file` (path to a `.mid`), `start` (timeline position in seconds).
- `midi/*.mid` - the actual scene note data. `notes` in the CLI are expressed in **beats**, not seconds. The file tempo is metadata; project BPM drives playback.
- `.mihray.lock` - zero-byte advisory lock file next to `project.json` (same directory). Created by the CLI/GUI and kept; do not treat it as project data.
- `src/main.rs` - GUI app, 100 ms watcher, project/MIDI reload, transport, timeline thumbnails, editor save-back, preview forwarding.
- `src/editor.rs` - piano-roll editor, in-memory undo/redo history, ruler seek, horizontal scrollbar, note previews, right-click delete.
- `src/timeline.rs` - pure geometry helpers for timeline rows, scene blocks, thumbnails, and shared gutter/lane alignment.
- `src/project.rs` - `project.json` load/save, path resolution, `.mihray.lock` locking, BPM/key/channel normalization, audibility.
- `src/midi.rs` - MIDI parse/write, beat conversion, project-BPM event scheduling.
- `src/engine.rs` - FluidSynth engine, schedule building, solo/mute, preview dispatch through the audio callback.
- `src/render.rs` - offline WAV/MP3 renderer (FluidSynth, no audio device).
- `src/score/` - Rust ScoreScript v2 port: `fraction.rs`, `model.rs`, `pitch.rs`, `instruments.rs`, `parser/`, `compiler.rs`, `apply.rs`.
- `src/bin/mihray-cli/` - CLI implementation (args, selectors, notes JSON, commands, errors).
- `scripts/qa/` - private KWin/XWayland GUI QA harness and scenarios (`smoke`, `features`, `editor-smoke`, `editor-tools`, `layout-guards`, `agent-*`, `export`).
- `tests/fixtures/score/golden/*.json` - golden ScoreScript parity fixtures (`score` plus `resolvedNotes`), generated without humanize.
- `target/debug/mihray`, `target/debug/mihray-cli` - built binaries.
- `tests/` - test suite; do not modify it for composition work.

Minimal `project.json` shape:

```json
{
  "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
  "loop_playback": false,
  "bpm": 120.0,
  "key": "C",
  "tracks": [
    {
      "name": "Piano",
      "program": 0,
      "volume": 0.8,
      "muted": false,
      "solo": false,
      "channel": 0,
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

Relative scene/soundfont paths resolve from the directory containing `project.json`; absolute paths are allowed. Missing `project.json` fields fall back to defaults (`soundfont` = `/usr/share/soundfonts/FluidR3_GM.sf2`, `loop_playback` = `false`, `bpm` = `120.0`, `key` = `"C"`, `tracks` = `[]`; a new track defaults to `program` 0, `volume` 0.8, `muted` false, `solo` false). Missing `channel` values are normalized on load to a stable 0..=15 channel: the track index is preferred (clamped to 15), otherwise the smallest free channel, and explicit channels are preserved. This keeps channels stable across deletion; a legacy project's track index 9 keeps channel 9. Drum status is decided by the **effective MIDI channel 9** (GM channel 10), not by track index. The CLI enforces a maximum of 16 tracks on `track add`, which assigns the smallest unused channel. `program` values are 0-based in the CLI/JSON (the GUI displays them 1-based). A track is audible when `!muted && (!any_solo || solo)`.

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

- `-p PATH`, `--project PATH`, `-p=PATH`, `--project=PATH` - project file, or a directory containing `project.json`. Default when absent: `$MIHRAY_PROJECT`, otherwise `./project.json`.
- `-h`, `--help` - print help and exit 0; wins over other errors.
- `-V`, `--version` - print `mihray-cli 0.1.0` and exit 0.
- `--` - stop option parsing; remaining tokens are positional.

Path resolution detail: a path that is an existing directory, or ends with `/`, gets `/project.json` appended. A non-existent path without a trailing slash is treated as the project **file** path. For a new demo directory, run `mkdir -p <dir>` first (as the examples below do).

Options are `--name value` or `--name=value`; values beginning with `-` are accepted as the next token (e.g. `--semitones -12`). Unknown options for the chosen command are `USAGE` errors. Commands are space-separated (`notes get`, `scene add`, `track set`, `project set`, `score apply`), not dotted. `--lenient` is a bare flag.

## Command reference

| Command | Usage and flags | Defaults / behavior |
|---|---|---|
| `info` | `info` | Read-only, lock-free project summary. Reports project `bpm`, `key`, and per-track `solo`, `channel`. Missing project is success with `"exists": false`. |
| `schema` | `schema` | Machine-readable JSON description of notes, selectors, commands, exit codes, env. |
| `notes get` | `--track <SEL> --scene <SEL>` | Read-only, lock-free. Returns sorted notes in beats, with `bpm` = project BPM, `file_bpm` = the file's own tempo, and `ppq` = the file's PPQ. Missing scene file is `NOT_FOUND`. |
| `notes set` | `--track <SEL> --scene <SEL> (--notes <JSON> \| --notes-file <PATH\|->) [--ppq N]` | Replace all notes. Writes the project BPM. Missing scene `.mid` is created with the project BPM and ppq 480; existing PPQ is preserved unless `--ppq` is given. `--bpm` is not accepted (`USAGE`). |
| `notes add` | same as `notes set` | Append notes, then sort by `(start, key, length)`. Same BPM/PPQ rules. |
| `notes transpose` | `--track <SEL> --scene <SEL> --semitones <I32>` | Shift all keys, clamp to 0..=127, and report `clamped` (number of clamped notes). Preserves PPQ and writes the project BPM. |
| `notes clear` | `--track <SEL> --scene <SEL>` | Write an empty note list; preserves PPQ and writes the project BPM. |
| `scene add` | `--track <SEL> [--name NAME] [--file PATH] [--start SECONDS]` | Append a scene. Default name: smallest unique `Scene N`. Default file: unique `midi/trackNN_sceneNN.mid` (with `_2`, `_3`, ... suffix on collision). `--start` default `0.0` seconds. Creates an empty MIDI (bpm 120 metadata, ppq 480) if the file is missing; never overwrites existing content. |
| `scene set` | `--track <SEL> --scene <SEL> [--name NAME] [--file PATH] [--start SECONDS]` | Update metadata only; at least one flag. Does not create, move, or rewrite the `.mid`. Names must be unique within the track; files must not be referenced by another scene. |
| `scene delete` | `--track <SEL> --scene <SEL>` | Remove scene metadata only; the `.mid` file stays on disk. |
| `track add` | `[--name NAME] [--program N] [--volume F] [--muted BOOL] [--solo BOOL]` | Append a track. Defaults: smallest unique `Track N`, program 0, volume 0.8, muted false, solo false. Assigns the smallest unused MIDI channel (0..=15). Maximum 16 tracks. If the assigned channel is 9, program must be 0..=8. |
| `track set` | `--track <SEL> [--name NAME] [--program N] [--volume F] [--muted BOOL] [--solo BOOL]` | Update at least one field. Track names are unique project-wide. Volume must be 0.0..=1.0. Program 0..=127, except a track whose effective channel is 9 uses 0..=8. |
| `track delete` | `--track <SEL>` | Remove track metadata only; its `.mid` files stay on disk. Remaining tracks keep their stable channels. |
| `project set` | `[--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]` | Update at least one setting. `--loop` accepts `true/false/1/0/yes/no` (case-insensitive). `--soundfont` must be non-empty. `--bpm` must be finite in 20..=400. `--key` must be an exact whitelist entry (see below). Creates `project.json` if missing. |
| `export` | `--output <PATH> [--format wav\|mp3] [--start S] [--end S] [--sample-rate HZ]` | Render the whole timeline offline to WAV (native 16-bit stereo PCM) or MP3 (via ffmpeg). Defaults: start 0, end = timeline end, 44100 Hz, 2 s release tail; format comes from the output extension, otherwise WAV. Uses project BPM. |
| `score check` | `--input <PATH> [--lenient]` | Parse a ScoreScript v2 file and report `bpm`, `key`, `ppq`, `time_signature`, `bars`, `total_ticks`, `parts`, `note_count`, and `warnings`. Parse errors are `VALIDATION` with `details.errors`; read errors are `IO`. `--lenient` suppresses overlap errors. |
| `score apply` | `--input <PATH> --track <SEL> --scene <SEL> [--part NAME] [--lenient]` | Replace one scene's notes with one ScoreScript part's tie-merged, gate-applied sounding spans (beats), at the project BPM and ppq 480. A single-part score is used automatically; a multi-part score without `--part` is `VALIDATION` listing the parts; an unknown `--part` is `NOT_FOUND`. Ignores `%tempo`, `%cc`, `%pitchbend`, and part mix; never humanizes. |
| `score render` | `--input <PATH> --output <PATH> [--lenient] [--velocity N]` | Write a type-1 MIDI file from the score. `--velocity` is 0..=127 (default 96). Parse errors are `VALIDATION`; write errors are `IO`. |

Command-specific details:

- `track add` and `project set` can bootstrap a missing `project.json` (`track add` creates it as part of saving). `notes *`, `scene add/set/delete`, `track set/delete`, and `score apply` require an existing project with the selected track; a missing track/scene is `NOT_FOUND`. `notes set/add` use the scene entry's `file` to locate the `.mid`, but will create that file if absent.
- `scene add --file PATH` creates an empty MIDI only when `PATH` does not already exist; an existing file is left untouched and is not overwritten. The CLI refuses a `file` already referenced by another scene (`CONFLICT`).
- `scene set --file PATH` only changes the project metadata; it does not create the new file or move the old one.
- `scene delete` and `track delete` are metadata-only: they never unlink `.mid` files. Delete the files manually if that is intended.
- `notes set/add` write the project BPM into the scene file when they change content; tempo changes come from `project set --bpm`, never from `notes --bpm` (which is `USAGE`). Existing PPQ is preserved unless `--ppq` is given; a missing scene file starts at ppq 480. `--ppq` must be an integer in 1..=32767.
- `notes transpose` keeps note count and PPQ; `clamped` counts notes whose shifted key fell outside 0..=127.
- `scene add --start` and `scene set --start` are in **seconds** on the timeline. `notes` are in **beats**.
- `project set --key` accepts exactly: `Cb`, `Gb`, `Db`, `Ab`, `Eb`, `Bb`, `F`, `C`, `G`, `D`, `A`, `E`, `B`, `F#`, `C#`, `Abm`, `Ebm`, `Bbm`, `Fm`, `Cm`, `Gm`, `Dm`, `Am`, `Em`, `Bm`, `F#m`, `C#m`, `G#m`, `D#m`, `A#m`. Key is metadata; notes are never transposed.
- `info`'s `duration` is `duration_beats * 60 / project.bpm`; a missing or empty scene reports `0.0`. A missing file reports `file_exists: false` instead of failing.

## ScoreScript integration

The ScoreScript v2 implementation is a Rust port under `src/score/`. There is no Python runtime dependency.

- `src/score/parser/` produces a frozen `Score`; `src/score/compiler.rs` emits MIDI; `src/score/apply.rs` resolves one part into piano-roll notes; `fraction.rs` is exact rational time; `pitch.rs` and `instruments.rs` hold pitch, GM, drum, and key tables.
- Golden parity fixtures live in `tests/fixtures/score/golden/*.json` and compare `score` plus `resolvedNotes` against the Python reference. Error fixtures live in `tests/fixtures/score/errors/`.
- Humanize uses an in-tree deterministic SplitMix64 PRNG rather than Python's `random.Random`. Timing, gate, velocity precedence, and overlap repair match, but humanized MIDI bytes for the same seed differ from Python. Humanize is never applied by `score apply`.
- `score check` validates and summarizes; `score render` writes a type-1 MIDI file (conductor track plus one track per part); `score apply` replaces one scene's notes with exactly one part.
- `score apply` uses the project BPM (not the score's `%score bpm` or `%tempo` map) and writes ppq 480. It ignores `%tempo`, `%cc`, `%pitchbend`, and part mix (volume/pan/reverb). It applies articulation gates and tie merging, and reports `bpm`, `ppq`, `part`, `note_count`, and `changed`.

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
- Scheduling uses project BPM. Programs, volumes, mutes, solo, and overlapping scenes are applied. Audibility is `!muted && (!any_solo || solo)`. A track whose effective channel is 9 uses the GM drum kit.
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

Success: one compact JSON object on stdout; exit 0. Mutation commands include `"changed": true|false` (true when the file/project content actually changed; `scene add`, `scene delete`, `track add`, and `track delete` are always true). `notes transpose` also includes `clamped`; `notes get` does not include `changed`. `notes get/set/add/transpose/clear` include `bpm` (project), `file_bpm` (file), and `ppq`. `info` includes project `bpm`, `key`, and per-track `solo`, `channel`.

Failure: stdout is empty; one compact JSON object on stderr:

```json
{"ok":false,"error":{"code":"NOT_FOUND","message":"...","details":{}}}
```

Exit codes:

| Exit | Error code | Meaning |
|---:|---|---|
| 0 | - | Success |
| 1 | `INTERNAL` | Internal/encoding/unexpected failure |
| 2 | `USAGE` | Bad command, missing/unknown option, missing required option, wrong option combination (including `notes --bpm`) |
| 3 | `NOT_FOUND` | Missing project, missing scene file for `notes get`, unknown/out-of-range selector, unknown score part |
| 4 | `VALIDATION` | Bad value, invalid notes JSON, invalid ScoreScript, ambiguous score part, empty name/path, max tracks, drum-channel program out of range, bad `--bpm`/`--key` |
| 5 | `IO` | File read/write/parse failure, MIDI parse/write failure, score read/write failure, or a lock error other than busy |
| 5 | `LOCK_BUSY` | Could not acquire `.mihray.lock` within `MIHRAY_LOCK_TIMEOUT_MS` |
| 6 | `CONFLICT` | Duplicate track/scene name, ambiguous selector, or file already referenced |

Malformed MIDI is `IO`. Missing project materializes as `NOT_FOUND` for `notes *`, `scene add/set/delete`, `track set/delete`, and `score apply`; only `track add` and `project set` bootstrap a missing project. On `info`, per-scene MIDI problems are reported as `file_error` instead of failing the command. `LOCK_BUSY` messages may be localized; branch on `error.code`, not on the message text.

## Environment and locking

- `MIHRAY_PROJECT` - default project path when `-p/--project` is absent. Empty means `./project.json`. It is not used by the GUI (the GUI takes its path as its first argument).
- `MIHRAY_LOCK_TIMEOUT_MS` - lock wait for CLI mutations, in milliseconds. Default `5000`; unparsable values also fall back to `5000`. The CLI polls every 10 ms and returns `LOCK_BUSY` (exit 5) on timeout. `info` and `notes get` are lock-free.
- `MIHRAY_FONT` - GUI-only optional path to a `.ttf`/`.ttc` CJK font (the GUI otherwise tries Noto Sans CJK / WenQuanYi). Not used by the CLI.
- `.mihray.lock` lives next to `project.json` and is auto-created (zero bytes). Mutating CLI commands hold it for the whole read-modify-write; the GUI tries to acquire it with a 500 ms timeout while saving the project/editor. The lock prevents concurrent writers from tearing whole files and gives the GUI a consistent snapshot to merge from. The GUI three-way merges non-overlapping `project.json` edits (mixer/name/scene/solo/bpm/key changes from both sides are kept); a true structural conflict keeps the external version and shows an error. Scene note writes are different: if the GUI has not yet observed a CLI write and you save, the external notes win and your in-app edit becomes an undo step (`Ctrl+Z` restores it). Writes to the same file still end last-writer-wins at the OS level. Do not delete or rename the lock file while a process is running.

## GUI behavior

- **Timeline thumbnails:** each scene block draws mini note rectangles from the parsed MIDI notes, clipped to the visible area and capped (`THUMBNAIL_MAX_NOTES`). Scene width uses `max note end beat * 60 / project.bpm`, so changing project BPM resizes blocks.
- **Ruler:** single-click seeks without starting playback; double-click seeks and starts playback. The seek beat is converted with the project BPM.
- **Horizontal scrollbar:** the piano roll reserves a bottom strip with a custom horizontal scrollbar for panning the beat view.
- **Solo/mute:** the track panel has Mute and Solo checkboxes; the timeline gutter shows `[M]`, `[S]`, or `[--]`. Audibility is `!muted && (!any_solo || solo)` in both the live engine and offline render.
- **BPM/key:** the transport row has a BPM drag value (20..=400) and a key combo box using the exact whitelist. Changes persist to `project.json` and update the open editor.
- **Preview audio:** clicking a piano key or placing/dragging a note queues a short preview through the audio callback on the open track's effective channel. Preview uses the track program/volume and may ignore mute/solo. Retriggers and pause/stop/seek clear pending previews.
- **Right-click delete:** right-clicking the grid deletes every note whose rectangle contains the pointer in one undo step (descending indices). Right-clicking empty space only clears the selection, with no undo entry.
- **Row alignment:** the left gutter and right lanes both take row tops from `timeline::row_top` / `timeline::row_rect` with zero vertical item spacing, so rows stay aligned.

## QA harness

The GUI QA harness runs in a private nested KWin Wayland/XWayland session and never touches the real desktop session. Scenarios live in `scripts/qa/scenarios/`; `features` covers solo, BPM/key, thumbnails, ruler seek/play, grid placement, right-click delete, scrollbar, and preview.

```bash
bash scripts/qa/run.sh <scenario>
```

On machines where PipeWire/Pulse stream creation hangs, force a silent ALSA null sink:

```bash
ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf bash scripts/qa/run.sh features
```

Do not use process-name pattern kills for cleanup; the harness is PID-scoped. Do not run the GUI in headless CI without the harness.

## Worked example A - melody plus C-G-Am-F arpeggio (run-verified)

This creates `/tmp/mihray-arpeggio/project.json` and its `midi/` directory from scratch, writes a 4-note melody, then adds a 16-note eighth-note arpeggio. The melody and arpeggio overlap; the final expected `note_count` is **20** (4 + 16). Run from the repository root:

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-arpeggio
rm -rf "$DEMO"
mkdir -p "$DEMO"          # pre-create the directory; see path-resolution detail above

$CLI -p "$DEMO" track add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" scene add --track Piano --name Melody
$CLI -p "$DEMO" notes set --track Piano --scene Melody --notes '[{"key":60,"velocity":96,"start":0.0,"length":1.0},{"key":62,"velocity":96,"start":1.0,"length":0.5},{"key":64,"velocity":96,"start":1.5,"length":0.5},{"key":67,"velocity":96,"start":2.0,"length":1.0}]'

# C, G, Am, F: 2 beats per chord, four eighth-note arpeggio notes per chord.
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
{"changed":true,"command":"track.add","ok":true,"track":{"channel":0,"index":0,"muted":false,"name":"Piano","program":0,"scene_count":0,"solo":false,"volume":0.8}}
EXIT=0
{"changed":true,"command":"scene.add","ok":true,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody","start":0.0},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"bpm":120.0,"changed":true,"command":"notes.set","file_bpm":120.0,"note_count":4,"notes":[{"key":60,"length":1.0,"start":0.0,"velocity":96},{"key":62,"length":0.5,"start":1.0,"velocity":96},{"key":64,"length":0.5,"start":1.5,"velocity":96},{"key":67,"length":1.0,"start":2.0,"velocity":96}],"ok":true,"ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"bpm":120.0,"changed":true,"command":"notes.add","file_bpm":120.0,"note_count":20,"notes":[{"key":60,"length":0.5,"start":0.0,"velocity":80},{"key":60,"length":1.0,"start":0.0,"velocity":96},{"key":64,"length":0.5,"start":0.5,"velocity":80},{"key":62,"length":0.5,"start":1.0,"velocity":96},{"key":67,"length":0.5,"start":1.0,"velocity":80},{"key":64,"length":0.5,"start":1.5,"velocity":96},{"key":72,"length":0.5,"start":1.5,"velocity":80},{"key":59,"length":0.5,"start":2.0,"velocity":80},{"key":67,"length":1.0,"start":2.0,"velocity":96},{"key":62,"length":0.5,"start":2.5,"velocity":80},{"key":67,"length":0.5,"start":3.0,"velocity":80},{"key":71,"length":0.5,"start":3.5,"velocity":80},{"key":60,"length":0.5,"start":4.0,"velocity":80},{"key":64,"length":0.5,"start":4.5,"velocity":80},{"key":69,"length":0.5,"start":5.0,"velocity":80},{"key":72,"length":0.5,"start":5.5,"velocity":80},{"key":60,"length":0.5,"start":6.0,"velocity":80},{"key":65,"length":0.5,"start":6.5,"velocity":80},{"key":69,"length":0.5,"start":7.0,"velocity":80},{"key":72,"length":0.5,"start":7.5,"velocity":80}],"ok":true,"ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
EXIT=0
{"bpm":120.0,"command":"info","exists":true,"key":"C","loop":false,"ok":true,"path":"/tmp/mihray-arpeggio/project.json","soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"channel":0,"index":0,"muted":false,"name":"Piano","program":0,"scenes":[{"duration":4.0,"file":"midi/track01_scene01.mid","file_exists":true,"index":0,"name":"Melody","note_count":20,"start":0.0}],"solo":false,"volume":0.8}]}
EXIT=0
```

The arpeggio uses eighth notes (`length` 0.5 beat). For sixteenths, use eight notes per chord (repeat the four-note pattern twice) and set both the step and `length` to 0.25 (still 2 beats per chord); the arpeggio count doubles to 32 (36 notes total with the melody).

## Worked example B - three-track arrangement with loop (run-verified)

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

All 11 commands exited 0. The three note writes returned `note_count` 12, 4, and 3; `project set` returned `{"bpm":120.0,"changed":true,"command":"project.set","key":"C","loop":true,...}`. Final `info` (verbatim):

```text
{"bpm":120.0,"command":"info","exists":true,"key":"C","loop":true,"ok":true,"path":"/tmp/mihray-arrangement/project.json","soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"channel":0,"index":0,"muted":false,"name":"Piano","program":0,"scenes":[{"duration":4.0,"file":"midi/track01_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":12,"start":0.0}],"solo":false,"volume":0.8},{"channel":1,"index":1,"muted":false,"name":"Bass","program":33,"scenes":[{"duration":4.0,"file":"midi/track02_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":4,"start":0.0}],"solo":false,"volume":0.8},{"channel":2,"index":2,"muted":false,"name":"Strings","program":48,"scenes":[{"duration":4.0,"file":"midi/track03_scene01.mid","file_exists":true,"index":0,"name":"Verse","note_count":3,"start":0.0}],"solo":false,"volume":0.8}]}
EXIT=0
```

Summary of that `info`: `bpm: 120.0`, `key: "C"`, `loop: true`; track 0 `Piano` channel 0, program 0, scene `Verse` (`midi/track01_scene01.mid`), 12 notes; track 1 `Bass` channel 1, program 33, scene `Verse` (`midi/track02_scene01.mid`), 4 notes; track 2 `Strings` channel 2, program 48, scene `Verse` (`midi/track03_scene01.mid`), 3 notes; every scene starts at 0.0 s and has duration 4.0 s at 120 BPM.

## Worked example C - ScoreScript into one scene (run-verified)

A two-part score is validated, then only the `lead` part is applied to an existing scene. `score apply` uses the project BPM and ppq 480, not the score's own `%score bpm`.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-score
rm -rf "$DEMO"
mkdir -p "$DEMO"
$CLI -p "$DEMO" track add --name Piano --program 0
$CLI -p "$DEMO" scene add --track Piano --name Melody

cat > /tmp/score-doc.v2.txt <<'EOF'
%score bpm=100 ts=4/4 key=Am
%part lead program=acoustic_grand_piano channel=1 vel=mf
%part bass program=electric_bass_finger channel=2 vel=p
%notes lead
C4:1 D4:1 E4:1 G4:1 |
%notes bass
A2:2 E2:2 |
EOF

$CLI score check --input /tmp/score-doc.v2.txt
$CLI -p "$DEMO" score apply --input /tmp/score-doc.v2.txt --track Piano --scene Melody --part lead
$CLI -p "$DEMO" notes get --track Piano --scene Melody
$CLI score render --input /tmp/score-doc.v2.txt --output /tmp/score-doc.mid
```

Verbatim outputs from the verification run (each exited 0 except the deliberate multi-part error below):

```text
{"bars":1,"bpm":100.0,"command":"score.check","input":"/tmp/score-doc.v2.txt","key":"Am","lenient":false,"note_count":6,"ok":true,"parts":[{"channel":1,"is_drums":false,"midi_channel":0,"name":"lead","note_count":4,"program":0},{"channel":2,"is_drums":false,"midi_channel":1,"name":"bass","note_count":2,"program":33}],"ppq":480,"time_signature":[4,4],"total_ticks":1920,"warnings":[]}
{"bpm":120.0,"changed":true,"command":"score.apply","note_count":4,"ok":true,"part":"lead","ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
{"bpm":120.0,"command":"notes.get","file_bpm":120.0,"note_count":4,"notes":[{"key":60,"length":1.0,"start":0.0,"velocity":80},{"key":62,"length":1.0,"start":1.0,"velocity":80},{"key":64,"length":1.0,"start":2.0,"velocity":80},{"key":67,"length":1.0,"start":3.0,"velocity":80}],"ok":true,"ppq":480,"scene":{"file":"midi/track01_scene01.mid","index":0,"name":"Melody"},"track":{"index":0,"name":"Piano"}}
{"bytes":161,"command":"score.render","input":"/tmp/score-doc.v2.txt","note_count":6,"ok":true,"output":"/tmp/score-doc.mid","parts":[{"channel":1,"is_drums":false,"midi_channel":0,"name":"lead","note_count":4,"program":0},{"channel":2,"is_drums":false,"midi_channel":1,"name":"bass","note_count":2,"program":33}],"ppq":480,"total_ticks":1920}
```

Omitting `--part` on that two-part score is `VALIDATION`:

```text
{"error":{"code":"VALIDATION","details":{"available":["lead","bass"]},"message":"score has 2 parts; choose one with --part"},"ok":false}
EXIT=4
```

## Human + agent live workflow

1. The human starts the GUI and opens the piano roll on the exact track/scene the agent will edit: `./target/debug/mihray /tmp/mihray-arpeggio/project.json`, then opens `Piano / Melody`.
2. The agent runs **one CLI step at a time** against the same project:
   ```bash
   ./target/debug/mihray-cli -p /tmp/mihray-arpeggio notes add --track Piano --scene Melody --notes '[{"key":72,"velocity":80,"start":0,"length":0.5}]'
   ```
3. The watcher notices the new `.mid` within ~100 ms; the piano roll updates in place with the external notes. No restart, re-import, or file-open step is needed. `info`/`notes get` can be used between steps to check state.
4. Each detected external note change becomes one in-app undo snapshot; with one CLI call per step, each call is one undo step. If a step is wrong, `Ctrl+Z` in the piano roll restores the previous notes and PPQ (the project BPM is not part of the snapshot), and immediately writes them back to the `.mid`; `Ctrl+Y` (or `Ctrl+Shift+Z`) redoes. `Ctrl+Z`/`Ctrl+Y` are ignored while a text field has focus.
5. Split edits into more calls if the human needs finer visibility/undo granularity (e.g. add the melody first, then one call per chord). A single call with many notes appears atomically. Multiple writes that land inside the same 100 ms poll coalesce into one observed change/undo step.
6. Tempo changes go through `project set --bpm`; do not try to change tempo with `notes --bpm`. The open editor mirrors the project BPM, and a project BPM change is not undone by `Ctrl+Z`.
7. The human can also single-click the ruler to seek, double-click to seek and play, right-click notes to delete everything under the pointer in one undo step, and use the bottom scrollbar to pan.

The project.json watcher also reloads track/scene/mixer/solo/BPM/key changes while the editor is open; if the edited scene still exists, the editor is retargeted by track/scene index. Deleting the scene, or changing that scene's `file`, closes the editor (undo history is tied to the source `.mid`).

## Agent-closed (batch) workflow

1. Build the whole arrangement with the CLI while the GUI is closed (the examples above are exactly this). For ScoreScript material, use `score apply` per scene/part.
2. Verify with `info` and `notes get`; check `"ok": true` and expected `note_count`. Use `score check` before `score apply`.
3. Open the GUI on the finished project. It loads the project and all referenced `.mid` files at startup. There is no import step.
4. Export a deliverable with the CLI `export --output mix.wav|mix.mp3` (or the GUI Export button); this is an offline render and needs no audio device.
5. App-closed CLI edits have **no app-side undo history**. Before destructive calls (`notes set`, `notes clear`, `notes transpose`, `score apply`, `scene delete`, `track delete`, or a project overwrite), save a copy of the `.mid` or capture `notes get` JSON first. `scene delete` and `track delete` never delete `.mid` files, so the data survives, but the scene/track metadata does not. After the GUI opens, only edits made while the editor is open enter the in-memory undo stack.

## Limitations and pitfalls

- **Beats vs seconds:** all note `start`/`length` values are beats. `scene start` and `info duration` are seconds. Do not write seconds into notes.
- **Project BPM is the only tempo:** playback, render, editor, ghosts, scene width, and `info` duration use `scene.start + beat * 60 / project.bpm`. The scene MIDI's own tempo is metadata. `notes --bpm` is `USAGE`; use `project set --bpm`. MIDI stores tempo in microseconds, so `file_bpm` read back from a scene can differ slightly from `project.bpm`; scheduling ignores it.
- **Undo needs the piano roll open:** undo/redo history is in memory inside the editor (`HISTORY_LIMIT` 100) and snapshots notes plus PPQ only. Closing the editor/app discards it. CLI edits made while the app is closed cannot be undone with `Ctrl+Z`. Changing the open scene's `file` closes the editor rather than carrying history to a different file. Project BPM changes are not part of undo.
- **Solo:** audibility is `!muted && (!any_solo || solo)`. Any solo track silences all non-solo tracks, even if those tracks are unmuted. Preview audition may ignore mute/solo.
- **Stable channels:** `Track.channel` is persisted and normalized on load; deleting a track does not re-instrument the remaining tracks. `track add` assigns the smallest unused channel. Drum status is effective channel 9, not track index 9; a legacy project's index 9 keeps channel 9, but a different track can also use channel 9.
- **Metadata-only deletes:** `scene delete` and `track delete` never unlink `.mid` files. Remove orphan files manually if desired.
- **Score apply is one part per scene:** a multi-part score needs `--part`; ambiguous is `VALIDATION` listing parts, unknown is `NOT_FOUND`. `score apply` ignores `%tempo`, `%cc`, `%pitchbend`, and part mix, uses project BPM and ppq 480, and never humanizes. Humanized `score render` output uses the Rust SplitMix64 PRNG and does not match Python `random.Random` byte for byte.
- **Concurrent edits:** the GUI three-way merges non-overlapping `project.json` changes (for example: the agent adds a scene while the human tweaks a volume or solo). A true structural conflict keeps the external version and displays an error. A track removal concurrent with any external `project.json` edit is deliberately treated as a conflict (external version kept, error shown) because index-based merging cannot safely reconcile shifted tracks. For scene notes, an unobserved external write wins over a human save and the human's edit is pushed onto the undo stack, so `Ctrl+Z` restores it. Two writes to the exact same file still resolve last-writer-wins at the file level.
- **Numerical names need `@`:** `--track 2` is index 2; `--track @2` is the name `"2"`. The same rule applies to scenes.
- **Drum channel:** the drum program restriction applies when a track's effective channel is 9 (GM channel 10): `--program` must be 0..=8. There are at most 16 tracks.
- **Missing scene file:** `notes set/add` creates it with the project BPM and ppq 480 (or `--ppq`); `notes get` on a missing file returns `NOT_FOUND`. `info` reports `file_exists: false` instead of failing.
- **Project path ambiguity:** a non-existent `-p` path without a trailing slash is a project file, not a directory. Pre-create directories (`mkdir -p`) or use a trailing slash.
- **Do not hand-edit `.mid` files while the app is running:** use the CLI so each change is a clean external step and the undo history stays coherent. Hand edits still hot-reload, but are outside the agent's step-by-step control.
- **Hot reload is ~100 ms:** the GUI watches on a 100 ms interval and also uses that interval for idle repaints. A CLI command returning success means the files are written, not that the GUI has already repainted; wait one or two frames before asserting a visual change.
- **`info` is lock-free:** it can observe a project/scene while another process is saving. For a consistent read under concurrent writes, retry after the writer finishes.
- The CLI never plays audio; realtime playback, preview, and instrument loading are GUI/FluidSynth concerns. `export` loads the SoundFont offline to render WAV/MP3, and `score render` only writes MIDI; neither opens an audio device.
- **Export encodes into a fixed format:** WAV is 16-bit stereo PCM at the chosen sample rate; MP3 requires `ffmpeg` with `libmp3lame`. A `loop_playback` project exports one pass, not an infinite loop. The 2 s release tail is included in `duration` and `frames`.
