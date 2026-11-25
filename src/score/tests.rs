//! ScoreScript v2 test suite: golden parity, error fixtures, MIDI readback,
//! humanize/lenient repair, and apply round-trip.

use std::path::{Path, PathBuf};

use midly::{MetaMessage, MidiMessage, Smf, TrackEventKind};
use serde_json::{json, Value};

use super::compiler;
use super::fraction::Fraction;
use super::model::{truncate_spans, Art, Pos, Score, DEFAULT_VELOCITY};
use super::{apply, parser};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixtures(relative: &str) -> PathBuf {
    manifest_dir().join("tests/fixtures/score").join(relative)
}

fn repo_file(relative: &str) -> PathBuf {
    manifest_dir().join(relative)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()))
}

fn source_for(golden: &str) -> PathBuf {
    match golden {
        "features.v2.json" => fixtures("inputs/features.v2.txt"),
        "s1_happy.v2.json" => fixtures("inputs/s1_happy.v2.txt"),
        "lenient_overlap.json" => fixtures("errors/overlap-strict.v2.txt"),
        "lydian_flute.v2.json" => {
            repo_file("scores/examples/lydian_flute.v2.txt")
        }
        "lydian_piano.v2.json" => {
            repo_file("scores/examples/lydian_piano.v2.txt")
        }
        other => panic!("unknown golden fixture {other}"),
    }
}

const GOLDEN: &[(&str, bool)] = &[
    ("features.v2.json", false),
    ("s1_happy.v2.json", false),
    ("lenient_overlap.json", true),
    ("lydian_flute.v2.json", false),
    ("lydian_piano.v2.json", false),
];

fn fraction_json(value: &Fraction) -> Value {
    json!({
        "n": value.numerator() as i64,
        "d": value.denominator() as i64,
    })
}

fn pos_json(pos: Pos) -> Value {
    json!({ "line": pos.line, "col": pos.col })
}

fn art_name(art: Art) -> &'static str {
    match art {
        Art::None => "none",
        Art::Staccato => "staccato",
        Art::Tenuto => "tenuto",
        Art::Accent => "accent",
        Art::Marcato => "marcato",
        Art::Legato => "legato",
    }
}

fn score_json(score: &Score) -> Value {
    let parts: Vec<Value> = score
        .parts
        .iter()
        .map(|part| {
            let clusters: Vec<Value> = part
                .clusters
                .iter()
                .map(|cluster| {
                    json!({
                        "start": fraction_json(&cluster.start),
                        "duration": fraction_json(&cluster.duration),
                        "pitches": cluster.pitches,
                        "velocity": cluster.velocity,
                        "articulation": art_name(cluster.articulation),
                        "tie": cluster.tie,
                        "pos": pos_json(cluster.pos),
                        "source": cluster.source,
                    })
                })
                .collect();
            let cc_events: Vec<Value> = part
                .cc_events
                .iter()
                .map(|event| {
                    json!({
                        "at": fraction_json(&event.at),
                        "cc": event.cc,
                        "value": event.value,
                        "pos": pos_json(event.pos),
                    })
                })
                .collect();
            let pitchbends: Vec<Value> = part
                .pitchbends
                .iter()
                .map(|event| {
                    json!({
                        "at": fraction_json(&event.at),
                        "value": event.value,
                        "pos": pos_json(event.pos),
                    })
                })
                .collect();
            json!({
                "name": part.name,
                "program": part.program,
                "channel": part.channel,
                "midiChannel": part.midi_channel(),
                "isDrums": part.is_drums,
                "defaultVelocity": part.default_velocity,
                "volume": part.volume,
                "pan": part.pan,
                "reverb": part.reverb,
                "pos": pos_json(part.pos),
                "clusters": clusters,
                "ccEvents": cc_events,
                "pitchbends": pitchbends,
            })
        })
        .collect();

    let tempo: Vec<Value> = score
        .tempo
        .iter()
        .map(|event| {
            json!({
                "at": fraction_json(&event.at),
                "bpm": event.bpm,
                "pos": pos_json(event.pos),
            })
        })
        .collect();
    let timesig: Vec<Value> = score
        .timesig
        .iter()
        .map(|event| {
            json!({
                "at": fraction_json(&event.at),
                "numerator": event.numerator,
                "denominator": event.denominator,
                "pos": pos_json(event.pos),
            })
        })
        .collect();
    let markers: Vec<Value> = score
        .markers
        .iter()
        .map(|event| {
            json!({
                "at": fraction_json(&event.at),
                "text": event.text,
                "pos": pos_json(event.pos),
            })
        })
        .collect();
    let bars: Vec<Value> = score
        .bars
        .iter()
        .map(|bar| {
            json!({
                "index": bar.index,
                "start": fraction_json(&bar.start),
                "end": fraction_json(&bar.end),
                "numerator": bar.numerator,
                "denominator": bar.denominator,
            })
        })
        .collect();

    json!({
        "bpm": score.bpm,
        "timeSignature": [score.time_signature.0, score.time_signature.1],
        "ppq": score.ppq,
        "key": score.key,
        "humanizeTiming": fraction_json(&score.humanize_timing),
        "humanizeVelocity": score.humanize_velocity,
        "seed": score.seed,
        "pickup": fraction_json(&score.pickup),
        "totalTicks": score.total_ticks(),
        "noteCount": score.note_count(),
        "warnings": score.warnings,
        "parts": parts,
        "tempo": tempo,
        "timesig": timesig,
        "markers": markers,
        "bars": bars,
    })
}

fn resolved_notes_json(score: &Score, lenient: bool) -> Value {
    let build =
        compiler::build_spans(score, DEFAULT_VELOCITY).expect("score should build spans");
    let chain_by_seq = build.chain_by_seq;
    let part_by_seq = build.part_by_seq;
    let mut spans = build.spans;
    if lenient {
        let (kept, errors) = truncate_spans(&spans, false);
        assert!(errors.is_empty(), "unexpected truncation errors: {errors:?}");
        spans = kept;
    }
    spans.sort_by_key(|span| {
        (
            span.start,
            part_by_seq.get(&span.seq).copied().unwrap_or(0),
            span.pitch,
            span.end,
        )
    });
    let notes: Vec<Value> = spans
        .iter()
        .map(|span| {
            let meta = chain_by_seq
                .get(&span.seq)
                .expect("chain metadata for span");
            json!({
                "partIndex": part_by_seq.get(&span.seq).copied().unwrap_or(0),
                "part": span.part,
                "pitch": span.pitch,
                "start": fraction_json(&meta.start),
                "duration": fraction_json(&meta.duration),
                "velocity": meta.velocity,
                "articulation": art_name(meta.articulation),
                "gate": fraction_json(&meta.articulation.gate()),
                "startTick": span.start,
                "musicalEndTick": meta.musical_end_tick,
                "endTick": span.end,
                "soundingTicks": span.end - span.start,
                "tied": meta.tied,
                "memberCount": meta.member_count,
                "pos": pos_json(meta.pos),
                "source": meta.source,
            })
        })
        .collect();
    Value::Array(notes)
}

fn json_diff(actual: &Value, expected: &Value, path: String) -> Option<String> {
    match (actual, expected) {
        (Value::Number(left), Value::Number(right)) => {
            let left = left.as_f64().unwrap_or(f64::NAN);
            let right = right.as_f64().unwrap_or(f64::NAN);
            if (left - right).abs() > 1e-9 {
                Some(format!("{path}: {left} != {right}"))
            } else {
                None
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            if left.len() != right.len() {
                return Some(format!(
                    "{path}.len: {} != {}",
                    left.len(),
                    right.len()
                ));
            }
            left.iter()
                .zip(right)
                .enumerate()
                .find_map(|(index, (left, right))| {
                    json_diff(left, right, format!("{path}[{index}]"))
                })
        }
        (Value::Object(left), Value::Object(right)) => {
            if left.len() != right.len() {
                return Some(format!(
                    "{path}.keys: {} != {}",
                    left.len(),
                    right.len()
                ));
            }
            for (key, value) in left {
                let Some(other) = right.get(key) else {
                    return Some(format!("{path}.{key}: missing in expected"));
                };
                if let Some(diff) = json_diff(value, other, format!("{path}.{key}")) {
                    return Some(diff);
                }
            }
            for key in right.keys() {
                if !left.contains_key(key) {
                    return Some(format!("{path}.{key}: missing in actual"));
                }
            }
            None
        }
        (Value::String(left), Value::String(right)) => {
            (left != right).then(|| format!("{path}: {left:?} != {right:?}"))
        }
        (Value::Bool(left), Value::Bool(right)) => {
            (left != right).then(|| format!("{path}: {left} != {right}"))
        }
        (Value::Null, Value::Null) => None,
        _ => Some(format!("{path}: type mismatch")),
    }
}

fn assert_json_eq(actual: &Value, expected: &Value, context: &str) {
    if let Some(diff) = json_diff(actual, expected, "$".to_string()) {
        panic!("{context}: JSON mismatch at {diff}");
    }
}

#[test]
fn golden_fixtures_match_python_reference() {
    for (golden, lenient) in GOLDEN {
        let golden_path = fixtures(&format!("golden/{golden}"));
        let golden_json: Value =
            serde_json::from_str(&read(&golden_path)).expect("golden JSON");
        let text = read(&source_for(golden));
        let score = parser::parse_score(&text, *lenient)
            .unwrap_or_else(|error| panic!("{golden}: parse failed: {error}"));

        assert_json_eq(
            &score_json(&score),
            golden_json.get("score").expect("score member"),
            &format!("{golden} score"),
        );
        assert_json_eq(
            &resolved_notes_json(&score, *lenient),
            golden_json.get("resolvedNotes").expect("resolvedNotes member"),
            &format!("{golden} resolvedNotes"),
        );
    }
}

#[test]
fn error_fixtures_fail_with_position_and_category() {
    let cases: &[(&str, &str)] = &[
        ("bad-bar-sum.v2.txt", "sums to"),
        ("bad-pickup.v2.txt", "pickup"),
        ("channel-out-of-range.v2.txt", "channel"),
        ("dangling-tie.v2.txt", "tie"),
        ("duplicate-chord.v2.txt", "duplicate pitch"),
        ("misordered-modifiers.v2.txt", "misordered"),
        ("missing-score.v2.txt", "missing %score"),
        ("nested-def.v2.txt", "nested definition reference"),
        ("overlap-strict.v2.txt", "overlaps"),
        ("timesig-off-boundary.v2.txt", "bar boundary"),
        ("unknown-program.v2.txt", "unknown gm program"),
        ("unterminated-quote.v2.txt", "unterminated"),
    ];
    for (name, category) in cases {
        let text = read(&fixtures(&format!("errors/{name}")));
        let error = parser::parse_score(&text, false)
            .expect_err(&format!("{name}: expected a parse failure"));
        let joined = error.errors().join("\n").to_lowercase();
        assert!(
            joined.contains(&category.to_lowercase()),
            "{name}: expected category {category:?}, got:\n{joined}"
        );
        if *name != "missing-score.v2.txt" {
            assert!(
                joined.contains("line ") && joined.contains("col "),
                "{name}: expected a positioned diagnostic, got:\n{joined}"
            );
        }
    }
}

#[derive(Debug, PartialEq)]
enum DecodedKind {
    TrackName(String),
    TimeSignature(u8, u8),
    KeySignature(i8, bool),
    Tempo(u32),
    Marker(String),
    Program(u8, u8),
    Control(u8, u8, u8),
    NoteOn(u8, u8, u8),
    NoteOff(u8, u8),
    Bend(u8),
}

struct DecodedTrack {
    events: Vec<(i64, DecodedKind)>,
    end_tick: i64,
}

fn decode(bytes: &[u8]) -> (String, Vec<DecodedTrack>) {
    let smf = Smf::parse(bytes).expect("valid MIDI bytes");
    let format = match smf.header.format {
        midly::Format::Parallel => "parallel".to_string(),
        midly::Format::Sequential => "sequential".to_string(),
        midly::Format::SingleTrack => "single".to_string(),
    };
    let mut tracks = Vec::new();
    for track in &smf.tracks {
        let mut tick = 0i64;
        let mut events = Vec::new();
        let mut end_tick = 0i64;
        for event in track {
            tick += i64::from(event.delta.as_int());
            match event.kind {
                TrackEventKind::Meta(meta) => match meta {
                    MetaMessage::TrackName(name) => events.push((
                        tick,
                        DecodedKind::TrackName(
                            String::from_utf8_lossy(name).into_owned(),
                        ),
                    )),
                    MetaMessage::TimeSignature(numerator, denominator, _, _) => {
                        events.push((
                            tick,
                            DecodedKind::TimeSignature(numerator, denominator),
                        ));
                    }
                    MetaMessage::KeySignature(sharps, minor) => {
                        events.push((tick, DecodedKind::KeySignature(sharps, minor)));
                    }
                    MetaMessage::Tempo(tempo) => {
                        events.push((tick, DecodedKind::Tempo(tempo.as_int())));
                    }
                    MetaMessage::Marker(text) => events.push((
                        tick,
                        DecodedKind::Marker(
                            String::from_utf8_lossy(text).into_owned(),
                        ),
                    )),
                    MetaMessage::EndOfTrack => end_tick = tick,
                    _ => {}
                },
                TrackEventKind::Midi { channel, message } => {
                    let channel = channel.as_int();
                    match message {
                        MidiMessage::ProgramChange { program } => events.push((
                            tick,
                            DecodedKind::Program(channel, program.as_int()),
                        )),
                        MidiMessage::Controller { controller, value } => {
                            events.push((
                                tick,
                                DecodedKind::Control(
                                    channel,
                                    controller.as_int(),
                                    value.as_int(),
                                ),
                            ));
                        }
                        MidiMessage::NoteOn { key, vel } => events.push((
                            tick,
                            DecodedKind::NoteOn(channel, key.as_int(), vel.as_int()),
                        )),
                        MidiMessage::NoteOff { key, .. } => events.push((
                            tick,
                            DecodedKind::NoteOff(channel, key.as_int()),
                        )),
                        MidiMessage::PitchBend { .. } => {
                            events.push((tick, DecodedKind::Bend(channel)))
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        tracks.push(DecodedTrack { events, end_tick });
    }
    (format, tracks)
}

#[test]
fn compiler_s1_happy_semantic_readback() {
    let text = read(&fixtures("inputs/s1_happy.v2.txt"));
    let score = parser::parse_score(&text, false).expect("s1_happy parses");
    let bytes = compiler::render_score_midi(&score, false, DEFAULT_VELOCITY)
        .expect("s1_happy renders");
    let (format, tracks) = decode(&bytes);
    assert_eq!(format, "parallel");
    assert_eq!(tracks.len(), score.parts.len() + 1);

    let conductor = &tracks[0];
    assert_eq!(
        conductor.events.first(),
        Some(&(0, DecodedKind::TrackName("conductor".to_string())))
    );
    assert!(conductor
        .events
        .iter()
        .any(|(tick, kind)| *tick == 0 && *kind == DecodedKind::TimeSignature(4, 2)));
    assert!(conductor
        .events
        .iter()
        .any(|(tick, kind)| *tick == 0 && *kind == DecodedKind::KeySignature(3, false)));
    assert!(conductor
        .events
        .iter()
        .any(|(tick, kind)| *tick == 0 && *kind == DecodedKind::Tempo(500_000)));
    assert!(conductor.events.iter().any(|(tick, kind)| *tick == 3840
        && *kind == DecodedKind::Tempo(428_571)));
    assert!(conductor.events.iter().any(|(tick, kind)| *tick == 0
        && *kind == DecodedKind::Marker("S1 intro".to_string())));

    let total_ticks = score.total_ticks();
    for track in &tracks {
        assert_eq!(track.end_tick, total_ticks, "end_of_track padding");
    }

    let mut total_notes = 0usize;
    for (index, part) in score.parts.iter().enumerate() {
        let track = &tracks[index + 1];
        assert_eq!(
            track.events.first(),
            Some(&(0, DecodedKind::TrackName(part.name.clone())))
        );
        let programs: Vec<&DecodedKind> = track
            .events
            .iter()
            .filter(|(_, kind)| matches!(kind, DecodedKind::Program(_, _)))
            .map(|(_, kind)| kind)
            .collect();
        if part.is_drums {
            assert!(programs.is_empty(), "drum track must not set a program");
        } else {
            assert_eq!(programs.len(), 1, "melodic track sets one program");
            assert_eq!(
                *programs[0],
                DecodedKind::Program(
                    part.midi_channel() as u8,
                    part.program.unwrap() as u8
                )
            );
        }

        if part.name == "piano" {
            let channel = part.midi_channel() as u8;
            assert!(track.events.iter().any(|(tick, kind)| *tick == 0
                && *kind == DecodedKind::Control(channel, 7, 102)));
            assert!(track.events.iter().any(|(tick, kind)| *tick == 0
                && *kind == DecodedKind::Control(channel, 10, 51)));
            assert!(track.events.iter().any(|(tick, kind)| *tick == 0
                && *kind == DecodedKind::Control(channel, 91, 25)));
        }

        let mut on_keys: Vec<u8> = Vec::new();
        let mut off_count = 0usize;
        for (_, kind) in &track.events {
            match kind {
                DecodedKind::NoteOn(channel, key, velocity) => {
                    assert_eq!(*channel, part.midi_channel() as u8);
                    assert!(*velocity >= 1);
                    on_keys.push(*key);
                }
                DecodedKind::NoteOff(channel, _) => {
                    assert_eq!(*channel, part.midi_channel() as u8);
                    off_count += 1;
                }
                _ => {}
            }
        }
        assert_eq!(on_keys.len(), part.note_count());
        assert_eq!(off_count, part.note_count());
        total_notes += on_keys.len();

        let mut expected: Vec<u8> = super::model::merge_tie_chains(&part.clusters)
            .expect("ties merge")
            .into_iter()
            .flat_map(|chain| chain.pitches)
            .map(|pitch| pitch as u8)
            .collect();
        expected.sort_unstable();
        on_keys.sort_unstable();
        assert_eq!(on_keys, expected, "note pitches for part {}", part.name);
    }
    assert_eq!(total_notes, score.note_count());
}

#[test]
fn parser_accepts_bom_comments_and_quoted_hashes() {
    let text = "\u{feff}%score bpm=120 # leading comment\n\
                %part p program=violin channel=1\n\
                %marker at=0 \"a # b\"\n\
                %notes p\n\
                F#5:4 |\n";
    let score = parser::parse_score(text, false).expect("BOM/comment score parses");
    assert_eq!(score.markers.len(), 1);
    assert_eq!(score.markers[0].text, "a # b");
    assert_eq!(score.parts[0].clusters.len(), 1);
    assert_eq!(score.parts[0].clusters[0].pitches, vec![78]);
}

#[test]
fn parser_supports_forward_defs_multi_block_ties_and_auto_channels() {
    let text = "%score bpm=120\n\
                %part a program=violin\n\
                %part b program=flute\n\
                %part kit channel=10\n\
                %notes a\n\
                $x |\n\
                %notes a\n\
                C4:4~ |\n\
                %notes a\n\
                C4:4 |\n\
                %def x\n\
                D4:4 |\n\
                %enddef\n\
                %notes b\n\
                E4:4 |\n\
                %notes kit\n\
                kick:4 |\n";
    let score = parser::parse_score(text, false).expect("multi-block score parses");
    assert_eq!(score.parts.len(), 3);
    assert_eq!(score.parts[0].channel, 1);
    assert_eq!(score.parts[1].channel, 2);
    assert_eq!(score.parts[2].channel, 10);
    assert!(score.parts[2].is_drums);
    assert_eq!(score.bars.len(), 3);

    let part_a = &score.parts[0];
    assert_eq!(part_a.clusters.len(), 3);
    assert_eq!(part_a.clusters[0].source, "D4:4");
    let chains = super::model::merge_tie_chains(&part_a.clusters).expect("ties merge");
    assert_eq!(chains.len(), 2);
    assert_eq!(chains[1].members.len(), 2);
    assert_eq!(
        (chains[1].start, chains[1].total_duration),
        (Fraction::integer(4), Fraction::integer(8))
    );
}

#[test]
fn humanize_is_deterministic_for_a_seed() {
    let text = "%score bpm=120 humanize=0.05,4 seed=9\n\
                %part p program=violin channel=1\n\
                %notes p\n\
                C4:0.5 D4:0.5 E4:0.5 F4:0.5 G4:0.5 A4:0.5 B4:0.5 C5:0.5 |\n";
    let score = parser::parse_score(text, false).expect("humanize score parses");
    let first = compiler::render_score_midi(&score, false, DEFAULT_VELOCITY)
        .expect("render");
    let second = compiler::render_score_midi(&score, false, DEFAULT_VELOCITY)
        .expect("render");
    assert_eq!(first, second, "humanize must be deterministic per seed");
}

#[test]
fn lenient_resolution_truncates_overlaps_and_strict_rejects() {
    let text = read(&fixtures("errors/overlap-strict.v2.txt"));
    assert!(
        parser::parse_score(&text, false).is_err(),
        "strict parse must reject the overlap"
    );
    let score = parser::parse_score(&text, true).expect("lenient parse");
    let build = compiler::build_spans(&score, DEFAULT_VELOCITY).expect("spans");
    let (spans, _velocities) =
        compiler::resolve_spans(build.spans, build.velocities, &score, true)
            .expect("lenient resolution");
    let part_a = spans
        .iter()
        .find(|span| span.part == "a" && span.pitch == 60)
        .expect("part a span");
    assert_eq!((part_a.start, part_a.end), (0, 480));
    assert!(compiler::render_score_midi(&score, false, DEFAULT_VELOCITY).is_err());
    assert!(compiler::render_score_midi(&score, true, DEFAULT_VELOCITY).is_ok());
}

#[test]
fn apply_returns_gated_part_notes_and_round_trips() {
    let text = read(&fixtures("inputs/s1_happy.v2.txt"));
    let score = parser::parse_score(&text, false).expect("s1_happy parses");
    let notes = apply::resolved_part_notes(&score, "piano").expect("piano notes");
    assert_eq!(notes.len(), score.parts[0].note_count());
    assert_eq!(notes[0].key, 69);
    assert!(notes[0].start.abs() < 1e-9);
    assert!((notes[0].length - 1.0).abs() < 1e-9);
    assert_eq!(notes[0].velocity, 80);

    assert!(apply::resolved_part_notes(&score, "nope").is_err());

    let staccato = "%score bpm=120\n\
                    %part p program=violin channel=1\n\
                    %notes p\n\
                    C4:1!staccato D4:1 E4:1 F4:1 |\n";
    let staccato_score = parser::parse_score(staccato, false).expect("staccato parses");
    let staccato_notes =
        apply::resolved_part_notes(&staccato_score, "p").expect("staccato notes");
    assert!((staccato_notes[0].length - 0.5).abs() < 1e-9);

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "mihray-score-apply-{}-{unique}.mid",
        std::process::id()
    ));
    crate::midi::write_notes(&path, &notes, score.bpm, score.ppq as u16)
        .expect("write notes");
    let parsed = crate::midi::parse_file(&path).expect("parse back");
    let _ = std::fs::remove_file(&path);
    assert_eq!(parsed.notes.len(), notes.len());

    let mut expected: Vec<(u8, f64, f64, u8)> = notes
        .iter()
        .map(|note| (note.key, note.start, note.length, note.velocity))
        .collect();
    let mut actual: Vec<(u8, f64, f64, u8)> = parsed
        .notes
        .iter()
        .map(|note| (note.key, note.start, note.length, note.velocity))
        .collect();
    expected.sort_by(|left, right| {
        left.1.total_cmp(&right.1).then(left.0.cmp(&right.0))
    });
    actual.sort_by(|left, right| {
        left.1.total_cmp(&right.1).then(left.0.cmp(&right.0))
    });
    for (left, right) in expected.iter().zip(&actual) {
        assert_eq!(left.0, right.0);
        assert!((left.1 - right.1).abs() < 1e-6);
        assert!((left.2 - right.2).abs() < 1e-6);
        assert_eq!(left.3, right.3);
    }
}
