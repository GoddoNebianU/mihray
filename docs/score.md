# ScoreScript v2

ScoreScript v2 is a line-oriented score language built for machine authoring:
one directive per line, explicit parts, Fraction-based timing, and strict
validation.

The implementation is a Rust port under `src/score/`: `parser/` produces a
frozen `Score`, `compiler.rs` emits MIDI from that model, `apply.rs` resolves one
part for the scene editor, `fraction.rs` provides exact rational time, and
`instruments.rs` / `pitch.rs` hold the GM, drum, pitch, and key tables. There is
no Python runtime dependency.

## mihray CLI integration

The CLI exposes three ScoreScript commands. Each reads a ScoreScript v2 text
file with `--input PATH`; `--lenient` is an optional bare flag that suppresses
overlap errors.

```bash
mihray-cli score check  --input score.v2.txt [--lenient]
mihray-cli score apply  --input score.v2.txt --track <SEL> --scene <SEL> [--part NAME] [--lenient]
mihray-cli score render --input score.v2.txt --output out.mid [--lenient] [--velocity N]
```

- `score check` parses and validates, then reports `bpm`, `key`, `ppq`,
  `time_signature`, `bars`, `total_ticks`, `parts`, `note_count`, and
  `warnings`. Parse failures are `VALIDATION` with `details.errors`; read
  failures are `IO`.
- `score apply` replaces one scene's notes in a mihray project. A single-part
  score is selected automatically; a multi-part score without `--part` is
  `VALIDATION` listing the available parts, and an unknown `--part` is
  `NOT_FOUND`. The applied notes are the part's tie-merged sounding spans with
  articulation gates applied, expressed in beats, at the project BPM and ppq
  480. `score apply` ignores `%tempo`, `%cc`, `%pitchbend`, and part mix, and
  never humanizes.
- `score render` writes a type-1 MIDI file with a conductor track plus one track
  per part. `--velocity` is the fallback velocity, an integer 0..127 (default
  96). Parse errors are `VALIDATION`; write errors are `IO`.

One ScoreScript part maps to one scene. The scene `.mid` stores the notes (and a
tempo stamp), while the project BPM remains the transport authority: mihray
never schedules from the score's `%score bpm` or `%tempo` map. Score durations
and note positions are in quarter-note beats, the same unit used by the piano
roll and the notes JSON. `score apply` writes ppq 480; `score render` keeps the
ScoreScript ppq of 480.

Golden parity fixtures live in `tests/fixtures/score/golden/*.json` and compare
both the frozen `score` and `resolvedNotes` against the Python reference. Error
fixtures live in `tests/fixtures/score/errors/`.

## `%score`

`%score` must be the first directive in the file. Missing, duplicate, or
non-first `%score` is a fatal error. Attribute order is free; keys are
lowercase and exact.

```text
%score bpm=96 ts=4/4 ppq=480 key=Am humanize=0.02,2 seed=7 pickup=1/2
```

| Attribute | Required | Default | Validation |
| --- | --- | --- | --- |
| `bpm` | yes | none | positive finite number |
| `ts` | no | `4/4` | `<n>/<d>`, numerator > 0, denominator a power of two |
| `ppq` | no | `480` | must be exactly `480`; any other value is an error |
| `key` | no | none | exact, case-sensitive key name from the shipped key-signature whitelist, for example `C`, `F#`, `Bb`, `Am`, `D#m` |
| `humanize` | no | `0,0` | `<timing>,<velocity>`; timing is a non-negative Fraction in beats, velocity is an integer `0..127` |
| `seed` | no | `0` | integer; seeds the humanize RNG |
| `pickup` | no | `0` | non-negative Fraction, shorter than the first bar capacity; becomes the capacity of bar 1 |

Unknown attributes and duplicate attributes are errors.

## `%part`

```text
%part keys program=acoustic_grand_piano channel=1 volume=0.8 pan=-0.1 reverb=0.25 vel=mf
%part kit channel=10 vel=mp
```

The part name must match `[A-Za-z_][A-Za-z0-9_]*`. Duplicate part names are
errors. Parts are emitted in declaration order after the conductor track.

| Attribute | Meaning |
| --- | --- |
| `program` | General MIDI program name or `gm1`..`gm128` (1-based). Bare integers are rejected. |
| `channel` | User channel `1..16`. Omitted means auto-assignment. |
| `volume` | `0..1`, emitted as CC7 |
| `pan` | `-1..1`, emitted as CC10 |
| `reverb` | `0..1`, emitted as CC91 |
| `vel` | default velocity `0..127` or a dynamic name |

Part type rules:

- A melodic part requires `program`.
- `channel=10` makes the part a drum part and forbids `program`.
- A part with neither `program` nor `channel` cannot be classified and is an
  error.
- User channel `N` maps to MIDI channel `N - 1`, except channel `10`, which maps
  to MIDI channel `9` (drums). Drum parts never emit `program_change`.
- Auto-assignment picks the lowest unused user channel from `1..16`, skipping
  channel `10`. Explicit channels are reserved for this search.
- Explicit duplicate channels are allowed. Parts that share a channel share
  MIDI program, controller, pitch-bend, and note state, so their notes must not
  overlap on the same pitch.
- Even non-overlapping, touching same-pitch spans across two parts that share a
  channel can be cut by players that merge tracks in declaration order. Keep
  shared-channel same-pitch events separated in time, or use separate channels.

Mix values become controllers with `round_half_up`:

```text
volume CC7  = round_half_up(volume * 127)          # 0..1 -> 0..127
pan    CC10 = round_half_up((pan + 1) / 2 * 127)   # -1 -> 0, 0 -> 64, +1 -> 127
reverb CC91 = round_half_up(reverb * 127)          # 0..1 -> 0..127
```

These implicit controllers are emitted at tick 0. An explicit `%cc` for the
same part, tick 0, and controller number replaces the implicit event, so there
is no duplicate controller message.

Dynamics are `ppp=16`, `pp=32`, `p=48`, `mp=64`, `mf=80`, `f=96`, `ff=112`,
`fff=127`. Numeric velocities are `0..127`.

## `%notes`

`%notes <part>` starts a raw body that continues until the next line whose
first non-whitespace character is `%`. Every token in the body has the form:

```text
head:duration[@velocity][!articulation][~]
```

The modifiers must appear in that order: `@` first, `!` second, `~` last.
Duplicates and out-of-order modifiers are errors. A rest cannot carry any
modifier.

### Heads

| Form | Examples | Notes |
| --- | --- | --- |
| scientific pitch | `C4`, `F#5`, `Bb3`, `C-1` | `C4` is MIDI 60. Octave range is `-1..9`; the resulting MIDI note must be `0..127`. |
| MIDI pitch | `m0`, `m60`, `m127` | Case-insensitive. Accepted by melodic and drum parts. |
| drum name | `kick`, `snare`, `closed_hat` | Drum parts only. Names are case-insensitive and normalized (lowercase, non-alphanumeric runs become `_`). |
| chord | `[C4,E4,G4]`, `[kick,snare]` | One or more members. Order is free. A duplicate MIDI number is an error naming both spellings. A rest is not allowed inside a chord. |
| rest | `r` | Advances time without sounding. Case-insensitive. |

Drum parts accept GM percussion names (canonical notes 35..81) plus aliases:
`kick`/`bass_drum` = 36, `snare` = 38, `clap` = 39, `closed_hat`/`hihat` = 42,
`pedal_hat` = 44, `open_hat` = 46, `crash` = 49, `ride` = 51. Drum parts do not
accept scientific pitch names such as `C4`.

### Durations

Durations are positive `fractions.Fraction` values in quarter-note beats,
independent of the time signature. `4` is four quarter notes; a `6/8` bar has
capacity `3`. Accepted forms include `1`, `0.5`, `1.5`, `3/2`, and `1/3`.
Durations must be greater than zero. No float arithmetic is used for musical
time.

### Velocity and articulation

`@` takes a numeric velocity `0..127` or a dynamic name (`ppp` through `fff`).
`!` takes one of:

| Articulation | Gate | Velocity bonus |
| --- | --- | --- |
| `staccato` | 1/2 of the written duration | 0 |
| `marcato` | 3/5 of the written duration | +30 |
| `tenuto` | whole written duration | 0 |
| `accent` | whole written duration | +20 |
| `legato` | whole written duration | 0 |

The gate decides how long the note sounds. The velocity bonus is added after
velocity precedence is resolved, then the result is clamped to `1..127`.
`legato` does not create an automatic tie and does not change the gate.

### Ties

A trailing `~` marks a cluster as continuing into the next cluster. The
continuation token still carries its own duration:

```text
C4:2~ C4:2
[C4,E4]:1~ [E4,C4]:3
```

Rules:

- The continuation pitch set must match the previous cluster's pitch set.
  Chord order does not matter.
- The continuation must start exactly where the previous cluster ends. No gap
  and no rest.
- Continuation tokens must not carry `@` or `!`.
- A continuation may itself end in `~`, forming a longer chain.
- Ties may cross `|` and `%notes` block boundaries.
- The first segment's velocity and articulation govern the whole merged note.
- A dangling tie or a mismatched, non-contiguous, or rest continuation is an
  error.

### Bars, pickup, and multiple blocks

`|` separates bars. One leading `|` and one trailing `|` are optional. An empty
bar in the middle is an error. Each bar's durations must sum exactly to that
bar's capacity; a bar cannot overfill or underfill.

Capacity is `numerator * 4 / denominator` quarter-note beats. A non-zero
`pickup=<beats>` gives bar 1 that capacity, and later bars use the active
meter. A non-zero pickup must be shorter than the base bar capacity. Use
`pickup=0` (the default) for no pickup bar.

Multiple `%notes <part>` blocks for the same part append to that part. The bar
cursor and any pending tie continue across blocks.

## `%def` and `$name`

```text
%def turn
C4:1 D4:1 E4:1 F4:1 |
%enddef

%notes piano
$turn |
$turn*2 |
```

Definitions are global and may be referenced before they are declared. A
definition body is a sequence of whole bars. `$name` or `$name*N` must occupy
an entire bar by itself; `N` must be at least 1. For example, `$turn C4:1`
is an error because the reference does not fill the bar alone. Definition
references cannot appear inside another definition. Expanded tokens report
errors at the use site, not at the definition site. Duplicate names, empty
definitions, a missing `%enddef`, or text after `%enddef` are errors.

## Timed maps

All timed maps use non-negative Fraction beat positions. Events are stably
sorted by `at` after parsing. Duplicate identities keep the first event and
report an error.

### `%timesig at=<beats> <n>/<d>`

```text
%timesig at=0 3/4
%timesig at=8 6/8
```

`at` must land exactly on an existing bar boundary; otherwise the error reports
the nearest boundaries. `at=0` replaces the `%score ts=` initial signature for
the whole timeline and also sets the score's initial signature. The bar grid is
built before notes are parsed, so meter changes affect bar capacities and
positions. Duplicate `at` values are errors. With a pickup, bar 1 uses the
pickup capacity and the first change must still land on a later bar boundary.

### `%tempo at=<beats> bpm=<number>`

```text
%tempo at=0 bpm=92
%tempo at=32 bpm=96
```

`bpm` must be positive and finite. `at=0` overrides the `%score bpm=` default
tempo event. Duplicate `at` values are errors.

### `%marker at=<beats> "<text>"`

```text
%marker at=0 "intro"
%marker at=16 "a # b"
```

The text must be double-quoted. Quotes have no escape sequences, and `#` inside
quotes is literal text. The duplicate identity is `(at, text)`, so two different
texts at the same tick are allowed and keep declaration order. Markers are
sorted by `at`, then declaration order.

### `%cc <part> at=<beats> cc=<number|name> value=<0..127>`

```text
%cc keys at=0 cc=volume value=100
%cc keys at=32 cc=expression value=96
%cc keys at=64 cc=64 value=127
```

Controller names are `volume=7`, `pan=10`, `expression=11`, `sustain=64`,
`reverb=91`. Numeric controllers are `0..127`. The duplicate identity is
`(part, at, cc)`; different controllers at the same tick are allowed. Events
are sorted by `at`.

### `%pitchbend <part> at=<beats> value=<-8192..8191>`

```text
%pitchbend lead at=56 value=-2048
%pitchbend lead at=60 value=2048
%pitchbend lead at=63 value=0
```

The value range is `-8192..8191`. The duplicate identity is `(part, at)`.
Events are sorted by `at`.

## Comments and quoting

`#` starts a comment only at line start or when preceded by whitespace, and
never inside a double-quoted string. This keeps `F#5` safe as a pitch. Put a
space before `#` when you mean a comment:

Examples: `C4:1 D4:1 # this is a comment`, `%marker at=0 "a # b" # the
quoted hash is preserved`, and `F#5:1` where the `#` is part of the pitch.

Double quotes group whitespace inside one token and have no escapes. An
unterminated quote is a fatal error. Directive names and attribute keys are
lowercase and exact. Pitch letters are uppercase. Program, drum, controller,
dynamic, and key names have the casing rules described above. Attribute order
within a directive is free, but `key=value` must be one whitespace-delimited
token, so do not put spaces around `=`.

## MIDI emission

`render_score_midi` / `write_score_midi` emit a type-1 MIDI file with
`ticks_per_beat = ppq = 480`.

Track layout:

- Track 0 is the conductor track, named `conductor`.
- One track per part follows, in declaration order, named after the part.

Conductor events, in priority order at a shared tick:

1. `track_name`
2. `time_signature`
3. `key_signature` (only when `key=` is set)
4. `set_tempo`
5. `marker`

A default time signature is inserted at tick 0 when no `%timesig at=0` exists.
A default tempo is inserted at tick 0 when no `%tempo at=0` exists.

Part events at a shared tick are ordered as:

1. channel events: `program_change`, then control changes, then `pitchwheel`
2. `note_off`
3. `note_on`

Thus program, CC, and pitch-bend messages land before note-offs, and note-offs
land before note-ons at the same tick. Program changes are emitted only for
melodic parts; drum parts never emit one.

Velocity precedence is:

```text
note @velocity  >  %part vel=  >  --velocity (default 96)
```

The articulation velocity bonus is added last, then the result is clamped to
`1..127`. A resolved velocity of 0 becomes 1.

Every track, including the conductor, receives `end_of_track` padded to the
same `total_ticks`. That total is the maximum of the last bar end, last note
end, last CC or pitch-bend position, and last tempo, time-signature, or marker
position.

### Humanization

Humanization is active when either `humanize` component is non-zero. The Rust
port uses an in-tree deterministic SplitMix64 PRNG rather than Python's
`random.Random(seed)`.

- Timing is drawn once per `(part, onset tick)` group, so chord members and
  other simultaneous notes stay aligned.
- The timing range is `humanize_timing` beats in both directions, converted to
  ticks by rounding half up.
- A note's start is clamped to tick 0. Its sounding length is preserved, so
  `note_off = jittered_on + sounding_length`.
- Velocity jitter is drawn once per note in stable order and clamped to
  `1..127`.
- After jitter, any newly overlapping spans are repaired: the earlier span is
  shortened to the later onset. If onsets become equal, the earlier span is
  dropped.

The same seed always produces the same MIDI bytes within an implementation, but
humanized bytes differ between the Rust port and the Python reference. The
default seed is 0.

### Overlap handling

Overlap is checked per `(MIDI channel, MIDI pitch)` using half-open spans.
Touching spans are allowed.

- By default any overlap is rejected, including two notes that start at the
  same tick on the same channel and pitch.
- `--lenient` suppresses the parser's overlap error and shortens the earlier
  span at the later onset during rendering.
- Same-onset collisions are still rejected by the renderer before
  humanization. Humanization then repairs any residual collisions it creates by
  truncating or dropping the earlier span.

## Limitations

- `ppq` is fixed at 480.
- Parts always start at bar 1. There are no part start offsets; use leading
  rests for late entrances.
- There is no automatic swing. Write swung rhythms explicitly with Fraction
  durations.
- Parts that share an explicit channel share MIDI state. The renderer does not
  isolate their program, CC, pitch-bend, or note state.
- Note pitches are discrete MIDI notes. There are no microtonal note pitches.
- CC values are discrete `0..127` events. There are no ramps or interpolation.
- There are no grace notes, ornaments, or automatic legato realization.
- `%timesig` changes must land on bar boundaries.
- Pan is a part-level CC10 value. There is no per-note pan.

## Complete valid example

The following file parses and renders as written. It has a one-beat pickup, a
one-bar definition, a tie, a meter change on a bar boundary, tempo and marker
maps, a sustain CC, and a pitch bend.

```text
%score bpm=96 ts=4/4 key=Am humanize=0,0 seed=1 pickup=1

# A one-beat pickup bar, then full bars.
%part piano program=acoustic_grand_piano channel=1 volume=0.8 pan=-0.2 reverb=0.2 vel=mf
%part bass program=electric_bass_finger channel=2 vel=p
%part kit channel=10 vel=mp

%def turn
C4:1 D4:1 E4:1 F4:1 |
%enddef

%timesig at=5 3/4
%tempo at=5 bpm=104
%marker at=1 "verse"
%marker at=5 "chorus"
%cc piano at=2 cc=sustain value=127
%pitchbend piano at=3 value=2048

%notes piano
C4:1 |
$turn |
G4:1~ G4:1 G4:1 |

%notes bass
r:1 |
A2:2 E3:2 |
A2:1 E3:1 A2:1 |

%notes kit
r:1 |
kick:1 closed_hat:1 snare:1 closed_hat:1 |
kick:1 snare:1 closed_hat:1 |
```

Validate and render it with:

```bash
mihray-cli score check --input example.v2.txt
mihray-cli score render --input example.v2.txt --output /tmp/example.mid
```

## Invalid example

This file is invalid. The bar sums to 3 beats, but `4/4` requires 4. The parser
reports the bar number, actual sum, and capacity.

```text
%score bpm=120
%part piano program=violin channel=1
%notes piano
C4:3 |
```
