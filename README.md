# mihray

A small FL Studio–style digital audio workstation written in Rust, with an
egui desktop GUI and a JSON-in/JSON-out CLI that agents and scripts can drive.

mihray keeps a project model close to the FL Studio arrangement workflow:
up to 16 **channels** (instruments), any number of **patterns** (named
multi-channel MIDI files), **tracks** (playlist lanes), and **clips** (a pattern
placed on a lane). Notes live in patterns and carry a raw MIDI channel, so one
pattern can hold several instruments at once and be reused by many clips.

The GUI plays audio and edits notes live. The CLI (`mihray-cli`) edits
`project.json` and the pattern `.mid` files directly and never opens an audio
device — it can also render the timeline offline to WAV/MP3.

## Features

- **Arrange** beat-based playlist lanes with draggable/trimmable clips,
  zoom/pan, and a linked-channel gutter.
- **Patterns** are real MIDI files; the GUI hot-reloads external edits every
  100 ms and mirrors them into an open piano roll.
- **Piano roll** with per-channel note coloring, draw/paint/select/delete/slice
  tools, velocity lane, ghosts, and a held right-click paint eraser.
- **App-wide undo/redo** across playlist moves, project settings, channel
  strips, and piano-roll note edits, ordered by one shared history clock.
- **Mixer**: per-channel program, volume, pan, mute/solo, and articulation
  (`sustain`, `staccato`, `spiccato`, `tenuto`, `marcato`).
- **Offline export** to WAV (native) or MP3 (via `ffmpeg`), honoring mute/solo,
  clip windows, and per-channel articulation.
- **ScoreScript v2** support: `check`, `apply`, and `render` a compact
  text notation using a pure-Rust parser/compiler.
- **Agent friendly**: a documented CLI grammar with stable JSON output and
  structured error codes.

## Requirements

- A Rust toolchain (edition 2021).
- **FluidSynth** development library and headers (`-lfluidsynth` is linked by
  the engine and the offline renderer). On Debian/Ubuntu:
  `sudo apt install libfluidsynth-dev`.
- A **SoundFont** (`.sf2`). The default is
  `/usr/share/soundfonts/FluidR3_GM.sf2`; `sudo apt install fluid-soundfont-gm`
  provides it.
- An audio backend for the GUI (ALSA/PipeWire/PulseAudio). The CLI does not
  need one.
- `ffmpeg` with `libmp3lame` only when exporting MP3.

## Build

```bash
cargo build --offline
cargo build --offline --bin mihray-cli
```

Binaries land in `target/debug/mihray` (GUI) and `target/debug/mihray-cli`.

## Run the GUI

```bash
./target/debug/mihray /path/to/project.json
```

The first positional argument is the project path (default `./project.json`).
If the file does not exist the GUI creates a default v2 project. Use
`MIHRAY_FONT=/path/to/font.ttf` to override the CJK font.

## Use the CLI

`mihray-cli` reads and writes project files directly, so it is safe to run
alongside the GUI (the GUI hot-reloads). Start with `--help` or `schema`.

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-demo
mkdir -p "$DEMO"

# Build a one-channel project from scratch.
$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" pattern add --name Verse
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Verse --start 0

# Notes are in beats; lengths and starts are numbers.
$CLI -p "$DEMO" notes set --pattern Verse --channel Piano \
  --notes '[{"key":60,"velocity":96,"start":0,"length":1},
            {"key":64,"velocity":96,"start":1,"length":1},
            {"key":67,"velocity":96,"start":2,"length":2}]'

$CLI -p "$DEMO" info
$CLI -p "$DEMO" export --output "$DEMO/mix.wav"
```

Common commands: `info`, `schema`, `channel add/set/delete`,
`pattern add/set/delete`, `track add/set/delete`, `clip add/set/delete`,
`notes get/set/add/transpose/clear`, `project set`, `export`, and
`score check/apply/render`. Every command prints one compact JSON object;
failures print a JSON error with a stable `code` (`USAGE`, `NOT_FOUND`,
`VALIDATION`, `IO`, `LOCK_BUSY`, `CONFLICT`).

### ScoreScript example

```bash
$CLI -p "$DEMO" score check  --input scores/examples/lydian_piano.v2.txt
$CLI -p "$DEMO" score apply  --pattern Verse --channel Piano \
  --input scores/examples/lydian_piano.v2.txt
$CLI score render --input scores/examples/lydian_piano.v2.txt --output out.mid
```

See [`docs/score.md`](docs/score.md) for the language and
[`scores/examples/`](scores/examples) for sample scores.

## Project format

A project is a `project.json` (v2 only) plus pattern `.mid` files:

```json
{
  "version": 2,
  "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
  "loop_playback": false,
  "bpm": 120.0,
  "key": "C",
  "channels": [
    { "id": 0, "name": "Piano", "midi_channel": 0, "program": 0,
      "volume": 0.8, "pan": 0.0, "muted": false, "solo": false,
      "articulation": "sustain" }
  ],
  "patterns": [
    { "id": 0, "name": "Verse", "file": "midi/pattern01.mid" }
  ],
  "tracks": [
    { "id": 0, "name": "Lane", "muted": false, "solo": false,
      "linked_channel": 0,
      "clips": [ { "pattern": 0, "start": 0.0, "length": null,
                   "offset": 0.0, "muted": false } ] }
  ]
}
```

`Project.bpm` is the single tempo authority for playback, export, the piano
roll, and timeline geometry. Clip and note `start`/`length`/`offset` are in
**beats**; `export --start/--end` and `info.duration` are in **seconds**.

## Repository layout

| Path | Purpose |
|---|---|
| `src/main.rs`, `src/ui/` | GUI shell, watcher, transport, playlist, mixer, piano roll, dialogs |
| `src/arrangement.rs` | Pure clip-window, audibility, and playback-schedule logic |
| `src/project.rs` | `project.json` model, load/save, locking, normalization |
| `src/midi.rs` | MIDI parse/write and beat conversion |
| `src/engine.rs` | Realtime FluidSynth playback |
| `src/render/` | Offline WAV/MP3 rendering |
| `src/score/` | Pure-Rust ScoreScript v2 parser, compiler, and applier |
| `src/bin/mihray-cli/` | The CLI |
| `tests/` | CLI integration tests and fixtures |
| `scripts/qa/` | Private nested-KWin GUI QA harness |
| `AGENTS.md` | Detailed CLI grammar, project format, and GUI invariants |

## Tests

```bash
cargo test --offline
```

The library and CLI are covered by unit and integration tests. The GUI QA
harness under `scripts/qa/` runs in a private nested KWin/XWayland session and
is optional. Do not run the GUI in headless CI without it.

## Status

Early-stage (v0.1.0), heavily shaped by the agent-driven composition workflow
described in [`AGENTS.md`](AGENTS.md) and the `mihray-compose` skill. The
project model is stable enough to script; the GUI is a working but evolving
FL-style arrangement shell.

## License

No license file is present yet. Treat the code as all-rights-reserved until a
license is added.
