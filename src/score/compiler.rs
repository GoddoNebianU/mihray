//! Emit a [`Score`] as a type-1 MIDI file.
//!
//! The emitter consumes the frozen score model and produces a conductor track
//! followed by one track per declared part.  Humanization uses a small in-tree
//! deterministic PRNG (SplitMix64) rather than Python's `random.Random`, so
//! bytes are reproducible for a given seed but do not match Python byte for
//! byte.  Timing, gate, velocity precedence and overlap repair are identical.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use midly::{
    num::{u15, u24, u28, u4, u7},
    Format, Header, MetaMessage, MidiMessage, PitchBend, Smf, Timing,
    TrackEvent, TrackEventKind,
};

use super::fraction::Fraction;
use super::model::{
    beats_to_tick, merge_tie_chains, overlap_errors, round_half_up,
    truncate_spans, Art, MarkerEvent, Part, Pos, Score, ScoreError, Span,
    TempoEvent, TieChain, TimeSigEvent, DEFAULT_VELOCITY,
};

const MAX_DELTA: i64 = 0x0FFF_FFFF;
const CC_VOLUME: u8 = 7;
const CC_PAN: u8 = 10;
const CC_REVERB: u8 = 91;

const PRIORITY_TRACK_NAME: i32 = -1;
const PRIORITY_CHANNEL_EVENT: i32 = 0;
const PRIORITY_NOTE_OFF: i32 = 1;
const PRIORITY_NOTE_ON: i32 = 2;

const META_TIME_SIGNATURE: i32 = 0;
const META_KEY_SIGNATURE: i32 = 1;
const META_TEMPO: i32 = 2;
const META_MARKER: i32 = 3;

/// Metadata of the tie chain that produced one span.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) struct ChainMeta {
    pub start: Fraction,
    pub duration: Fraction,
    pub velocity: i32,
    pub articulation: Art,
    pub musical_end_tick: i64,
    pub tied: bool,
    pub member_count: usize,
    pub pos: Pos,
    pub source: String,
}

/// Flat span list plus the per-sequence velocity/part/chain lookups.
pub(crate) struct SpanBuild {
    pub spans: Vec<Span>,
    pub velocities: BTreeMap<i64, i32>,
    pub part_by_seq: BTreeMap<i64, usize>,
    #[allow(dead_code)]
    pub chain_by_seq: BTreeMap<i64, ChainMeta>,
}

fn clamp_velocity(value: i32) -> i32 {
    value.clamp(1, 127)
}

fn chain_velocity(chain: &TieChain, part: &Part, default_velocity: i32) -> i32 {
    let base = chain
        .velocity
        .or(part.default_velocity)
        .unwrap_or(default_velocity);
    clamp_velocity(base + chain.articulation.velocity_bonus())
}

fn gate_ticks(chain: &TieChain) -> (i64, i64) {
    let on = beats_to_tick(&chain.start);
    let musical_end = beats_to_tick(&(chain.start + chain.total_duration));
    let gated = Fraction::integer(i128::from(musical_end - on))
        * chain.articulation.gate();
    let sounding = round_half_up(&gated).max(1);
    (on, on + sounding)
}

/// Turn every part's clusters into tick spans without mutating `score`.
pub(crate) fn build_spans(
    score: &Score,
    default_velocity: i32,
) -> Result<SpanBuild, ScoreError> {
    let mut spans = Vec::new();
    let mut velocities = BTreeMap::new();
    let mut part_by_seq = BTreeMap::new();
    let mut chain_by_seq = BTreeMap::new();
    let mut seq = 0i64;

    for (part_index, part) in score.parts.iter().enumerate() {
        let channel = part.midi_channel();
        for chain in merge_tie_chains(&part.clusters)? {
            let (on, end) = gate_ticks(&chain);
            let velocity = chain_velocity(&chain, part, default_velocity);
            let musical_end_tick =
                beats_to_tick(&(chain.start + chain.total_duration));
            let meta = ChainMeta {
                start: chain.start,
                duration: chain.total_duration,
                velocity,
                articulation: chain.articulation,
                musical_end_tick,
                tied: chain.members.len() > 1,
                member_count: chain.members.len(),
                pos: chain.members[0].pos,
                source: chain.members[0].source.clone(),
            };
            for pitch in &chain.pitches {
                spans.push(Span {
                    start: on,
                    end,
                    pitch: *pitch,
                    channel,
                    pos: chain.members[0].pos,
                    part: part.name.clone(),
                    seq,
                });
                velocities.insert(seq, velocity);
                part_by_seq.insert(seq, part_index);
                chain_by_seq.insert(seq, meta.clone());
                seq += 1;
            }
        }
    }

    Ok(SpanBuild {
        spans,
        velocities,
        part_by_seq,
        chain_by_seq,
    })
}

/// Detect or repair overlaps, then optionally humanize.
pub(crate) fn resolve_spans(
    spans: Vec<Span>,
    velocities: BTreeMap<i64, i32>,
    score: &Score,
    lenient: bool,
) -> Result<(Vec<Span>, BTreeMap<i64, i32>), ScoreError> {
    let humanize_active =
        score.humanize_timing.is_positive() || score.humanize_velocity > 0;
    let mut spans = spans;
    let mut velocities = velocities;

    if !lenient {
        let errors = overlap_errors(&spans);
        if !errors.is_empty() {
            return Err(ScoreError::new(errors));
        }
    } else {
        let (kept, errors) = truncate_spans(&spans, false);
        if !errors.is_empty() {
            return Err(ScoreError::new(errors));
        }
        spans = kept;
    }

    if humanize_active {
        let (humanized, humanized_velocities) =
            humanize(&spans, &velocities, score)?;
        spans = humanized;
        velocities = humanized_velocities;
    }
    Ok((spans, velocities))
}

/// Deterministic SplitMix64 PRNG.  Diverges from Python's MT19937 on purpose.
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: i64) -> Self {
        Rng {
            state: (seed as u64) ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Inclusive uniform integer in `low..=high`.
    fn randint(&mut self, low: i64, high: i64) -> i64 {
        if high <= low {
            return low;
        }
        let span = (i128::from(high) - i128::from(low) + 1) as u128;
        let value = u128::from(self.next_u64()) % span;
        (i128::from(low) + value as i128) as i64
    }
}

fn humanize(
    spans: &[Span],
    velocities: &BTreeMap<i64, i32>,
    score: &Score,
) -> Result<(Vec<Span>, BTreeMap<i64, i32>), ScoreError> {
    let mut rng = Rng::new(score.seed);
    let max_time_ticks = beats_to_tick(&score.humanize_timing);
    let velocity_range = score.humanize_velocity;

    let mut groups: BTreeMap<(String, i64), ()> = BTreeMap::new();
    for span in spans {
        groups.insert((span.part.clone(), span.start), ());
    }
    let mut timing_jitter: BTreeMap<(String, i64), i64> = BTreeMap::new();
    for key in groups.keys() {
        let jitter = if max_time_ticks == 0 {
            0
        } else {
            rng.randint(-max_time_ticks, max_time_ticks)
        };
        timing_jitter.insert(key.clone(), jitter);
    }

    let mut humanized = Vec::with_capacity(spans.len());
    for span in spans {
        let jitter = *timing_jitter
            .get(&(span.part.clone(), span.start))
            .unwrap_or(&0);
        let new_start = (span.start + jitter).max(0);
        let length = (span.end - span.start).max(1);
        let mut copy = span.clone();
        copy.start = new_start;
        copy.end = new_start + length;
        humanized.push(copy);
    }

    let mut new_velocities = velocities.clone();
    if velocity_range > 0 {
        let mut ordered: Vec<&Span> = humanized.iter().collect();
        ordered.sort_by_key(|span| (span.start, span.seq));
        for span in ordered {
            let jitter = rng.randint(
                -i64::from(velocity_range),
                i64::from(velocity_range),
            );
            let base = velocities
                .get(&span.seq)
                .copied()
                .unwrap_or(DEFAULT_VELOCITY);
            new_velocities.insert(
                span.seq,
                clamp_velocity(base + jitter as i32),
            );
        }
    }

    let (kept, errors) = truncate_spans(&humanized, true);
    if !errors.is_empty() {
        return Err(ScoreError::new(errors));
    }
    Ok((kept, new_velocities))
}

#[derive(Clone, Debug)]
enum AbsMeta {
    TrackName(String),
    TimeSignature(i32, i32),
    KeySignature(i8, bool),
    Tempo(u32),
    Marker(String),
}

#[derive(Clone, Debug)]
enum AbsKind {
    Meta(AbsMeta),
    Program {
        channel: u8,
        program: u8,
    },
    Control {
        channel: u8,
        controller: u8,
        value: u8,
    },
    Bend {
        channel: u8,
        value: i16,
    },
    NoteOff {
        channel: u8,
        key: u8,
    },
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
}

#[derive(Clone, Debug)]
struct AbsEvent {
    tick: i64,
    priority: i32,
    sub: i64,
    seq: i64,
    kind: AbsKind,
}

fn add(
    events: &mut Vec<AbsEvent>,
    tick: i64,
    priority: i32,
    sub: i64,
    kind: AbsKind,
) {
    let seq = events.len() as i64;
    events.push(AbsEvent {
        tick,
        priority,
        sub,
        seq,
        kind,
    });
}

fn bpm_to_tempo(bpm: f64) -> u32 {
    let tempo = if bpm.is_finite() && bpm > 0.0 {
        60_000_000.0 / bpm
    } else {
        500_000.0
    };
    tempo.round().clamp(1.0, 0x00FF_FFFF as f64) as u32
}

fn log2_denominator(denominator: i32) -> u8 {
    if denominator > 0 {
        denominator.trailing_zeros() as u8
    } else {
        0
    }
}

fn key_signature(name: &str) -> Option<(i8, bool)> {
    let signature = match name {
        "Cb" => (-7, false),
        "Gb" => (-6, false),
        "Db" => (-5, false),
        "Ab" => (-4, false),
        "Eb" => (-3, false),
        "Bb" => (-2, false),
        "F" => (-1, false),
        "C" => (0, false),
        "G" => (1, false),
        "D" => (2, false),
        "A" => (3, false),
        "E" => (4, false),
        "B" => (5, false),
        "F#" => (6, false),
        "C#" => (7, false),
        "Abm" => (-7, true),
        "Ebm" => (-6, true),
        "Bbm" => (-5, true),
        "Fm" => (-4, true),
        "Cm" => (-3, true),
        "Gm" => (-2, true),
        "Dm" => (-1, true),
        "Am" => (0, true),
        "Em" => (1, true),
        "Bm" => (2, true),
        "F#m" => (3, true),
        "C#m" => (4, true),
        "G#m" => (5, true),
        "D#m" => (6, true),
        "A#m" => (7, true),
        _ => return None,
    };
    Some(signature)
}

fn conductor_events(score: &Score) -> Vec<AbsEvent> {
    let mut events = Vec::new();
    add(
        &mut events,
        0,
        PRIORITY_TRACK_NAME,
        0,
        AbsKind::Meta(AbsMeta::TrackName("conductor".to_string())),
    );

    let mut timesigs = score.timesig.clone();
    if !timesigs.iter().any(|event| event.at.is_zero()) {
        timesigs.insert(
            0,
            TimeSigEvent {
                at: Fraction::ZERO,
                numerator: score.time_signature.0,
                denominator: score.time_signature.1,
                pos: Pos::new(1, 1),
            },
        );
    }
    timesigs.sort_by_key(|event| event.at);
    for event in &timesigs {
        add(
            &mut events,
            beats_to_tick(&event.at),
            META_TIME_SIGNATURE,
            0,
            AbsKind::Meta(AbsMeta::TimeSignature(
                event.numerator,
                event.denominator,
            )),
        );
    }

    if let Some((sharps, minor)) = score.key.as_deref().and_then(key_signature) {
        add(
            &mut events,
            0,
            META_KEY_SIGNATURE,
            0,
            AbsKind::Meta(AbsMeta::KeySignature(sharps, minor)),
        );
    }

    let mut tempo = score.tempo.clone();
    if !tempo.iter().any(|event| event.at.is_zero()) {
        tempo.insert(
            0,
            TempoEvent {
                at: Fraction::ZERO,
                bpm: score.bpm,
                pos: Pos::new(1, 1),
            },
        );
    }
    tempo.sort_by_key(|event| event.at);
    for event in &tempo {
        add(
            &mut events,
            beats_to_tick(&event.at),
            META_TEMPO,
            0,
            AbsKind::Meta(AbsMeta::Tempo(bpm_to_tempo(event.bpm))),
        );
    }

    let mut markers: Vec<(usize, &MarkerEvent)> =
        score.markers.iter().enumerate().collect();
    markers.sort_by(|left, right| {
        left.1.at.cmp(&right.1.at).then(left.0.cmp(&right.0))
    });
    for (_, marker) in markers {
        add(
            &mut events,
            beats_to_tick(&marker.at),
            META_MARKER,
            0,
            AbsKind::Meta(AbsMeta::Marker(marker.text.clone())),
        );
    }

    events
}

fn part_events(
    part: &Part,
    spans: &[Span],
    velocities: &BTreeMap<i64, i32>,
) -> Vec<AbsEvent> {
    let mut events = Vec::new();
    let channel = part.midi_channel().clamp(0, 15) as u8;

    add(
        &mut events,
        0,
        PRIORITY_TRACK_NAME,
        0,
        AbsKind::Meta(AbsMeta::TrackName(part.name.clone())),
    );

    if !part.is_drums {
        if let Some(program) = part.program {
            add(
                &mut events,
                0,
                PRIORITY_CHANNEL_EVENT,
                -1,
                AbsKind::Program {
                    channel,
                    program: program.clamp(0, 127) as u8,
                },
            );
        }
    }

    let explicit_zero: HashSet<u8> = part
        .cc_events
        .iter()
        .filter(|event| event.at.is_zero())
        .map(|event| event.cc.clamp(0, 127) as u8)
        .collect();
    let implicit = [
        (CC_VOLUME, part.volume),
        (CC_PAN, part.pan),
        (CC_REVERB, part.reverb),
    ];
    for (control, value) in implicit {
        let Some(value) = value else {
            continue;
        };
        if explicit_zero.contains(&control) {
            continue;
        }
        add(
            &mut events,
            0,
            PRIORITY_CHANNEL_EVENT,
            i64::from(control),
            AbsKind::Control {
                channel,
                controller: control,
                value: value.clamp(0, 127) as u8,
            },
        );
    }

    for event in &part.cc_events {
        add(
            &mut events,
            beats_to_tick(&event.at),
            PRIORITY_CHANNEL_EVENT,
            i64::from(event.cc),
            AbsKind::Control {
                channel,
                controller: event.cc.clamp(0, 127) as u8,
                value: event.value.clamp(0, 127) as u8,
            },
        );
    }

    for bend in &part.pitchbends {
        add(
            &mut events,
            beats_to_tick(&bend.at),
            PRIORITY_CHANNEL_EVENT,
            200,
            AbsKind::Bend {
                channel,
                value: bend.value.clamp(-8192, 8191) as i16,
            },
        );
    }

    for span in spans {
        let key = span.pitch.clamp(0, 127) as u8;
        add(
            &mut events,
            span.end,
            PRIORITY_NOTE_OFF,
            i64::from(key),
            AbsKind::NoteOff { channel, key },
        );
        let velocity = velocities
            .get(&span.seq)
            .copied()
            .unwrap_or(DEFAULT_VELOCITY);
        add(
            &mut events,
            span.start,
            PRIORITY_NOTE_ON,
            i64::from(key),
            AbsKind::NoteOn {
                channel,
                key,
                velocity: velocity.clamp(1, 127) as u8,
            },
        );
    }

    events
}

fn build_track<'a>(
    events: &'a [AbsEvent],
    total_ticks: i64,
) -> Vec<TrackEvent<'a>> {
    let mut ordered: Vec<&AbsEvent> = events.iter().collect();
    ordered.sort_by_key(|event| {
        (event.tick, event.priority, event.sub, event.seq)
    });
    let mut track = Vec::with_capacity(ordered.len() + 1);
    let mut last_tick = 0i64;
    for event in ordered {
        let delta = (event.tick - last_tick).clamp(0, MAX_DELTA) as u32;
        let kind = match &event.kind {
            AbsKind::Meta(meta) => TrackEventKind::Meta(match meta {
                AbsMeta::TrackName(name) => MetaMessage::TrackName(name.as_bytes()),
                AbsMeta::TimeSignature(numerator, denominator) => {
                    MetaMessage::TimeSignature(
                        *numerator as u8,
                        log2_denominator(*denominator),
                        24,
                        8,
                    )
                }
                AbsMeta::KeySignature(sharps, minor) => {
                    MetaMessage::KeySignature(*sharps, *minor)
                }
                AbsMeta::Tempo(tempo) => {
                    MetaMessage::Tempo(u24::from(*tempo))
                }
                AbsMeta::Marker(text) => MetaMessage::Marker(text.as_bytes()),
            }),
            AbsKind::Program { channel, program } => TrackEventKind::Midi {
                channel: u4::from(*channel),
                message: MidiMessage::ProgramChange {
                    program: u7::from((*program).min(127)),
                },
            },
            AbsKind::Control {
                channel,
                controller,
                value,
            } => TrackEventKind::Midi {
                channel: u4::from(*channel),
                message: MidiMessage::Controller {
                    controller: u7::from((*controller).min(127)),
                    value: u7::from((*value).min(127)),
                },
            },
            AbsKind::Bend { channel, value } => TrackEventKind::Midi {
                channel: u4::from(*channel),
                message: MidiMessage::PitchBend {
                    bend: PitchBend::from_int(*value),
                },
            },
            AbsKind::NoteOff { channel, key } => TrackEventKind::Midi {
                channel: u4::from(*channel),
                message: MidiMessage::NoteOff {
                    key: u7::from((*key).min(127)),
                    vel: u7::from(0),
                },
            },
            AbsKind::NoteOn {
                channel,
                key,
                velocity,
            } => TrackEventKind::Midi {
                channel: u4::from(*channel),
                message: MidiMessage::NoteOn {
                    key: u7::from((*key).min(127)),
                    vel: u7::from((*velocity).clamp(1, 127)),
                },
            },
        };
        track.push(TrackEvent {
            delta: u28::from(delta),
            kind,
        });
        last_tick = event.tick;
    }
    let end_delta = (total_ticks - last_tick).clamp(0, MAX_DELTA) as u32;
    track.push(TrackEvent {
        delta: u28::from(end_delta),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    track
}

/// Render `score` into a type-1 MIDI byte stream.
///
/// In strict mode any same-channel/pitch overlap raises [`ScoreError`]; in
/// `lenient` mode earlier spans are shortened instead (same-onset collisions
/// still raise).
pub fn render_score_midi(
    score: &Score,
    lenient: bool,
    velocity: i32,
) -> Result<Vec<u8>, ScoreError> {
    let SpanBuild {
        spans,
        velocities,
        part_by_seq,
        ..
    } = build_spans(score, velocity)?;
    let (spans, velocities) = resolve_spans(spans, velocities, score, lenient)?;

    let mut spans_per_part: Vec<Vec<Span>> = vec![Vec::new(); score.parts.len()];
    for span in spans {
        let Some(index) = part_by_seq.get(&span.seq).copied() else {
            return Err(ScoreError::single(
                "internal error: span has no declaring part",
            ));
        };
        spans_per_part[index].push(span);
    }

    let mut event_lists: Vec<Vec<AbsEvent>> = Vec::new();
    event_lists.push(conductor_events(score));
    for (index, part) in score.parts.iter().enumerate() {
        event_lists.push(part_events(part, &spans_per_part[index], &velocities));
    }

    let mut total_ticks = score.total_ticks();
    for events in &event_lists {
        if let Some(maximum) = events.iter().map(|event| event.tick).max() {
            total_ticks = total_ticks.max(maximum);
        }
    }

    let tracks: Vec<Vec<TrackEvent<'_>>> = event_lists
        .iter()
        .map(|events| build_track(events, total_ticks))
        .collect();
    let header = Header::new(
        Format::Parallel,
        Timing::Metrical(u15::from(score.ppq.clamp(1, 0x7FFF) as u16)),
    );
    let smf = Smf { header, tracks };
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .map_err(|error| ScoreError::single(format!("failed to encode MIDI: {error}")))?;
    Ok(bytes)
}

/// Render and write `score` to `path` atomically (temp file + rename).
pub fn write_score_midi(
    path: &Path,
    score: &Score,
    lenient: bool,
    velocity: i32,
) -> Result<(), ScoreError> {
    let bytes = render_score_midi(score, lenient, velocity)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
                ScoreError::single(format!(
                    "failed to create {}: {error}",
                    parent.display()
                ))
            })?;
        }
    }
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("score.mid");
    let temp = path.with_file_name(format!("{name}.tmp"));
    std::fs::write(&temp, &bytes).map_err(|error| {
        ScoreError::single(format!("failed to write {}: {error}", temp.display()))
    })?;
    std::fs::rename(&temp, path).map_err(|error| {
        ScoreError::single(format!("failed to replace {}: {error}", path.display()))
    })?;
    Ok(())
}
