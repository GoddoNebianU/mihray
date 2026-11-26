---
name: mihray-compose
description: >-
  Compose in mihray via mihray-cli: use when asked to compose in mihray, add
  an arpeggio/chords/melody to mihray, write MIDI notes to mihray, arrange
  channels/patterns/clips in mihray DAW, set the project BPM/key, set channel
  articulation, solo or mute channels or lanes, import a ScoreScript .v2.txt
  into a pattern channel, export WAV/MP3 from mihray, or do agent compose DAW
  work. Includes the build, the live piano-roll loop with Ctrl+Z safety, batch
  composition while the app is closed, offline export, selectors, notes JSON,
  exit codes, and pitfalls.
---

# Compose in mihray

`mihray-cli` is the agent interface to the mihray DAW. It edits `project.json` and pattern `.mid` files directly, prints one JSON object per call, and never plays audio. The GUI watches files every 100 ms, so while it is open your CLI writes appear in the piano roll and become in-app undo steps.

`Project.bpm` is the single transport authority: playback, offline export, the piano roll, timeline clip widths, and `info` duration all schedule at `clip.start + (note.start - clip.offset)` beats, converted with `60 / project.bpm`. The tempo stored inside a pattern `.mid` is metadata only. `Project.key` is metadata and never transposes notes.

Use the CLI for all note and arrangement work. Do not edit `.mid` files by hand while the GUI is running, and do not modify the repo's source as part of composition.

## Model in one paragraph

A project has **channels** (instruments, one unique MIDI channel 0..15 each, max 16), **patterns** (named multi-channel `.mid` files), **tracks** (playlist lanes), and **clips** (a pattern placed on a lane at a beat). Notes belong to patterns and carry a raw MIDI `channel`; one pattern can hold notes for several instruments. `linked_channel` on a track only tints clips and links the lane to a channel in the UI; audio follows the note's MIDI channel and that channel's settings. Clips may overlap, and several clips may share one pattern.

## Quick start

From the mihray repository root:

```bash
cargo build --offline --bin mihray-cli
CLI=./target/debug/mihray-cli
$CLI -p /path/to/project.json info
```

`info` is read-only and lock-free. It returns `"ok":true` with `"exists":false` if the project is missing, and reports project `bpm`, `key`, channels, patterns (with `note_count` and `notes_by_channel`), tracks, clips, `duration` (seconds), and `orphan_notes`.

To start a new project, pre-create the directory (a non-existent `-p` path without a trailing slash is treated as a project *file*), then build the arrangement:

```bash
mkdir -p /tmp/my-song
$CLI -p /tmp/my-song channel add --name Piano --program 0
$CLI -p /tmp/my-song pattern add --name Verse
$CLI -p /tmp/my-song track add --name Lane --linked-channel Piano
$CLI -p /tmp/my-song clip add --track Lane --pattern Verse --start 0
```

`channel add`, `pattern add`, `track add`, and `project set` can create `project.json`. `clip add/set/delete`, `notes *`, `channel set/delete`, `pattern set/delete`, `track set/delete`, and `score apply` need an existing project with a matching entity.

## Channels, patterns, tracks, clips

```bash
# Channels: instruments. Default midi channel is the smallest free slot.
$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8 --pan -0.2
$CLI -p "$DEMO" channel add --name Drums --midi-channel 9 --program 0
$CLI -p "$DEMO" channel add --name Bass --program 33 --volume 0.7

# Patterns: named MIDI files. Omit --file for an auto midi/patternNN.mid.
$CLI -p "$DEMO" pattern add --name Verse
$CLI -p "$DEMO" pattern add --name Chorus --file midi/chorus.mid

# Tracks: lanes. linked-channel is organizational, not audio routing.
$CLI -p "$DEMO" track add --name Lead --linked-channel Piano
$CLI -p "$DEMO" track add --name Low --linked-channel Bass

# Clips: a pattern placed on a lane. start/length/offset are BEATS.
$CLI -p "$DEMO" clip add --track Lead --pattern Verse --start 0
$CLI -p "$DEMO" clip add --track Lead --pattern Chorus --start 16 --offset 0
$CLI -p "$DEMO" clip add --track Low --pattern Verse --start 0 --length 8
```

- `clip add --length auto` (or omitting `--length`) is null length, which plays from `offset` to the pattern's natural end. The audible window is clamped to the pattern's natural length.
- Clips may overlap on one lane and across lanes. Reusing one pattern in several clips is normal.
- `pattern delete` removes the pattern and every clip that references it (`removed_clips`) but keeps the `.mid`. `clip delete --track <SEL> --clip <INDEX>` removes one clip by index.
- `track delete` removes the lane and its clips, never the pattern file. `channel delete` removes only metadata and leaves orphan notes in the `.mid`.

## Project tempo, key, solo, and channels

```bash
$CLI -p "$DEMO" project set --bpm 90 --key Am
$CLI -p "$DEMO" channel set --channel Strings --solo true
$CLI -p "$DEMO" channel set --channel Strings --solo false --muted true
$CLI -p "$DEMO" track set --track Strings --muted true --linked-channel none
```

- `--bpm` is finite in `20..=400`. It changes playback/export tempo immediately; pattern `.mid` files are not rewritten by `project set`.
- `--key` is an exact key-signature whitelist entry (`C`, `F#`, `Am`, `D#m`, ...). It is metadata, not a transpose.
- Channel audibility is `!muted && (!any_solo || solo)` across channels. Any solo channel silences non-solo channels, even unmuted ones. Lane mute/solo works the same way and silences the whole lane.
- A channel's `midi_channel` is 0..15, unique, and stable unless changed with `channel set --midi-channel NEW`. That rewrite touches every note on the old channel in every pattern and reports `rewritten_notes`. `NEW` must be free (`CONFLICT` otherwise).
- Drum status is MIDI channel 9 (GM channel 10), not channel index. A channel whose `midi_channel` is 9 accepts only `--program 0..=8`.
- `track set --linked-channel none` clears the link. `linked_channel` does not reroute audio.

## Choose the loop

### Live loop (human is watching the piano roll)

1. The human opens the GUI on the project and opens the piano roll on the exact pattern (double-click its row in the Pattern Picker).
2. Run **one** CLI mutation per step and check `"ok": true`.
3. The watcher applies the new `.mid` within ~100 ms. No restart or import is needed.
4. Each detected external note change becomes one undo snapshot. If a step is wrong, tell the human to press `Ctrl+Z` in the piano roll: it restores the previous notes and PPQ, then writes them back to the `.mid`. `Ctrl+Y` or `Ctrl+Shift+Z` redoes. Project BPM is not part of undo.
5. One CLI call per step gives the human one visible change and one undo step. Do not batch unrelated edits when they are watching. Writes landing inside the same 100 ms poll can coalesce.

### Batch loop (app is closed)

1. Build the whole arrangement with the CLI.
2. Verify with `info` and `notes get`; check `"ok": true` and the expected `note_count`.
3. Open the GUI on the finished project. MIDI files are loaded at startup; there is no import step.
4. There is **no app-side undo** for app-closed edits. Before `notes set`, `notes clear`, `notes transpose`, `score apply`, `pattern delete`, `track delete`, `channel delete`, or a project overwrite, capture `notes get` JSON or copy the `.mid`.

## Write notes: per-channel scoping

Notes live in a pattern and are written with a MIDI `channel`. Pass `--channel <SEL>` to scope a command to one channel and to supply the default for notes that omit `channel`.

```bash
# Replace only Piano's notes in Verse; other channels are preserved.
$CLI -p "$DEMO" notes set --pattern Verse --channel Piano \
  --notes '[{"key":60,"velocity":96,"start":0,"length":1},{"key":64,"velocity":96,"start":1,"length":1}]'

# Append a note for the same channel.
$CLI -p "$DEMO" notes add --pattern Verse --channel Piano \
  --notes '[{"key":67,"velocity":90,"start":2,"length":0.5}]'

# Without --channel, every note needs an explicit channel and set replaces the whole pattern.
$CLI -p "$DEMO" notes set --pattern Combo \
  --notes '[{"key":60,"velocity":96,"start":0,"length":2,"channel":0},{"key":36,"velocity":104,"start":0,"length":2,"channel":1}]'

# Read one channel, transpose one channel, or clear one channel.
$CLI -p "$DEMO" notes get --pattern Verse --channel Piano
$CLI -p "$DEMO" notes transpose --pattern Verse --channel Piano --semitones 12
$CLI -p "$DEMO" notes clear --pattern Verse --channel Piano
```

- `notes set --channel X` keeps the other channels in the same `.mid`; `notes set` without `--channel` replaces everything and requires a per-note channel.
- `notes add` appends then sorts by `(start, channel, key, length)`.
- `notes transpose` clamps keys to `0..=127` and reports `clamped`; `notes clear` without `--channel` clears the whole pattern.
- Existing PPQ is preserved unless `--ppq N` is given (1..=32767). Notes commands write the project BPM; `--bpm` is `USAGE`.
- A missing pattern file is `NOT_FOUND` for `notes get`; `notes set/add` create it at ppq 480.

## Multi-channel patterns

One pattern can drive several channels. Add a channel first, then write notes with that channel's MIDI number.

```bash
$CLI -p "$DEMO" channel add --name Bass --program 33 --volume 0.7
$CLI -p "$DEMO" notes add --pattern Melody \
  --notes '[{"key":36,"velocity":104,"start":0,"length":8,"channel":1}]'
$CLI -p "$DEMO" notes get --pattern Melody --channel Bass
```

`info.patterns[].notes_by_channel` then shows each channel's note count. A clip of that pattern plays all of it, so a single clip can sound Piano and Bass together.

## Articulation and per-channel mix

Articulation shortens sounding length per channel at playback/export time; it does not edit the `.mid`.

```bash
$CLI -p "$DEMO" channel set --channel Piano --articulation staccato --pan -0.3 --volume 0.6
$CLI -p "$DEMO" channel set --channel Bass --articulation tenuto --pan 0.4
$CLI -p "$DEMO" info
```

- Gates: `sustain` 1.0, `staccato` 0.5, `spiccato` 0.3, `tenuto` 0.9, `marcato` 0.7. Unknown labels are `VALIDATION`; JSON load falls back to sustain.
- `volume` is 0..1, `pan` is -1..1. Both are per channel, applied by the synth during playback and export.
- There is no per-clip volume. Use the channel strip; use lane mute/solo in the playlist gutter for the whole lane.
- `channel set --midi-channel NEW` can re-instrument a part and rewrites the notes on the old channel across every pattern.

## ScoreScript input

Use ScoreScript v2 when you want a compact text score rather than raw note JSON:

```bash
$CLI score check  --input score.v2.txt
$CLI -p "$DEMO" score apply --input score.v2.txt --pattern Verse --channel Piano --part lead
$CLI score render --input score.v2.txt --output score.mid
```

- `score check` validates and reports parts, note count, bars, ticks, bpm, key, ppq, and warnings. Parse errors are `VALIDATION` with `details.errors`.
- `score apply` replaces only the target channel's notes in the pattern with one part's tie-merged, gate-applied sounding spans. A single-part score is chosen automatically; a multi-part score needs `--part` (ambiguous is `VALIDATION` listing parts, unknown is `NOT_FOUND`). It uses the **project BPM** and writes ppq 480, stamps the target channel's MIDI channel, ignores `%tempo`, `%cc`, `%pitchbend`, and part mix, and never humanizes.
- `score render` writes a type-1 MIDI file with a conductor track and one track per part. `--velocity` is 0..=127 (default 96).
- One ScoreScript part maps to one channel in one pattern. Apply each part to a different pattern/channel pair when building a multi-part arrangement.

## Export the result

Render the whole timeline offline when the piece is ready (the GUI may stay open):

```bash
$CLI -p /path/project export --output /path/project/mix.wav
$CLI -p /path/project export --output /path/project/mix.mp3   # needs ffmpeg + libmp3lame
$CLI -p /path/project export --output /path/project/part.wav --start 4 --end 12
```

- WAV is native 16-bit stereo PCM (44.1 kHz default); MP3 is converted with the system `ffmpeg`.
- Length = `end - start + 2 s` release tail; default end is the timeline end. `loop_playback` does not loop the export.
- CLI `--output` is relative to the CLI's current working directory, not the project directory. Use an absolute path to write next to the project.
- Scheduling uses the project BPM and the arrangement: channel mute/solo, lane mute/solo, clip mute, clip windows, and articulation gates apply. Per-channel program/volume/pan are applied. A channel-9 part uses the GM drum kit. CC7 is ignored; other CCs pass through, including CC10, but channel pan is also applied.
- Output extension is normalized to the chosen format; a conflicting `--format` is `VALIDATION`. Report `ok`, `output`, `format`, `duration`, `frames`, `bytes`.

## Project versions

Only v2 `project.json` is accepted. A file whose `version` is missing or not 2 is rejected (`IO`, `"不支持的工程版本"`); there is no automatic migration. Convert old `tracks[].scenes[]` projects to channels/patterns/clips before using the CLI.

## Command cheat sheet

```text
mihray-cli [-p PATH] info
mihray-cli [-p PATH] schema

mihray-cli [-p PATH] channel add [--name NAME] [--midi-channel N] [--program N] [--volume F] [--pan F] [--muted BOOL] [--solo BOOL] [--articulation NAME]
mihray-cli [-p PATH] channel set --channel <SEL> [field flags...]
mihray-cli [-p PATH] channel delete --channel <SEL>

mihray-cli [-p PATH] pattern add [--name NAME] [--file PATH]
mihray-cli [-p PATH] pattern set --pattern <SEL> [--name NAME] [--file PATH]
mihray-cli [-p PATH] pattern delete --pattern <SEL>

mihray-cli [-p PATH] track add [--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>]
mihray-cli [-p PATH] track set --track <SEL> [--name NAME] [--muted BOOL] [--solo BOOL] [--linked-channel <SEL>|none]
mihray-cli [-p PATH] track delete --track <SEL>

mihray-cli [-p PATH] clip add --track <SEL> --pattern <SEL> [--start BEATS] [--length BEATS|auto] [--offset BEATS] [--muted BOOL]
mihray-cli [-p PATH] clip set --track <SEL> --clip <INDEX> [field flags...]
mihray-cli [-p PATH] clip delete --track <SEL> --clip <INDEX>

mihray-cli [-p PATH] notes get --pattern <SEL> [--channel <SEL>]
mihray-cli [-p PATH] notes set --pattern <SEL> [--channel <SEL>] (--notes <JSON>|--notes-file <PATH|->) [--ppq N]
mihray-cli [-p PATH] notes add --pattern <SEL> [--channel <SEL>] (--notes <JSON>|--notes-file <PATH|->) [--ppq N]
mihray-cli [-p PATH] notes transpose --pattern <SEL> [--channel <SEL>] --semitones <I32>
mihray-cli [-p PATH] notes clear --pattern <SEL> [--channel <SEL>]

mihray-cli [-p PATH] project set [--loop BOOL] [--soundfont PATH] [--bpm F] [--key NAME]

mihray-cli [-p PATH] export --output <PATH> [--format wav|mp3] [--start S] [--end S] [--sample-rate HZ]

mihray-cli score check  --input <PATH> [--lenient]
mihray-cli [-p PATH] score apply --input <PATH> --pattern <SEL> --channel <SEL> [--part NAME] [--lenient]
mihray-cli score render --input <PATH> --output <PATH> [--lenient] [--velocity N]
```

Defaults and constraints:

- `-p` / `--project` defaults to `$MIHRAY_PROJECT`, else `./project.json`. An existing directory or a path ending in `/` gets `/project.json` appended.
- `channel add`: default name is the smallest unique `Channel N`; MIDI channel is the smallest free slot; program 0, volume 0.8, pan 0.0, muted/solo false, articulation sustain. Max 16 channels; channel 9 accepts program 0..=8.
- `pattern add`: default name is the smallest unique `Pattern N`; without `--file` it creates `midi/patternNN.mid` with `_2`, `_3`, ... on collision. `--file` never overwrites an existing file and refuses a file already referenced.
- `track add`: default name is the smallest unique `Track N`; muted/solo false; no link unless `--linked-channel`.
- `clip add`: `start`/`offset` default 0; numeric length must be > 0; `auto`/omitted = natural end. Clip times are beats.
- `notes set/add`: exactly one of `--notes` and `--notes-file`. A missing pattern `.mid` is created with ppq 480. Existing PPQ is preserved unless `--ppq` is given.
- `--muted` / `--solo` / `--loop` / `--lenient`: `true/false/1/0/yes/no` (case-insensitive).
- Mutation commands include `"changed": true|false` (true only when file/project content actually changed). `notes transpose` includes `"clamped"`.

## Selectors

- `0`, `12` - 0-based index.
- `Piano` - exact name for a bare non-numeric token.
- `@2` - exact name `"2"`; **numeric names must use `@`**. `--channel 2` means index 2.
- `--clip` is always a 0-based index within its track.
- No match / out of range -> `NOT_FOUND` (exit 3). Ambiguous name -> `CONFLICT` (exit 6) with `details.matches`.

## Notes JSON

Notes are in **beats**, not seconds. Pass an array, or an object with a `notes` array:

```json
[
  {"key": 60, "velocity": 100, "start": 0, "length": 1.0, "channel": 0}
]
```

```json
{"notes": [{"key": 60, "velocity": 100, "start": 0, "length": 1.0, "channel": 0}]}
```

- `key` integer 0..=127
- `velocity` integer 1..=127
- `start` finite number >= 0, beats from the pattern start
- `length` finite number > 0, beats
- `channel` optional integer 0..=15; defaults to `--channel` when given, otherwise required

Unknown fields and trailing garbage are rejected. Read large payloads from a file or stdin:

```bash
$CLI -p "$DEMO" notes add --pattern Melody --channel Piano --notes-file /tmp/notes.json
printf '%s\n' '[{"key":72,"velocity":80,"start":0,"length":0.5}]' \
  | $CLI -p "$DEMO" notes add --pattern Melody --channel Piano --notes-file -
```

`notes get` returns sorted notes plus `bpm` (project), `file_bpm` (the file's own tempo), `ppq`, and `note_count`.

## Worked example - C-G-Am-F arpeggio over a melody

Expected: melody write returns `note_count` 4; arpeggio add returns `note_count` 20; `info` also reports 20. Run-verified.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-arpeggio
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" pattern add --name Melody
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Melody --start 0
$CLI -p "$DEMO" notes set --pattern Melody --channel Piano --notes '[{"key":60,"velocity":96,"start":0.0,"length":1.0},{"key":62,"velocity":96,"start":1.0,"length":0.5},{"key":64,"velocity":96,"start":1.5,"length":0.5},{"key":67,"velocity":96,"start":2.0,"length":1.0}]'

# C, G, Am, F: 2 beats per chord, 4 eighth notes each.
python3 - <<'PY' > /tmp/mihray-arp.json
import json
chords = [[60,64,67,72],[59,62,67,71],[60,64,69,72],[60,65,69,72]]
notes = []
for b, chord in enumerate(chords):
    for i, key in enumerate(chord):
        notes.append({"key": key, "velocity": 80, "start": b*2 + i*0.5, "length": 0.5})
print(json.dumps({"notes": notes}))
PY

$CLI -p "$DEMO" notes add --pattern Melody --channel Piano --notes-file /tmp/mihray-arp.json
$CLI -p "$DEMO" info
```

The arpeggio is 16 eighth notes (0.5 beat step and length). For sixteenths, use an eight-note pattern per chord with step and `length` 0.25; the arpeggio becomes 32 notes (36 total with the melody).

Run-verified values: the first `notes set` returns `"note_count":4`; the arpeggio `notes add` returns `"note_count":20`; `info` reports `"duration":4.0` and `"notes_by_channel":{"0":20}`.

## Exit codes and error handling

| Exit | Code | Action |
|---:|---|---|
| 0 | - | Success; parse stdout and check `"ok": true`. |
| 1 | `INTERNAL` | Unexpected failure; report it. |
| 2 | `USAGE` | Fix the command/options; run `--help` or `schema`. |
| 3 | `NOT_FOUND` | Missing project/pattern file, bad selector, or unknown score part; run `info` to see available indices/names. |
| 4 | `VALIDATION` | Fix the value, notes JSON, or ScoreScript; see `details.index`/`details.field`/`details.reason`/`details.errors`. |
| 5 | `IO` | File read/write/MIDI parse failure. |
| 5 | `LOCK_BUSY` | Another process holds `.mihray.lock`; retry after a short wait or raise `MIHRAY_LOCK_TIMEOUT_MS`. |
| 6 | `CONFLICT` | Duplicate name, duplicate MIDI channel, ambiguous selector, or file already referenced. |

On failure, stdout is empty and stderr is one JSON object:

```json
{"ok":false,"error":{"code":"VALIDATION","message":"...","details":{"index":0,"field":"key","reason":"must be in 0..=127"}}}
```

Branch on `error.code`, not on the message: `LOCK_BUSY` text may be localized. `MIHRAY_LOCK_TIMEOUT_MS` defaults to 5000 ms; invalid values fall back to 5000. `info` and `notes get` are lock-free; mutations hold the lock.

## Pitfalls

- **Beats, not seconds:** note `start`/`length` and clip `start`/`length`/`offset` are beats. `export --start/--end` and `info.duration` are seconds. `info.duration` uses the project BPM.
- **Project BPM is the only tempo:** use `project set --bpm`. `notes --bpm` is `USAGE`. Pattern MIDI tempo is metadata; `file_bpm` may differ slightly from `project.bpm` because MIDI stores microseconds, and playback ignores it.
- **Channel scoping is narrow:** `notes set --channel X` replaces only X and preserves other channels, including orphan channels. `notes set` without `--channel` replaces the whole pattern and requires explicit per-note channels.
- **Numeric names need `@`:** `--track 2` is the third track; `--track @2` is the track named `"2"`. Same for channels and patterns.
- **One step per call in live mode:** the human sees each call as one change and one undo step; rapid writes can coalesce into one 100 ms observation.
- **Check `"ok": true`:** a successful process exit still requires inspecting the JSON; `changed:false` means the content was already identical.
- **Undo is in-memory and editor-scoped:** `Ctrl+Z`/`Ctrl+Y` only work while the piano roll is open on that pattern and snapshot notes plus PPQ. Closing the editor/app loses history; changing the open pattern's `file` closes the editor instead of carrying history to another file. App-closed CLI edits cannot be undone from the GUI; capture `notes get` or a backup first.
- **Solo/mute:** any solo channel silences non-solo channels; any solo lane silences non-solo lanes. Preview audition in the GUI may ignore mute/solo. `track delete`, `pattern delete`, and `channel delete` are metadata-only for files.
- **Orphan notes:** deleting a channel leaves its notes in the `.mid`. They remain readable by `notes get` and are counted by `info.orphan_notes`, but they do not play.
- **Clips may overlap and share patterns:** there is no conflict resolution; each clip plays its own window. `pattern delete` removes referencing clips but keeps the file.
- **Concurrent edits:** the GUI reloads non-overlapping external `project.json` changes (for example, you add a clip while the human tweaks a volume). For notes, an unobserved external write wins over a human save and the human's edit becomes an undo step. Two writes to the exact same file still resolve last-writer-wins; avoid racing a human on the same pattern.
- **Drum channel:** the drum program restriction applies when a channel's `midi_channel` is 9 (GM channel 10). Its `program` must be 0..=8; there are at most 16 channels.
- **Score apply is destructive and narrow:** it replaces one channel in one pattern with one part, uses project BPM and ppq 480, ignores `%tempo`/`%cc`/`%pitchbend`/part mix, and never humanizes. Capture `notes get` first.
- **Do not hand-edit `.mid` while the GUI runs:** use the CLI so each change is a clean external step and undo stays coherent.
- **Hot reload is ~100 ms:** wait a frame or two after a CLI call before asserting the GUI has repainted.
- **Path ambiguity:** pre-create the project directory or pass an existing directory/trailing slash; a non-existent path without `/` is treated as the project file.
- **CLI export paths are cwd-relative:** pass an absolute `--output` to write next to the project.
- **The CLI never plays audio:** playback, preview, and SoundFont loading are GUI/FluidSynth concerns.

For the full command reference and exact project layout, read `AGENTS.md` in the repository root.
