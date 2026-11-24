---
name: mihray-compose
description: >-
  Compose in mihray via mihray-cli: use when asked to compose in mihray, add
  an arpeggio/chords/melody to mihray, write MIDI notes to mihray, arrange a
  track in mihray DAW, export WAV/MP3 from mihray, or do agent compose DAW
  work. Includes the build, the live piano-roll loop with Ctrl+Z safety, batch
  composition while the app is closed, offline export, selectors, notes JSON,
  exit codes, and pitfalls.
---

# Compose in mihray

`mihray-cli` is the agent interface to the mihray DAW. It edits `project.json` and per-scene `.mid` files directly, prints one JSON object per call, and never plays audio. The GUI watches files every 100 ms, so while it is open your CLI writes appear in the piano roll and become in-app undo steps.

Use the CLI for all note and arrangement work. Do not edit `.mid` files by hand while the GUI is running, and do not modify the repo's source as part of composition.

## Quick start

From the mihray repository root:

```bash
cargo build --offline --bin mihray-cli
CLI=./target/debug/mihray-cli
$CLI -p /path/to/project.json info
```

`info` is read-only and lock-free. It returns `"ok":true` with `"exists":false` if the project is missing.

To start a new project, pre-create the directory (a non-existent `-p` path without a trailing slash is treated as a project *file*), then add a track:

```bash
mkdir -p /tmp/my-song
$CLI -p /tmp/my-song track add --name Piano --program 0
$CLI -p /tmp/my-song scene add --track Piano --name Verse
```

`track add` and `project set` can create `project.json`. `notes *`, `scene add/set`, and `track set` need an existing project and a matching track/scene.

## Choose the loop

### Live loop (human is watching the piano roll)

1. The human opens the GUI on the project and opens the piano roll on the exact track/scene (for example `Piano / Melody`).
2. Run **one** CLI mutation per step and check `"ok": true`.
3. The watcher applies the new `.mid` within ~100 ms. No restart or import is needed.
4. Each detected external note change becomes one undo snapshot. If a step is wrong, tell the human to press `Ctrl+Z` in the piano roll: it restores the previous notes and the scene's bpm/ppq, then writes them back to the `.mid`. `Ctrl+Y` or `Ctrl+Shift+Z` redoes.
5. One CLI call per step gives the human one visible change and one undo step. Do not batch unrelated edits when they are watching. Writes landing inside the same 100 ms poll can coalesce.

### Batch loop (app is closed)

1. Build the whole arrangement with the CLI.
2. Verify with `info` and `notes get`; check `"ok": true` and the expected `note_count`.
3. Open the GUI on the finished project. MIDI files are loaded at startup; there is no import step.
4. There is **no app-side undo** for app-closed edits. Before `notes set`, `notes clear`, `notes transpose`, or a project overwrite, capture `notes get` JSON or copy the `.mid`.

## Export the result

Render the whole timeline offline when the piece is ready (the GUI may stay open):

```bash
mihray-cli -p /path/project export --output mix.wav
mihray-cli -p /path/project export --output mix.mp3          # needs ffmpeg + libmp3lame
mihray-cli -p /path/project export --output part.wav --start 4 --end 12
```

- WAV is native 16-bit stereo PCM (44.1 kHz default); MP3 is converted with the system `ffmpeg`.
- Length = `end - start + 2 s` release tail; default end is the timeline end. `loop_playback` does not loop the export.
- Programs, volumes, mutes and overlapping scenes are applied. The export reads a consistent snapshot under the project lock and never opens an audio device, so it is safe while the GUI is open.
- Output extension is normalized to the chosen format; a conflicting `--format` is `VALIDATION`. Report `ok`, `output`, `format`, `duration`, `frames`, `bytes`.
- GUI equivalent: the SoundFont row's `Export:` path + WAV/MP3 selector + `Export` button (background thread; status shows progress/result).

## Command cheat sheet

```text
mihray-cli [-p PATH] info
mihray-cli [-p PATH] schema

mihray-cli [-p PATH] notes get --track <SEL> --scene <SEL>
mihray-cli [-p PATH] notes set --track <SEL> --scene <SEL> (--notes <JSON>|--notes-file <PATH|->) [--bpm F] [--ppq N]
mihray-cli [-p PATH] notes add --track <SEL> --scene <SEL> (--notes <JSON>|--notes-file <PATH|->) [--bpm F] [--ppq N]
mihray-cli [-p PATH] notes transpose --track <SEL> --scene <SEL> --semitones <I32>
mihray-cli [-p PATH] notes clear --track <SEL> --scene <SEL>

mihray-cli [-p PATH] scene add --track <SEL> [--name NAME] [--file PATH] [--start SECONDS]
mihray-cli [-p PATH] scene set --track <SEL> --scene <SEL> [--name NAME] [--file PATH] [--start SECONDS]

mihray-cli [-p PATH] track add [--name NAME] [--program N] [--volume F] [--muted BOOL]
mihray-cli [-p PATH] track set --track <SEL> [--name NAME] [--program N] [--volume F] [--muted BOOL]

mihray-cli [-p PATH] project set [--loop BOOL] [--soundfont PATH]

mihray-cli [-p PATH] export --output <PATH> [--format wav|mp3] [--start S] [--end S] [--sample-rate HZ]
```

Defaults and constraints:

- `-p` / `--project` defaults to `$MIHRAY_PROJECT`, else `./project.json`. An existing directory or a path ending in `/` gets `/project.json` appended.
- `notes set/add`: exactly one of `--notes` and `--notes-file`. A missing scene `.mid` is created with bpm 120 / ppq 480. Existing bpm/ppq are preserved unless overridden. `--bpm` finite > 0; `--ppq` integer 1..=32767.
- `scene add`: default name is the smallest unique `Scene N`; default file is a unique `midi/trackNN_sceneNN.mid`; `--start` is **seconds** and defaults to 0.0. Missing files are created empty; existing files are never overwritten.
- `track add`: max 16 tracks. Defaults: smallest unique `Track N`, program 0, volume 0.8, muted false. At track index 9 (GM drums), program must be 0..=8.
- `track set`: volume 0.0..=1.0; program 0..=127 except index 9 uses 0..=8; names are unique project-wide.
- `--muted` / `--loop`: `true/false/1/0/yes/no` (case-insensitive).
- Mutation commands include `"changed": true|false`. `notes transpose` includes `"clamped"`.

## Selectors

- `0`, `12` — 0-based index.
- `Piano` — exact name for a bare non-numeric token.
- `@2` — exact name `"2"`; **numeric names must use `@`**. `--track 2` means index 2.
- No match / out of range → `NOT_FOUND` (exit 3). Ambiguous name → `CONFLICT` (exit 6) with `details.matches`.

## Notes JSON

Notes are in **beats**, not seconds. Pass an array, or an object with a `notes` array:

```json
[
  {"key": 60, "velocity": 100, "start": 0, "length": 1.0}
]
```

```json
{"notes": [{"key": 60, "velocity": 100, "start": 0, "length": 1.0}]}
```

- `key` integer 0..=127
- `velocity` integer 1..=127
- `start` finite number >= 0, beats from scene start
- `length` finite number > 0, beats

Unknown fields and trailing garbage are rejected. Read large payloads from a file or stdin:

```bash
$CLI -p "$DEMO" notes add --track Piano --scene Melody --notes-file /tmp/notes.json
printf '%s\n' '[{"key":72,"velocity":80,"start":0,"length":0.5}]' \
  | $CLI -p "$DEMO" notes add --track Piano --scene Melody --notes-file -
```

`notes set` replaces; `notes add` appends then sorts by `(start, key, length)`; `notes clear` writes an empty list. `notes get` returns sorted notes plus `bpm`, `ppq`, and `note_count`.

## Worked example — C–G–Am–F arpeggio over a melody

Expected: melody write returns `note_count` 4; arpeggio add returns `note_count` 20; `info` also reports 20.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-arpeggio
rm -rf "$DEMO"
mkdir -p "$DEMO"

$CLI -p "$DEMO" track add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" scene add --track Piano --name Melody
$CLI -p "$DEMO" notes set --track Piano --scene Melody --notes '[{"key":60,"velocity":96,"start":0.0,"length":1.0},{"key":62,"velocity":96,"start":1.0,"length":0.5},{"key":64,"velocity":96,"start":1.5,"length":0.5},{"key":67,"velocity":96,"start":2.0,"length":1.0}]'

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

$CLI -p "$DEMO" notes add --track Piano --scene Melody --notes-file /tmp/mihray-arp.json
$CLI -p "$DEMO" info
```

The arpeggio is 16 eighth notes (0.5 beat step and length). For sixteenths, use an eight-note pattern per chord with step and `length` 0.25; the arpeggio becomes 32 notes (36 total with the melody).

## Exit codes and error handling

| Exit | Code | Action |
|---:|---|---|
| 0 | — | Success; parse stdout and check `"ok": true`. |
| 1 | `INTERNAL` | Unexpected failure; report it. |
| 2 | `USAGE` | Fix the command/options; run `--help` or `schema`. |
| 3 | `NOT_FOUND` | Missing project/scene file or bad selector; run `info` to see available indices/names. |
| 4 | `VALIDATION` | Fix the value/notes JSON; see `details.index`/`details.field`/`details.reason`. |
| 5 | `IO` | File read/write/MIDI parse failure. |
| 5 | `LOCK_BUSY` | Another process holds `.mihray.lock`; retry after a short wait or raise `MIHRAY_LOCK_TIMEOUT_MS`. |
| 6 | `CONFLICT` | Duplicate name, ambiguous selector, or file already referenced; choose a unique name/file. |

On failure, stdout is empty and stderr is one JSON object:

```json
{"ok":false,"error":{"code":"VALIDATION","message":"...","details":{"index":0,"field":"key","reason":"must be in 0..=127"}}}
```

Branch on `error.code`, not on the message: `LOCK_BUSY` text may be localized. `MIHRAY_LOCK_TIMEOUT_MS` defaults to 5000 ms; invalid values fall back to 5000. `info` and `notes get` are lock-free; mutations hold the lock.

## Pitfalls

- **Beats, not seconds:** note `start`/`length` are beats. `scene add --start` and `info.duration` are seconds.
- **Numeric names need `@`:** `--track 2` is the third track; `--track @2` is the track named `"2"`. Same for scenes.
- **One step per call in live mode:** the human sees each call as one change and one undo step; rapid writes can coalesce into one 100 ms observation.
- **Check `"ok": true`:** a successful process exit still requires inspecting the JSON; `changed:false` means the content was already identical.
- **Undo is in-memory and editor-scoped:** `Ctrl+Z`/`Ctrl+Y` only work while the piano roll is open on that scene and snapshot notes plus bpm/ppq. Closing the editor/app loses history; changing the open scene's `file` closes the editor instead of carrying history to another file. App-closed CLI edits cannot be undone from the GUI; capture `notes get` or a backup first.
- **Concurrent edits:** the GUI three-way merges non-overlapping `project.json` edits (e.g. you add a scene while the human tweaks a volume). A true structural conflict keeps the external version and shows an error. For notes, an unobserved external write wins over a human save and the human's edit becomes an undo step. Two writes to the exact same file still resolve last-writer-wins at the file level — avoid racing a human on the same scene.
- **Drum channel:** track index 9 is GM channel 10. Its `program` must be 0..=8; there are at most 16 tracks.
- **Tempo is preserved but MIDI-quantized:** omit `--bpm`/`--ppq` to keep the scene tempo. Writing `--bpm 90` returns 90.0 immediately, but a later `notes get` may show `89.999955...` because tempo is stored as integer microseconds.
- **Do not hand-edit `.mid` while the GUI runs:** use the CLI so each change is a clean external step and undo stays coherent.
- **Hot reload is ~100 ms:** wait a frame or two after a CLI call before asserting the GUI has repainted.
- **Path ambiguity:** pre-create the project directory or pass an existing directory/trailing slash; a non-existent path without `/` is treated as the project file.
- **The CLI never plays audio:** playback and SoundFont loading are GUI/FluidSynth concerns.

For the full command reference and exact project layout, read `AGENTS.md` in the repository root.
