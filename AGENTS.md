# mihray - agent guide

mihray is a Rust/egui DAW with an FL Studio style arrangement model. A project holds up to 16 **channels** (instruments, one MIDI channel each), any number of **patterns** (named multi-channel `.mid` files), **tracks** (playlist lanes), and **clips** (a pattern placed on a lane). Notes belong to patterns and carry a MIDI `channel` (0..15); a single pattern can hold notes for several instruments at once, and a pattern can be placed many times by different clips. `mihray-cli` is the agent-facing, JSON-in/JSON-out interface: it edits `project.json` and the pattern `.mid` files directly. The GUI watches both every 100 ms (`WATCH_INTERVAL` in `src/main.rs`), reloads them without an import step, mirrors external note edits in an open piano roll, and records each external note write as one in-app undo step. The GUI is the only thing that plays audio; the CLI never opens the audio device. The CLI can also render the project offline to WAV/MP3 (`export`) and parse/apply/render ScoreScript v2 scores (`score check/apply/render`).

`Project.bpm` is the single transport authority. Playback, offline render, the piano roll, timeline clip widths, and `info` duration all schedule at `clip.start + (note.start - clip.offset)` beats, converted with `60 / project.bpm`. The tempo stored inside a pattern `.mid` is metadata only; it is never used for scheduling. Every note write stamps the project BPM into the file. `Project.key` is project metadata and an exact ScoreScript key-signature whitelist entry; it is never used to transpose notes.

## Files and layout

| Path | Purpose |
|---|---|
| `project.json` | v2 project settings (`version`, `soundfont`, `loop_playback`, `bpm`, `key`) plus `channels`, `patterns`, and `tracks`. |
| `midi/*.mid` | Pattern note data. Notes carry a raw MIDI channel (0..15). `notes` in the CLI are expressed in **beats**, not seconds. The file tempo is metadata; project BPM drives playback. |
| `.mihray.lock` | Zero-byte advisory lock file next to `project.json` (same directory). Created by the CLI/GUI and kept; do not treat it as project data. |
| `src/arrangement.rs` | Pure arrangement logic: clip windows, per-channel articulation gates, channel/lane audibility, the flattened playback schedule, and timeline end in beats. |
| `src/main.rs` | GUI shell, 100 ms watcher, project/pattern reload, transport, tabs, status bar, preview forwarding, app-wide undo/redo dispatch state. |
| `src/ui/` | The GUI: `theme.rs` (color/spacing/type tokens + `apply_theme`), `widgets/` (shared channel strip, panel headers, faders, chips, dialog footer, feedback), `menubar.rs` (File/Edit/View/Channel/Pattern/Track), `shell.rs` (transport, tabs, welcome), `browser.rs` (Channel Rack + Pattern Picker), `playlist*.rs` (beat-based lanes, clips, zoom/pan, scrollbars), `mixer.rs`, `editor_host.rs`, `dialogs.rs` and `props*.rs` (in-app path and properties dialogs), `lifecycle.rs` (New/Open/Save As/Close), `watch.rs`, `app_actions.rs`, `project_io.rs`, `undo.rs`, `history.rs`. |
| `docs/ui-redesign.md` | Design audit, token table, shared-widget inventory, per-screen changes, phases, and non-goals for the themed UI. |
| `src/editor.rs`, `src/editor/` | Piano-roll editor for a **pattern**: multi-channel notes colored per channel, active-channel selector, articulation combo, in-memory note undo/redo history ordered by the shared history clock, ruler seek, horizontal scrollbar, note previews, and the held right-click paint eraser. |
| `src/history.rs` | Shared monotonic `HistoryClock` (`u64` sequence + editor-write flag) that orders piano-roll note steps and project snapshot steps. |
| `src/ui/history.rs` | `ProjectHistory` stack of whole-`Project` snapshots (100 steps) used by app-wide undo. |
| `src/ui/undo.rs` | App-wide `undo`/`redo`/`can_undo`/`can_redo` dispatcher, TOCTOU fingerprint guard, transactional project restore. |
| `src/project.rs` | `project.json` load/save, v2 model types, normalization, path resolution, `.mihray.lock` locking, BPM/key/channel validation. |
| `src/midi.rs` | MIDI parse/write, beat conversion, per-channel note pairing, project-BPM event scheduling. |
| `src/synth.rs` | Shared FluidSynth bindings, resource lifetime, MIDI dispatch and stereo rendering for playback and export. |
| `src/engine.rs`, `src/engine/control.rs` | The CPAL callback owns the synth and playback state. The UI queues transport, schedule, channel and preview commands, then reclaims retired resources. Playback and WAV export share `Synth::render_scheduled`. |
| `src/render.rs`, `src/render/` | Offline WAV/MP3 renderer (FluidSynth, no audio device). |
| `src/timeline.rs` | Legacy pure geometry helpers (rows, clip/thumbnail rectangles). The playlist now uses `src/ui/playlist_geometry.rs`; the old helpers are kept with tests for reference. |
| `src/score/` | Rust ScoreScript v2 port: `fraction.rs`, `model.rs`, `pitch.rs`, `instruments.rs`, `parser/`, `compiler.rs`, `apply.rs`. |
| `src/bin/mihray-cli/` | CLI implementation (`args.rs`, `selectors.rs`, `notes_io.rs`, `project_io.rs`, `cmd_channel.rs`, `cmd_pattern.rs`, `cmd_track.rs`, `cmd_clip.rs`, `cmd_notes.rs`, `cmd_info.rs`, `cmd_export.rs`, `cmd_score.rs`, `cmd_project.rs`, `cmd_schema.rs`, `help.rs`, `error.rs`). |
| `scripts/qa/` | Private KWin/XWayland GUI QA harness and scenarios. Current UI scenarios are listed under [QA harness](#qa-harness); older `features`/`editor-*`/`agent-*` scenarios target a previous layout and are stale. |
| `tests/fixtures/score/golden/*.json` | Golden ScoreScript parity fixtures (`score` plus `resolvedNotes`), generated without humanize. |
| `target/debug/mihray`, `target/debug/mihray-cli` | Built binaries. |
| `tests/` | Test suite; do not modify it for composition work. |

## Project format (v2)

Minimal `project.json` shape:

```json
{
  "version": 2,
  "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
  "loop_playback": false,
  "bpm": 120.0,
  "key": "C",
  "channels": [
    {
      "id": 0,
      "name": "Piano",
      "midi_channel": 0,
      "program": 0,
      "volume": 0.8,
      "pan": 0.0,
      "muted": false,
      "solo": false,
      "articulation": "sustain"
    }
  ],
  "patterns": [
    { "id": 0, "name": "Verse", "file": "midi/pattern01.mid" }
  ],
  "tracks": [
    {
      "id": 0,
      "name": "Lane",
      "muted": false,
      "solo": false,
      "linked_channel": 0,
      "clips": [
        { "pattern": 0, "start": 0.0, "length": null, "offset": 0.0, "muted": false }
      ]
    }
  ]
}
```

- `channels[]` - instruments. `id` is a project-local id; `midi_channel` is the real 0..15 channel and must be unique; `program` is 0-based GM (0..127, or 0..=8 when `midi_channel` is 9, the GM drum channel); `volume` is 0..1; `pan` is -1..1; `muted`/`solo` are booleans; `articulation` is one of `sustain`, `staccato`, `spiccato`, `tenuto`, `marcato` (gate 1.0, 0.5, 0.3, 0.9, 0.7). A project holds at most 16 channels.
- `patterns[]` - named multi-channel `.mid` files. `file` is relative to the project directory unless absolute. Multiple clips may share one pattern; a `.mid` file must not be referenced by two pattern entries.
- `tracks[]` - playlist lanes. `linked_channel` is an optional channel `id` used for clip tint/organization; it does not reroute audio, because the notes carry their own MIDI channel. `muted`/`solo` mute the whole lane.
- `clips[]` - `{ pattern, start, length, offset, muted }`. `start`, `length`, and `offset` are **beats**. `length: null` (CLI `auto`/omitted) plays from `offset` to the pattern's natural end. An explicit `length` is authoritative and may extend past the last note; the extra span is silent, so an empty pattern's clip can be trimmed to any positive length. The audible window starts at `offset`; notes outside the window are not played. Clips may overlap on a lane and on the timeline.
- Missing fields fall back to defaults: `version` 2, `soundfont` `/usr/share/soundfonts/FluidR3_GM.sf2`, `loop_playback` false, `bpm` 120, `key` `"C"`, empty `channels`/`patterns`/`tracks`; a new channel defaults to `program` 0, `volume` 0.8, `pan` 0.0, `muted`/`solo` false, `articulation` sustain; a new track defaults to `linked_channel` null and no clips.
- On load, the project is normalized: `version` becomes 2; `bpm` must be finite and positive; an invalid `key` resets to `"C"`; channel/pattern/track ids are made unique per namespace; MIDI channels are made unique (a duplicate gets the smallest free slot); drum programs are clamped to 0..=8; volume is clamped to 0..1 and pan to -1..1; duplicate names get a ` 2`, ` 3`, ... suffix; clips pointing at missing patterns are dropped; clip `start`/`offset`/`length` are clamped to non-negative. More than 16 channels is a load error. Saves always write v2 atomically (temp file plus rename).

Relative pattern/soundfont paths resolve from the directory containing `project.json`; absolute paths are allowed.

Only v2 is accepted: a project file without `"version": 2` is rejected with `IO` and `"不支持的工程版本"`. There is no automatic migration; convert old files before opening them.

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

Path resolution detail: a path that is an existing directory, or ends with `/`, gets `/project.json` appended. A non-existent path without a trailing slash is treated as the project **file** path. For a new demo directory, run `mkdir -p <dir>` first.

Options are `--name value` or `--name=value`; values beginning with `-` are accepted as the next token (for example `--semitones -12`). Unknown options for the chosen command are `USAGE` errors. Commands are space-separated (`notes get`, `clip add`, `score apply`), not dotted. `--lenient` is a bare flag.

## Command reference

### Read-only and project

| Command | Usage | Behavior |
|---|---|---|
| `info` | `info` | Read-only, lock-free project summary. A missing project is success with `"exists": false`. Reports `bpm`, `key`, `loop`, `duration` (seconds), `channels`, `patterns` (with `file_exists`, `note_count`, `notes_by_channel`, `file_error`), `tracks` (with clips and `pattern_index`/`pattern_name`), and `orphan_notes`. |
| `schema` | `schema` | Machine-readable JSON description of the grammar, notes schema, selectors, commands, exit codes, and environment. |
| `project set` | `[--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]` | Update at least one setting. `--loop` accepts `true/false/1/0/yes/no` (case-insensitive). `--soundfont` must be non-empty. `--bpm` must be finite in 20..=400. `--key` must be an exact whitelist entry. Creates `project.json` if missing. |

### Channels

| Command | Usage | Behavior |
|---|---|---|
| `channel add` | `[--name NAME] [--midi-channel N] [--program N] [--volume F] [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]` | Append a channel. Default name is the smallest unique `Channel N`; MIDI channel defaults to the smallest free slot (0..=15); program 0, volume 0.8, pan 0.0, muted/solo false, articulation sustain. Channel 9 accepts only program 0..=8. Maximum 16 channels. |
| `channel set` | `--channel <SEL> [--name NAME] [--midi-channel N] [--program N] [--volume F] [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]` | Update at least one field. Changing `--midi-channel` requires a free target channel and rewrites every note on the old channel across all patterns, reporting `rewritten_notes`. All fields are validated before any MIDI file is touched. |
| `channel delete` | `--channel <SEL>` | Remove channel metadata only. Tracks linked to it get `linked_channel: null`. Notes on the removed MIDI channel stay on disk as orphan notes; `info.orphan_notes` counts them. No file is deleted. |

### Patterns

| Command | Usage | Behavior |
|---|---|---|
| `pattern add` | `[--name NAME] [--file PATH]` | Append a pattern. Default name is the smallest unique `Pattern N`. Without `--file`, creates a unique `midi/patternNN.mid` (with `_2`, `_3`, ... on collision) containing an empty MIDI at the project BPM and ppq 480. With `--file`, creates the file only if missing; existing files are never overwritten. A file may not already be referenced. |
| `pattern set` | `--pattern <SEL> [--name NAME] [--file PATH]` | Update metadata only; at least one flag. Does not create, move, or rewrite the `.mid`. Names are unique. The new file path may not be referenced by another pattern. |
| `pattern delete` | `--pattern <SEL>` | Remove the pattern and every clip that references it (`removed_clips`). The `.mid` file stays on disk. |

### Tracks and clips

| Command | Usage | Behavior |
|---|---|---|
| `track add` | `[--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>]` | Append a playlist lane. Default name is the smallest unique `Track N`; muted/solo false; linked channel absent unless given. `--linked-channel` must reference an existing channel. |
| `track set` | `--track <SEL> [--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>\|none]` | Update at least one field. The literal `none` clears the linked channel. |
| `track delete` | `--track <SEL>` | Remove the lane and its clips (`removed_clips`); pattern files are untouched. |
| `clip add` | `--track <SEL> --pattern <SEL> [--start BEATS] [--length BEATS\|auto] [--offset BEATS] [--muted BOOL]` | Append a clip. `start`/`offset` default 0 and must be >= 0; `length` `auto` or omitted plays to the pattern end; a numeric length must be finite and > 0. Clips may overlap. |
| `clip set` | `--track <SEL> --clip <INDEX> [--pattern <SEL>] [--start BEATS] [--length BEATS\|auto] [--offset BEATS] [--muted BOOL]` | Update at least one field. `--clip` is a 0-based index within the track. |
| `clip delete` | `--track <SEL> --clip <INDEX>` | Remove a clip by index. |

### Notes

| Command | Usage | Behavior |
|---|---|---|
| `notes get` | `--pattern <SEL> [--channel <SEL>]` | Read-only, lock-free. Returns sorted notes with channel, plus project `bpm`, `file_bpm`, `ppq`, and `note_count`. With `--channel`, only that channel's notes are returned. A missing pattern file is `NOT_FOUND`. |
| `notes set` | `--pattern <SEL> [--channel <SEL>] (--notes <JSON> \| --notes-file <PATH\|->) [--ppq N]` | Replace notes. With `--channel`, replace only that channel's notes and keep the others; without it, every incoming note must carry a `channel` and the whole pattern is replaced. Creates a missing file at ppq 480. Writes the project BPM. |
| `notes add` | `--pattern <SEL> [--channel <SEL>] (--notes <JSON> \| --notes-file <PATH\|->) [--ppq N]` | Append notes, then sort by `(start, channel, key, length)`. Same channel rules as `notes set`. |
| `notes transpose` | `--pattern <SEL> [--channel <SEL>] --semitones <I32>` | Shift keys, clamp to 0..=127, and report `clamped`. Scoped to one channel when `--channel` is given. Preserves PPQ and writes the project BPM. |
| `notes clear` | `--pattern <SEL> [--channel <SEL>]` | Clear one channel's notes, or every note when `--channel` is absent. Preserves PPQ and writes the project BPM. |

### Export and ScoreScript

| Command | Usage | Behavior |
|---|---|---|
| `export` | `--output <PATH> [--format wav\|mp3] [--start S] [--end S] [--sample-rate HZ]` | Render the whole timeline offline. Defaults: start 0, end = timeline end, 44100 Hz, 2 s release tail; format comes from the output extension, otherwise WAV. Uses project BPM. |
| `score check` | `--input <PATH> [--lenient]` | Parse a ScoreScript v2 file and report `bpm`, `key`, `ppq`, `time_signature`, `bars`, `total_ticks`, `parts`, `note_count`, and `warnings`. Parse errors are `VALIDATION` with `details.errors`; read errors are `IO`. `--lenient` suppresses overlap errors. |
| `score apply` | `--pattern <SEL> --channel <SEL> --input <PATH> [--part NAME] [--lenient]` | Replace only the target channel's notes in the pattern with one ScoreScript part's tie-merged, gate-applied sounding spans (beats), stamped with that channel. Other channels are preserved. A single-part score is used automatically; a multi-part score without `--part` is `VALIDATION` listing the parts; an unknown `--part` is `NOT_FOUND`. Uses project BPM and ppq 480. Ignores `%tempo`, `%cc`, `%pitchbend`, and part mix; never humanizes. |
| `score render` | `--input <PATH> --output <PATH> [--lenient] [--velocity N]` | Write a type-1 MIDI file from the score. `--velocity` is 0..=127 (default 96). Parse errors are `VALIDATION`; write errors are `IO`. |

Command-specific details:

- `channel add`, `pattern add`, `track add`, and `project set` can bootstrap a missing `project.json`. `clip add/set/delete`, `notes *`, `channel set/delete`, `pattern set/delete`, `track set/delete`, `export`, and `score apply` require an existing project; a missing project or matching entity is `NOT_FOUND`.
- `channel set --midi-channel NEW`: `NEW` must be free (`CONFLICT` otherwise). Every note whose raw channel equals the old channel is rewritten in every pattern file that exists. `rewritten_notes` is the total count. If the new channel is 9, the program is clamped to 0..=8.
- `channel delete` never unlinks a `.mid`; orphan notes remain readable by `notes get` and are counted by `info.orphan_notes`.
- `pattern add --file PATH` creates an empty MIDI only when `PATH` does not exist; an existing file is left untouched and is not overwritten. It refuses a file already referenced by another pattern (`CONFLICT`).
- `pattern set --file PATH` changes metadata only; it does not create the new file or move the old one. `pattern delete` cascades clips but keeps the `.mid`.
- `clip add/set` `--start`, `--offset`, and numeric `--length` are **beats**. `length auto` (or omitting `--length` on add) means null length, which plays to the pattern's natural end; a numeric `length` is authoritative and may exceed the pattern's note extent (the tail is silent, and an empty pattern's clip is resizable at any length).
- `track delete` and `pattern delete` are metadata-only for files: they remove lanes/clips/pattern metadata and never unlink `.mid` files.
- `notes set/add` write the project BPM into the pattern file (a file-tempo mismatch alone also triggers a rewrite); existing PPQ is preserved unless `--ppq` is given. `--ppq` must be an integer in 1..=32767. `--bpm` is not accepted (`USAGE`); tempo changes come from `project set --bpm`.
- `notes get` and `info` are lock-free; mutations hold `.mihray.lock`.

## Notes JSON

`--notes` takes inline JSON; `--notes-file PATH` reads a file, and `--notes-file -` reads stdin. Exactly one of `--notes` or `--notes-file` is required for `notes set`/`notes add`.

Accepted containers:

```json
[
  {"key": 60, "velocity": 100, "start": 0, "length": 1.0, "channel": 0}
]
```

or

```json
{"notes": [{"key": 60, "velocity": 100, "start": 0, "length": 1.0, "channel": 0}]}
```

Fields:

- `key`: integer `0..=127`.
- `velocity`: integer `1..=127`.
- `start`: finite number `>= 0`, in beats from the pattern start.
- `length`: finite number `> 0`, in beats.
- `channel`: optional integer `0..=15`. When `--channel` is given it supplies the default; when `--channel` is absent every note must carry an explicit `channel`.

Unknown fields, a non-array `notes` member, a missing `notes` member, non-integer key/velocity/channel, and trailing garbage are rejected with `VALIDATION` and `details.index`/`details.field`/`details.reason` where applicable.

Channel scoping is the important part:

- `notes get --channel X` filters the returned notes to channel X.
- `notes set --channel X` replaces only channel X's notes; other channels in the same pattern are preserved.
- `notes set` without `--channel` replaces the entire pattern and requires an explicit `channel` on every note.
- `notes add --channel X` appends with X as the default; explicit per-note `channel` values still win.
- `notes transpose --channel X` and `notes clear --channel X` operate on X only; without `--channel` they operate on the whole pattern.

Notes are sorted by `(start, channel, key, length)` in files and CLI output.

## Selectors (`<SEL>`)

Channel, pattern, and track selectors share the same rules:

- Bare decimal string: 0-based index, e.g. `0`, `12`.
- `@name`: exact name, e.g. `@Drums`; use this for numeric names such as `@2`.
- Bare non-numeric string: exact name, e.g. `Piano`.
- Bare decimal always means index. If a channel is named `"2"`, `--channel 2` selects index 2 (or `NOT_FOUND` if there are fewer than 3 channels); `--channel @2` selects the name `"2"`.
- No match or index out of range: `NOT_FOUND` (exit 3), with details such as `available` or `name`.
- A name matching more than one item: `CONFLICT` (exit 6), with `details.matches` listing indices.

`--clip` is always a 0-based index within its selected track; clips have no names. `--linked-channel` uses the channel selector; the literal `none` clears it on `track set`.

## ScoreScript integration

The ScoreScript v2 implementation is a Rust port under `src/score/`. There is no Python runtime dependency.

- `src/score/parser/` produces a frozen `Score`; `src/score/compiler.rs` emits MIDI; `src/score/apply.rs` resolves one part into piano-roll notes; `fraction.rs` is exact rational time; `pitch.rs` and `instruments.rs` hold pitch, GM, drum, and key tables.
- Golden parity fixtures live in `tests/fixtures/score/golden/*.json` and compare `score` plus `resolvedNotes` against the Python reference. Error fixtures live in `tests/fixtures/score/errors/`.
- Humanize uses an in-tree deterministic SplitMix64 PRNG rather than Python's `random.Random`. Timing, gate, velocity precedence, and overlap repair match, but humanized MIDI bytes for the same seed differ from Python. Humanize is never applied by `score apply`.
- `score check` validates and summarizes; `score render` writes a type-1 MIDI file (conductor track plus one track per part); `score apply` replaces one channel's notes in one pattern with exactly one part.
- `score apply` uses the project BPM (not the score's `%score bpm` or `%tempo` map), writes ppq 480, and stamps every applied note with the target channel's MIDI channel. It ignores `%tempo`, `%cc`, `%pitchbend`, and part mix (volume/pan/reverb). It applies articulation gates and tie merging, and reports `bpm`, `ppq`, `part`, `note_count`, and `changed`.
- One ScoreScript part maps to one channel in one pattern. To build a multi-part arrangement, apply each part to a different pattern/channel pair.

## Audio export (WAV / MP3)

```bash
CLI=./target/debug/mihray-cli
$CLI -p /path/to/project export --output mix.wav
$CLI -p /path/to/project export --output mix.mp3
$CLI -p /path/to/project export --output part.wav --start 4 --end 12 --format wav
```

- **WAV** is rendered natively (16-bit stereo PCM, 44100 Hz by default) and needs no external tool.
- **MP3** renders a temporary WAV and converts it with the system `ffmpeg` (`libmp3lame`, `-q:a 2`). If `ffmpeg` is missing the command fails with a clear error; install ffmpeg or export WAV.
- The rendered length is `end - start + 2 s` (release tail). Default `end` is the timeline end in seconds. `--start` skips notes/clips that begin before it. `loop_playback` is ignored: export is one pass.
- Scheduling uses the project BPM and `src/arrangement.rs`: channel mute/solo, lane mute/solo, clip mute, clip window, and per-channel articulation gates all apply. Per-channel program, volume, and pan are applied through the synth. A channel whose effective MIDI channel is 9 uses the GM drum kit. CC7 is ignored (channel volume owns it); other CCs pass through, including CC10, but channel pan is also applied.
- `--format` is inferred from the output extension (`.wav`/`.mp3`) when omitted; a conflicting explicit `--format` is `VALIDATION` (exit 4). A missing/other extension is replaced with the chosen format.
- `--start` must be >= 0; `--end` must be greater than `--start`; `--sample-rate` is an integer in 8000..=192000 (default 44100).
- CLI `--output` paths are relative to the CLI's current working directory, not the project directory. Use an absolute path if you want the file next to the project. The GUI export dialog resolves relative paths against the project directory.
- The CLI takes a consistent snapshot under `.mihray.lock`, then renders without opening an audio device, so it is safe while the GUI is open. Export does not modify `project.json` or the `.mid` files.
- Success output includes `output` (absolute), `format`, `start`, `end`, `duration`, `sample_rate`, `frames`, `bytes`.

## Worked example A - one channel, one pattern, one clip (run-verified)

Creates `/tmp/mihray-fl-build/project.json`, a Piano channel, a Verse pattern, a Lane track linked to Piano, one clip, four melody notes, and a WAV export. Every command exited 0; outputs are verbatim.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-fl-build
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" pattern add --name Verse
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Verse --start 0
$CLI -p "$DEMO" notes set --pattern Verse --channel Piano --notes '[{"key":60,"velocity":96,"start":0.0,"length":1.0},{"key":62,"velocity":96,"start":1.0,"length":0.5},{"key":64,"velocity":96,"start":1.5,"length":0.5},{"key":67,"velocity":96,"start":2.0,"length":1.0}]'
$CLI -p "$DEMO" notes get --pattern Verse --channel Piano
$CLI -p "$DEMO" info
$CLI -p "$DEMO" export --output "$DEMO/mix.wav"
```

Verbatim stdout:

```text
{"changed":true,"channel":{"articulation":"Sustain","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":0.0,"program":0,"solo":false,"volume":0.8},"command":"channel.add","ok":true}
{"changed":true,"command":"pattern.add","ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Verse"}}
{"changed":true,"command":"track.add","ok":true,"track":{"clip_count":0,"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}}
{"changed":true,"clip":{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"start":0.0},"command":"clip.add","ok":true,"track":{"id":0,"index":0,"name":"Lane"}}
{"bpm":120.0,"changed":true,"channel":{"id":0,"index":0,"midi_channel":0,"name":"Piano"},"command":"notes.set","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":1.0,"start":0.0,"velocity":96},{"channel":0,"key":62,"length":0.5,"start":1.0,"velocity":96},{"channel":0,"key":64,"length":0.5,"start":1.5,"velocity":96},{"channel":0,"key":67,"length":1.0,"start":2.0,"velocity":96}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Verse"},"ppq":480}
{"bpm":120.0,"channel":{"id":0,"index":0,"midi_channel":0,"name":"Piano"},"command":"notes.get","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":1.0,"start":0.0,"velocity":96},{"channel":0,"key":62,"length":0.5,"start":1.0,"velocity":96},{"channel":0,"key":64,"length":0.5,"start":1.5,"velocity":96},{"channel":0,"key":67,"length":1.0,"start":2.0,"velocity":96}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Verse"},"ppq":480}
{"bpm":120.0,"channels":[{"articulation":"Sustain","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":0.0,"program":0,"solo":false,"volume":0.8}],"command":"info","duration":1.5,"exists":true,"key":"C","loop":false,"ok":true,"orphan_notes":0,"path":"/tmp/mihray-fl-build/project.json","patterns":[{"file":"midi/pattern01.mid","file_exists":true,"id":0,"index":0,"name":"Verse","note_count":4,"notes_by_channel":{"0":4}}],"soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"clips":[{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"pattern_index":0,"pattern_name":"Verse","start":0.0}],"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}]}
{"bytes":617444,"command":"export","duration":3.5,"end":1.5,"format":"wav","frames":154350,"ok":true,"output":"/tmp/mihray-fl-build/mix.wav","sample_rate":44100,"start":0.0}
```

The melody ends at 3 beats = 1.5 s at 120 BPM; the WAV is 3.5 s because of the 2 s release tail.

## Worked example B - one multi-channel pattern (run-verified)

Two channels share one pattern file. Piano writes channel 0, Bass writes channel 1. Then `notes set --channel Bass` replaces only the bass notes and keeps the piano notes. Every command exited 0; outputs are verbatim.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-fl-multi
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" channel add --name Piano --program 0
$CLI -p "$DEMO" channel add --name Bass --program 33 --volume 0.7
$CLI -p "$DEMO" pattern add --name Combo
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Combo --start 0
$CLI -p "$DEMO" notes set --pattern Combo --notes '[{"key":60,"velocity":96,"start":0,"length":2,"channel":0},{"key":64,"velocity":96,"start":0,"length":2,"channel":0},{"key":36,"velocity":104,"start":0,"length":2,"channel":1},{"key":43,"velocity":104,"start":2,"length":2,"channel":1}]'
$CLI -p "$DEMO" notes get --pattern Combo
$CLI -p "$DEMO" notes get --pattern Combo --channel Bass
$CLI -p "$DEMO" notes set --pattern Combo --channel Bass --notes '[{"key":36,"velocity":110,"start":0,"length":4},{"key":41,"velocity":110,"start":4,"length":4}]'
$CLI -p "$DEMO" notes get --pattern Combo
$CLI -p "$DEMO" info
```

Verbatim stdout:

```text
{"changed":true,"channel":{"articulation":"Sustain","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":0.0,"program":0,"solo":false,"volume":0.8},"command":"channel.add","ok":true}
{"changed":true,"channel":{"articulation":"Sustain","id":1,"index":1,"midi_channel":1,"muted":false,"name":"Bass","pan":0.0,"program":33,"solo":false,"volume":0.7},"command":"channel.add","ok":true}
{"changed":true,"command":"pattern.add","ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"}}
{"changed":true,"command":"track.add","ok":true,"track":{"clip_count":0,"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}}
{"changed":true,"clip":{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"start":0.0},"command":"clip.add","ok":true,"track":{"id":0,"index":0,"name":"Lane"}}
{"bpm":120.0,"changed":true,"command":"notes.set","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":2.0,"start":0.0,"velocity":96},{"channel":0,"key":64,"length":2.0,"start":0.0,"velocity":96},{"channel":1,"key":36,"length":2.0,"start":0.0,"velocity":104},{"channel":1,"key":43,"length":2.0,"start":2.0,"velocity":104}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"},"ppq":480}
{"bpm":120.0,"command":"notes.get","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":2.0,"start":0.0,"velocity":96},{"channel":0,"key":64,"length":2.0,"start":0.0,"velocity":96},{"channel":1,"key":36,"length":2.0,"start":0.0,"velocity":104},{"channel":1,"key":43,"length":2.0,"start":2.0,"velocity":104}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"},"ppq":480}
{"bpm":120.0,"channel":{"id":1,"index":1,"midi_channel":1,"name":"Bass"},"command":"notes.get","file_bpm":120.0,"note_count":2,"notes":[{"channel":1,"key":36,"length":2.0,"start":0.0,"velocity":104},{"channel":1,"key":43,"length":2.0,"start":2.0,"velocity":104}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"},"ppq":480}
{"bpm":120.0,"changed":true,"channel":{"id":1,"index":1,"midi_channel":1,"name":"Bass"},"command":"notes.set","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":2.0,"start":0.0,"velocity":96},{"channel":0,"key":64,"length":2.0,"start":0.0,"velocity":96},{"channel":1,"key":36,"length":4.0,"start":0.0,"velocity":110},{"channel":1,"key":41,"length":4.0,"start":4.0,"velocity":110}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"},"ppq":480}
{"bpm":120.0,"command":"notes.get","file_bpm":120.0,"note_count":4,"notes":[{"channel":0,"key":60,"length":2.0,"start":0.0,"velocity":96},{"channel":0,"key":64,"length":2.0,"start":0.0,"velocity":96},{"channel":1,"key":36,"length":4.0,"start":0.0,"velocity":110},{"channel":1,"key":41,"length":4.0,"start":4.0,"velocity":110}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Combo"},"ppq":480}
{"bpm":120.0,"channels":[{"articulation":"Sustain","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":0.0,"program":0,"solo":false,"volume":0.8},{"articulation":"Sustain","id":1,"index":1,"midi_channel":1,"muted":false,"name":"Bass","pan":0.0,"program":33,"solo":false,"volume":0.7}],"command":"info","duration":4.0,"exists":true,"key":"C","loop":false,"ok":true,"orphan_notes":0,"path":"/tmp/mihray-fl-multi/project.json","patterns":[{"file":"midi/pattern01.mid","file_exists":true,"id":0,"index":0,"name":"Combo","note_count":4,"notes_by_channel":{"0":2,"1":2}}],"soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"clips":[{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"pattern_index":0,"pattern_name":"Combo","start":0.0}],"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}]}
```

`info.notes_by_channel` shows `{"0":2,"1":2}`: one file, two instruments. The Bass replacement left the two Piano notes intact.

## Worked example C - channel articulation and per-channel mix (run-verified)

One channel, one pattern, one clip. The channel is switched to staccato and given a pan/volume mix; `info` shows the result. Every command exited 0; outputs are verbatim.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-fl-mix
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" pattern add --name Intro
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Intro --start 0
$CLI -p "$DEMO" notes set --pattern Intro --channel Piano --notes '[{"key":60,"velocity":90,"start":0,"length":2},{"key":67,"velocity":90,"start":2,"length":2}]'
$CLI -p "$DEMO" channel set --channel Piano --articulation staccato --pan -0.5 --volume 0.6
$CLI -p "$DEMO" info
```

Verbatim stdout:

```text
{"changed":true,"channel":{"articulation":"Sustain","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":0.0,"program":0,"solo":false,"volume":0.8},"command":"channel.add","ok":true}
{"changed":true,"command":"pattern.add","ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Intro"}}
{"changed":true,"command":"track.add","ok":true,"track":{"clip_count":0,"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}}
{"changed":true,"clip":{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"start":0.0},"command":"clip.add","ok":true,"track":{"id":0,"index":0,"name":"Lane"}}
{"bpm":120.0,"changed":true,"channel":{"id":0,"index":0,"midi_channel":0,"name":"Piano"},"command":"notes.set","file_bpm":120.0,"note_count":2,"notes":[{"channel":0,"key":60,"length":2.0,"start":0.0,"velocity":90},{"channel":0,"key":67,"length":2.0,"start":2.0,"velocity":90}],"ok":true,"pattern":{"file":"midi/pattern01.mid","id":0,"index":0,"name":"Intro"},"ppq":480}
{"changed":true,"channel":{"articulation":"Staccato","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":-0.5,"program":0,"solo":false,"volume":0.6},"command":"channel.set","ok":true,"rewritten_notes":0}
{"bpm":120.0,"channels":[{"articulation":"Staccato","id":0,"index":0,"midi_channel":0,"muted":false,"name":"Piano","pan":-0.5,"program":0,"solo":false,"volume":0.6}],"command":"info","duration":2.0,"exists":true,"key":"C","loop":false,"ok":true,"orphan_notes":0,"path":"/tmp/mihray-fl-mix/project.json","patterns":[{"file":"midi/pattern01.mid","file_exists":true,"id":0,"index":0,"name":"Intro","note_count":2,"notes_by_channel":{"0":2}}],"soundfont":"/usr/share/soundfonts/FluidR3_GM.sf2","tracks":[{"clips":[{"index":0,"length":null,"muted":false,"offset":0.0,"pattern_id":0,"pattern_index":0,"pattern_name":"Intro","start":0.0}],"id":0,"index":0,"linked_channel":0,"muted":false,"name":"Lane","solo":false}]}
```

`info.duration` is 2.0 s: the last note ends at beat 4, and 4 beats at 120 BPM is 2 s. `notes_by_channel` is `{"0":2}`, and the channel now carries `"articulation":"Staccato"`, `pan -0.5`, `volume 0.6`. There is no per-clip volume; use the channel strip or `channel set` for level and pan.

## Output, exit codes, and errors

Success: one compact JSON object on stdout with `"ok": true` and `"command"`; exit 0. Mutation commands include `"changed": true|false` (true when the file/project content actually changed; `channel add`, `pattern add`, `track add`, `clip add`, `channel delete`, `pattern delete`, `track delete`, and `clip delete` are always true). `notes transpose` also includes `"clamped"`; `notes get` does not include `changed`. Note commands include `bpm` (project), `file_bpm` (file), and `ppq`.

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
| 3 | `NOT_FOUND` | Missing project, missing pattern file for `notes get`, unknown/out-of-range selector, unknown score part |
| 4 | `VALIDATION` | Bad value, invalid notes JSON, invalid ScoreScript, ambiguous score part, empty name/path, max channels, drum-channel program out of range, bad `--bpm`/`--key` |
| 5 | `IO` | File read/write/parse failure, MIDI parse/write failure, score read/write failure, or a lock error other than busy |
| 5 | `LOCK_BUSY` | Could not acquire `.mihray.lock` within `MIHRAY_LOCK_TIMEOUT_MS` |
| 6 | `CONFLICT` | Duplicate channel/pattern/track name, free-channel conflict, ambiguous selector, or file already referenced |

Malformed MIDI is `IO`. `info` and `schema` need no existing project. `notes get` needs an existing project and pattern but is lock-free. `channel add`, `pattern add`, `track add`, and `project set` bootstrap a missing project; the other mutating commands return `NOT_FOUND` when the project or selected entity is missing. `info` reports per-pattern MIDI problems as `file_error` instead of failing the command. `LOCK_BUSY` messages may be localized; branch on `error.code`, not on the message text.

## Environment and locking

- `MIHRAY_PROJECT` - default project path when `-p/--project` is absent. Empty means `./project.json`. It is not used by the GUI (the GUI takes its path as its first argument).
- `MIHRAY_LOCK_TIMEOUT_MS` - lock wait for CLI mutations, in milliseconds. Default `5000`; unparsable values also fall back to `5000`. The CLI polls every 10 ms and returns `LOCK_BUSY` (exit 5) on timeout. `info` and `notes get` are lock-free.
- `MIHRAY_FONT` - GUI-only optional path to a `.ttf`/`.ttc` CJK font (the GUI otherwise tries Noto Sans CJK / WenQuanYi). Not used by the CLI.
- `.mihray.lock` lives next to `project.json` and is auto-created (zero bytes). Mutating CLI commands hold it for the whole read-modify-write; the GUI tries to acquire it with a 500 ms timeout while saving the project/editor. The lock prevents concurrent writers from tearing whole files and gives the GUI a consistent snapshot to merge from. Do not delete or rename the lock file while a process is running.

## GUI behavior

- **Top menu bar:** `File` (`New Project…`, `Open Project…`, `Save As…`, `Project Settings…` with Key + SoundFont, `Export Audio…`, `Close Project`, `Quit`), `Edit` (`Undo`, `Redo`, `Select All`, `Delete`; Undo/Redo enabled whenever the project or note history has a step), `View` (`Playlist`, `Mixer`, `Zoom In`, `Zoom Out`, `Fit`), `Channel` (`Add Channel`, `Delete Selected Channel`, `Channel Properties…`), `Pattern` (`Add Pattern`, `Open in Piano Roll`, `Pattern Properties…`, `Delete Pattern`), `Track` (`Add Track`, `Add Clip to Selected Track`, `Delete Selected Track`). Export is in the File menu, not the transport.
- **Transport:** Play/Pause, Stop, a position slider, position/duration/sample-rate readout, Loop checkbox, and a BPM drag value (20..=400). Space toggles play when a project is open and no text field has focus. The Edit menu Undo/Redo items are enabled whenever either the project or note history has a step, and they use the same dispatcher as the keyboard shortcuts.
- **Tabs:** `播放列表` (playlist) and `Mixer`; when the piano roll is open, a selected `钢琴卷帘` label joins them. Clicking `播放列表` or `Mixer` closes the piano roll and switches view; there is no separate back button.
- **Status bar:** shows the project path, export status (`导出中…`, `已导出 <n>s`, or `导出失败`), and the current error in red.
- **Left panel (project open):** Channel Rack plus Pattern Picker. A channel row shows its name (single-click selects, double-click renames), `Ch N`, a program dropdown (GM program name for melodic channels, drum-kit name for `Ch 10`), Vol and Pan sliders, Mute/Solo, an articulation combo, and a gear button for Channel Properties. `+` adds a channel; `-` opens a delete confirmation (metadata only). The pattern list is the playlist brush library and shows note count; single-click selects the brush, double-click opens the piano roll, and the context menu offers open, properties, and delete. `+`/`-` add or delete patterns; deleting a pattern also removes the playlist clips that reference it.
- **Playlist:** beat-based lanes with an adaptive ruler, clips drawn from pattern windows, and a playhead. `Ctrl+wheel` zooms around the pointer; plain wheel and shift+wheel pan; middle-drag pans both axes; horizontal and vertical scrollbars are always available. Drag a clip body to move it, drag an edge to trim it (`Alt` bypasses snapping), and use the context menu to open the pattern, edit clip properties, duplicate, or delete. Clicking an empty lane with a pattern selected places a clip there (snapped unless `Alt`). The gutter has per-lane Mute/Solo buttons; double-click opens Track Properties, and the context menu can delete the lane. Clicking the ruler seeks.
- **Mixer:** one strip per channel with name, `Ch`, program dropdown, Vol, Pan, Mute/Solo, an articulation combo, and a Channel Properties button. There is no per-clip volume; articulation is per channel. Lane mute/solo stays in the playlist gutter.
- **Piano roll (opens a pattern):** toolbar shows the pattern name, Play from clip start, Close, Undo/Redo, BPM/PPQ/note count, tools (Draw, Paint, Select, Delete, Slice), an active-channel selector, an articulation combo for that channel, snap, horizontal and vertical zoom, a velocity lane toggle, and a ghosts toggle. Notes are colored by MIDI channel; notes outside the active channel are dimmed. Drawing, painting, moving, resizing, deleting, and the eraser only touch the active channel. A held right-click drag is a paint eraser: it deletes every active-channel note under the pointer and the whole hold is one undo step. Right-clicking empty space only clears the selection (no undo entry). Double-clicking a note opens note properties. Holding the mouse on a keyboard key sustains that note until release (the key stays highlighted); drawing and pitch-drag previews remain one-shot.
- **Undo/redo:** `Ctrl+Z` undoes, `Ctrl+Y` or `Ctrl+Shift+Z` redoes. Undo is app-wide: playlist clip move/trim/create/duplicate/delete, track add/delete/mute/solo, track/clip properties, channel and pattern add/delete/properties, channel strips (volume/pan/mute/solo/articulation/rename), project settings (BPM, loop, key, soundfont), and piano-roll note edits all produce undo steps. A shared monotonic sequence orders the piano-roll note history and the whole-`project.json` snapshot history, so `Ctrl+Z` always reverts the most recent action whichever surface caused it. Each stack keeps 100 in-memory steps. One continuous gesture is one step: a clip drag and a slider/BPM drag each commit on release, and a drag that returns to its start creates no step. Undo/redo is refused during an active clip drag, a piano-roll gesture, a note-properties window, or an open dialog. Pattern-add undo restores the pattern metadata but never deletes the `.mid` (matching pattern delete); pattern-delete undo restores its clips.
- **Project lifecycle:** `New Project…`, `Open Project…`, `Save As…`, `Close Project`, and switching projects are available from the File menu. `Open Project…` (and the welcome screen's 打开工程… button) raises the desktop's own file chooser through the XDG desktop portal (rfd, with a zenity fallback), then opens the selected project; `New Project…` and `Save As…` still use in-app path dialogs. `Save As` keeps relative pattern/soundfont paths working by absolutizing them when the project directory changes. `Quit` persists first. While no project is open, the watcher no-ops and the app never writes project or pattern files.
- **Hot reload:** the watcher runs every 100 ms, reloads `project.json` and any changed pattern `.mid`, retargets an open piano roll when its pattern still exists, and keeps non-overlapping external project edits. If an edited pattern's `file` changes or the pattern is deleted, the editor closes instead of carrying history to a different file.

## UI invariants (learned from user reports)

These are binding rules for every GUI change. When the user reports a defect class, add the invariant here and a regression scenario; do not only patch the instance.

- **Transient modal state is re-stored.** A dialog taken from `app.dialog` must be put back while it is still `Open`; only `Cancel`/`Confirm` clear it. An `Option::take()` without a re-store renders for one frame and looks like "the button does nothing". The backdrop cancels.
- **Sub-rect painters must clip.** Anything painted into a sub-rect (ruler, clip body, lane, gutter) uses `Painter::with_clip_rect` or an intersected rect. Coordinate math is not a clip: a clip whose start scrolls left of the viewport must not paint over the track-list gutter, and ruler labels/ticks must not escape the ruler.
- **A held input owns its note-off.** Press starts a sustained preview; release, window focus loss, editor close, or retarget stops it. One-shot previews (drawing, pitch drag) stay one-shot. Send the off before a re-press of the same key.
- **Explicit clip length is authoritative.** `length: null` follows the pattern end; an explicit length is never clamped to the note extent (silent tail), including an empty pattern. Timeline, export, thumbnails, and `info.duration` follow the same rule.
- **One control per destination.** Do not add a second button for something a tab/menu already does.
- **Instruments are chosen by name.** Never expose raw GM program numbers as the primary control; channel 9 lists the drum kits 0..=8.
- **Verify the widget across frames.** A control that appears but vanishes (modal flash) or paints outside its region is a defect even if a unit test passes.
- **Every interactive control gets a QA scenario.** The scenario must exercise the control and assert persisted state (`project.json`/MIDI) plus a screenshot, not only that the window rendered.
- **Real GUI verification is mandatory.** Unit tests are the floor; the nested-KWin harness screenshot/pixel/JSON assertions are the ceiling.

## QA harness

The GUI QA harness runs in a private nested KWin Wayland/XWayland session and never touches the real desktop session. Scenarios live in `scripts/qa/scenarios/`; the current UI coverage is:

- `redesign.sh` - playlist shell, File menu, New/Settings/Export dialogs, Mixer tab, opening a pattern in the piano roll, and dragging a clip (asserts the persisted v2 `start`).
- `redesign-v2.sh` - full themed sweep: project/browser, File menu, New/Save As/Project Settings/Export, program picker, Mixer, selected+dragged clip, piano roll, cancel-safe delete modal, long channel name, in-dialog error banner, 900x640 reflow, welcome, and the empty-project state.
- `eraser.sh` - held right-click paint eraser over stacked notes, verified through `notes get`, then one `Ctrl+Z` restoring the whole hold.
- `smoke.sh` - idle UI, Play via XTEST, playing UI.
- `lifecycle.sh` - File -> Close (welcome state), File -> Open Project through the XDG portal (a private-bus portal stub answers the real OpenFile request with the fixture, since the harness cannot drive a compositor-owned dialog), New (creates a fresh empty v2 project).
- `playlist-scroll.sh` - zoom + horizontal scroll; the gutter crop must stay pixel-identical (clip bodies are lane-clipped, ruler stays inside the ruler).
- `clip-length.sh` - an empty pattern's clip right-edge drag persists the new explicit length.
- `key-hold.sh` - mouse-hold on a piano key keeps it highlighted until release.
- `pattern-delete.sh` - the delete confirmation persists across frames, 确定 removes the pattern and its clips, 取消/backdrop does not mutate; `+` adds a library pattern without a clip.
- `tabs.sh` - the piano-roll tab row has no duplicate back button; the 播放列表 tab returns and closes the roll.
- `program-select.sh` - the channel program dropdown lists names and persists the chosen program.

```bash
bash scripts/qa/run.sh redesign
bash scripts/qa/run.sh redesign-v2
bash scripts/qa/run.sh eraser
bash scripts/qa/run.sh smoke
bash scripts/qa/run.sh lifecycle
bash scripts/qa/run.sh playlist-scroll
bash scripts/qa/run.sh clip-length
bash scripts/qa/run.sh key-hold
bash scripts/qa/run.sh pattern-delete
bash scripts/qa/run.sh tabs
bash scripts/qa/run.sh program-select
```

On machines where PipeWire/Pulse stream creation hangs, force a silent ALSA null sink:

```bash
ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf bash scripts/qa/run.sh redesign
ALSA_CONFIG_PATH=$PWD/scripts/qa/alsa-null.conf bash scripts/qa/run.sh redesign-v2
```

The older `features`, `editor-smoke`, `editor-tools`, and `agent-*` scenarios target the previous layout and are legacy/stale, not current coverage. Do not use process-name pattern kills for cleanup; the harness is PID-scoped. Do not run the GUI in headless CI without the harness.

## Limitations and pitfalls

- **v2 only:** `project.json` must contain `"version": 2`. Files without it or with version 1 are rejected (`IO`, `不支持的工程版本`); there is no automatic migration.
- **Beats vs seconds:** note `start`/`length`, clip `start`/`length`/`offset`, and `info` scheduling are beats. `export --start/--end` and `info.duration` are seconds. Do not write seconds into note or clip fields.
- **Project BPM is the only tempo:** playback, render, editor, timeline, and `info` duration use `clip.start + beat * 60 / project.bpm`. The pattern MIDI's own tempo is metadata; `file_bpm` read back from a file can differ slightly from `project.bpm` because MIDI stores microseconds, and playback ignores it. `notes --bpm` is `USAGE`; use `project set --bpm`.
- **16 channels, unique MIDI channels:** a project holds at most 16 channels; each `midi_channel` is unique and stable unless you explicitly change it with `channel set --midi-channel`. Changing a channel rewrites notes on the old channel across every pattern and reports `rewritten_notes`.
- **Drum channel:** the drum program restriction applies when a channel's `midi_channel` is 9 (GM channel 10). Its `program` must be 0..=8. Drum status is the MIDI channel, not the channel index.
- **Clips may overlap:** both on one lane and across lanes. Multiple clips may share a pattern, and each placed clip plays its own window. There is no automatic conflict resolution.
- **Clip length is authoritative:** `length auto`/null plays from `offset` to the pattern's natural end; an explicit `length` may extend past the last note (silent tail) and is never clamped, so an empty pattern's clip can be trimmed to any positive length. An `offset` at or past the natural length plays nothing. Notes/CC outside the window are skipped; `info.duration` and export include explicit silent tails.
- **Orphan notes are real:** `channel delete` and `pattern delete` keep `.mid` files. Notes whose channel no longer has a channel entry remain readable by `notes get` and are counted by `info.orphan_notes`, but they do not play. `pattern delete` removes clips but not the file.
- **No per-scene volume (legacy term):** the old scene model is gone; there is no scene-level or per-clip mixer. Use per-channel `volume`/`pan`/`mute`/`solo`; articulation is per channel. Lane mute/solo is separate and affects the whole lane.
- **`linked_channel` is organizational:** it tints clips and links a lane to a channel in the UI. Audio routing follows each note's MIDI channel and that channel's settings, not `linked_channel`.
- **Selectors:** bare decimals are indices; numeric names need `@`. `--clip` is always an index within its track. Ambiguous names are `CONFLICT`; missing ones are `NOT_FOUND`.
- **Pattern sharing and files:** two pattern entries may not point at the same `.mid`. `pattern add --file` never overwrites an existing file and refuses a file already referenced. `pattern set --file` changes metadata only and does not create or move files.
- **Undo is in-memory and session-scoped:** `Ctrl+Z`/`Ctrl+Y` cover every project mutation and piano-roll note edits while the roll is open; each stack keeps 100 steps. Closing the app loses history. Closing or switching away from the piano roll drops its note history (the project history survives). External `project.json` edits clear the project undo and redo stacks because the external file is authoritative; external `.mid` edits while the roll is open still become one note undo step. `New`, `Open`, `Close`, and `Save As` to a different path clear history (`Save As` rewrites relative paths; saving to the same path does not). Undo of a project step re-derives the selection, pattern cache, open-editor mapping, soundfont, loop, and schedule; if the change removes or remaps the open pattern, the piano roll closes. Playback continues across undo; undoing a BPM change swaps the schedule but does not re-seek, so the audible position can jump. Undo never rewrites the note channels for a GUI `midi_channel` change (the GUI dialog does not rewrite notes either).
- **Solo/mute:** any solo channel silences non-solo channels; any solo lane silences non-solo lanes. Audibility is `!muted && (!any_solo || solo)` at both levels. Preview audition may ignore mute/solo.
- **Concurrent edits:** the GUI reloads non-overlapping external `project.json` changes and retargets the editor. For notes, an unobserved external write wins over a human save and the human's edit becomes an undo step. Two writes to the exact same file still resolve last-writer-wins; avoid racing a human on the same pattern.
- **Project open uses the system file chooser:** `Open Project…` asks the XDG desktop portal for a file (rfd; zenity if the portal is unavailable) on a worker thread, so the app keeps rendering until the choice arrives. Selecting an unreadable or non-v2 project reports the error in the status bar and leaves the current project untouched. `New Project…`, `Save As…`, and Export still use in-app text path dialogs. CLI export paths are relative to the CLI cwd; relative GUI export paths are relative to the project directory.
- **Pattern file absence:** `notes get` on a missing pattern file is `NOT_FOUND`; `notes set/add` create it at ppq 480. `info` reports `file_exists: false` and does not fail. `score apply` also creates a missing pattern file.
- **Do not hand-edit `.mid` files while the app is running:** use the CLI so each change is a clean external step and the undo history stays coherent. Hand edits still hot-reload, but they are outside the agent's step-by-step control.
- **Hot reload is ~100 ms:** a CLI command returning success means the files are written, not that the GUI has repainted; wait one or two frames before asserting a visual change.
- **`info` and `notes get` are lock-free:** they can observe a project while another process is saving. For a consistent read under concurrent writes, retry after the writer finishes.
- **The CLI never plays audio:** realtime playback, preview, and instrument loading are GUI/FluidSynth concerns. `export` loads the SoundFont offline to render WAV/MP3, and `score render` only writes MIDI; neither opens an audio device.
- **Export encodes into a fixed format:** WAV is 16-bit stereo PCM at the chosen sample rate; MP3 requires `ffmpeg` with `libmp3lame`. A `loop_playback` project exports one pass, not an infinite loop. The 2 s release tail is included in `duration` and `frames`.
- **Path ambiguity:** a non-existent `-p` path without a trailing slash is a project file, not a directory. Pre-create directories (`mkdir -p`) or use a trailing slash.
