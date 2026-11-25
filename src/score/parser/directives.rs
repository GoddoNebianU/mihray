//! `%score` and `%part` directive parsing.

use std::collections::{HashMap, HashSet};

use super::super::fraction::Fraction;
use super::super::instruments::{
    parse_key, parse_program, parse_velocity,
};
use super::super::model::{
    Part, Pos, Score, round_half_up,
};
use super::scan::{Token, Unit, UnitKind};
use super::{Collector, quote};

const BPM_DEFAULT: f64 = 120.0;
const TS_DEFAULT: (i32, i32) = (4, 4);
const PPQ_REQUIRED: i32 = 480;
const DRUM_CHANNEL: i32 = 10;

const SCORE_ATTRS: &[&str] =
    &["bpm", "ts", "ppq", "key", "humanize", "seed", "pickup"];
const PART_ATTRS: &[&str] =
    &["program", "channel", "volume", "pan", "reverb", "vel"];

/// Attribute map keyed by name, retaining the raw value and its token.
pub(crate) type AttrMap = HashMap<String, (String, Token)>;

/// Parse `key=value` tokens, reporting malformed/unknown/duplicate keys.
pub(crate) fn collect_attrs(
    tokens: &[Token],
    kind: &str,
    line: usize,
    known: &[&str],
    collector: &mut Collector,
) -> AttrMap {
    let mut attrs = AttrMap::new();
    for token in tokens {
        let Some(eq) = token.value.find('=') else {
            collector.add(
                Pos::new(line, token.col),
                format!(
                    "malformed attribute {}; expected key=value",
                    quote(&token.value)
                ),
            );
            continue;
        };
        let key = &token.value[..eq];
        let value = &token.value[eq + 1..];
        if !known.contains(&key) {
            collector.add(
                Pos::new(line, token.col),
                format!("unknown %{kind} attribute {}", quote(key)),
            );
            continue;
        }
        if attrs.contains_key(key) {
            collector.add(
                Pos::new(line, token.col),
                format!("duplicate attribute {}", quote(key)),
            );
            continue;
        }
        attrs.insert(key.to_string(), (value.to_string(), token.clone()));
    }
    attrs
}

fn fraction(text: &str) -> Option<Fraction> {
    Fraction::parse(text).ok()
}

fn parse_bpm(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> f64 {
    let Some((value, token)) = attrs.get("bpm") else {
        collector.add(
            Pos::new(unit.line, unit.col),
            "missing required %score attribute 'bpm'",
        );
        return BPM_DEFAULT;
    };
    let Ok(bpm) = value.parse::<f64>() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("bpm {} is not a number", quote(value)),
        );
        return BPM_DEFAULT;
    };
    if !bpm.is_finite() || bpm <= 0.0 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("bpm must be a positive number; got {}", quote(value)),
        );
        return BPM_DEFAULT;
    }
    bpm
}

fn parse_time_signature(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> (i32, i32) {
    let Some((value, token)) = attrs.get("ts") else {
        return TS_DEFAULT;
    };
    let parts: Vec<&str> = value.split('/').collect();
    if parts.len() != 2 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("time signature {} must be <n>/<d>", quote(value)),
        );
        return TS_DEFAULT;
    }
    let (Ok(numerator), Ok(denominator)) =
        (parts[0].parse::<i32>(), parts[1].parse::<i32>())
    else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("time signature {} must be integer <n>/<d>", quote(value)),
        );
        return TS_DEFAULT;
    };
    if numerator <= 0 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("time signature numerator must be > 0; got {numerator}"),
        );
        return TS_DEFAULT;
    }
    if denominator <= 0 || denominator & (denominator - 1) != 0 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!(
                "time signature denominator must be a power of two; got {denominator}"
            ),
        );
        return TS_DEFAULT;
    }
    (numerator, denominator)
}

fn parse_ppq(attrs: &AttrMap, unit: &Unit, collector: &mut Collector) -> i32 {
    let Some((value, token)) = attrs.get("ppq") else {
        return PPQ_REQUIRED;
    };
    let Ok(ppq) = value.parse::<i32>() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("ppq {} is not an integer", quote(value)),
        );
        return PPQ_REQUIRED;
    };
    if ppq != PPQ_REQUIRED {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("ppq must be exactly {PPQ_REQUIRED}; got {ppq}"),
        );
        return PPQ_REQUIRED;
    }
    ppq
}

fn parse_optional_key(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<String> {
    let (value, token) = attrs.get("key")?;
    match parse_key(value) {
        Ok(key) => Some(key),
        Err(error) => {
            collector.add(Pos::new(unit.line, token.col), error.to_string());
            None
        }
    }
}

fn parse_humanize(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> (Fraction, i32) {
    let Some((value, token)) = attrs.get("humanize") else {
        return (Fraction::ZERO, 0);
    };
    let parts: Vec<&str> = value.split(',').collect();
    if parts.len() != 2 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("humanize {} must be <timing>,<velocity>", quote(value)),
        );
        return (Fraction::ZERO, 0);
    }
    let mut timing = Fraction::ZERO;
    let mut velocity = 0;
    match fraction(parts[0]) {
        None => collector.add(
            Pos::new(unit.line, token.col),
            format!("humanize timing {} is not a fraction", quote(parts[0])),
        ),
        Some(candidate) => {
            if candidate.is_negative() {
                collector.add(
                    Pos::new(unit.line, token.col),
                    format!(
                        "humanize timing must be >= 0; got {}",
                        quote(parts[0])
                    ),
                );
            } else {
                timing = candidate;
            }
        }
    }
    match parts[1].parse::<i32>() {
        Err(_) => collector.add(
            Pos::new(unit.line, token.col),
            format!("humanize velocity {} is not an integer", quote(parts[1])),
        ),
        Ok(number) => {
            if !(0..=127).contains(&number) {
                collector.add(
                    Pos::new(unit.line, token.col),
                    format!("humanize velocity must be 0..127; got {number}"),
                );
            } else {
                velocity = number;
            }
        }
    }
    (timing, velocity)
}

fn parse_seed(attrs: &AttrMap, unit: &Unit, collector: &mut Collector) -> i64 {
    let Some((value, token)) = attrs.get("seed") else {
        return 0;
    };
    match value.parse::<i64>() {
        Ok(seed) => seed,
        Err(_) => {
            collector.add(
                Pos::new(unit.line, token.col),
                format!("seed {} is not an integer", quote(value)),
            );
            0
        }
    }
}

fn parse_pickup(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Fraction {
    let Some((value, token)) = attrs.get("pickup") else {
        return Fraction::ZERO;
    };
    match fraction(value) {
        None => {
            collector.add(
                Pos::new(unit.line, token.col),
                format!("pickup {} is not a fraction", quote(value)),
            );
            Fraction::ZERO
        }
        Some(pickup) => {
            if pickup.is_negative() {
                collector.add(
                    Pos::new(unit.line, token.col),
                    format!("pickup must be >= 0; got {}", quote(value)),
                );
                Fraction::ZERO
            } else {
                pickup
            }
        }
    }
}

/// Parse the `%score` attributes into a base [`Score`].
pub(crate) fn parse_global(unit: &Unit, collector: &mut Collector) -> Score {
    let attrs = collect_attrs(
        &unit.tokens[1..],
        "score",
        unit.line,
        SCORE_ATTRS,
        collector,
    );
    let time_signature = parse_time_signature(&attrs, unit, collector);
    let (timing, velocity) = parse_humanize(&attrs, unit, collector);
    let mut score = Score::new(parse_bpm(&attrs, unit, collector), time_signature);
    score.ppq = parse_ppq(&attrs, unit, collector);
    score.key = parse_optional_key(&attrs, unit, collector);
    score.humanize_timing = timing;
    score.humanize_velocity = velocity;
    score.seed = parse_seed(&attrs, unit, collector);
    score.pickup = parse_pickup(&attrs, unit, collector);
    score
}

/// Validated attribute values for one `%part` before channel assignment.
pub(crate) struct PartSpec {
    name: String,
    program: Option<i32>,
    has_program: bool,
    explicit_channel: Option<i32>,
    has_channel: bool,
    default_velocity: Option<i32>,
    volume: Option<i32>,
    pan: Option<i32>,
    reverb: Option<i32>,
    pos: Pos,
}

fn is_name(text: &str) -> bool {
    let mut bytes = text.bytes();
    match bytes.next() {
        Some(first) if first == b'_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    bytes.all(|byte| byte == b'_' || byte.is_ascii_alphanumeric())
}

fn part_program(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<i32> {
    let (value, token) = attrs.get("program")?;
    match parse_program(value) {
        Ok(program) => Some(program),
        Err(error) => {
            collector.add(Pos::new(unit.line, token.col), error.to_string());
            None
        }
    }
}

fn part_channel(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<i32> {
    let (value, token) = attrs.get("channel")?;
    let Ok(channel) = value.parse::<i32>() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("channel {} is not an integer", quote(value)),
        );
        return None;
    };
    if !(1..=16).contains(&channel) {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("channel must be 1..16; got {channel}"),
        );
        return None;
    }
    Some(channel)
}

fn mix_value(
    attrs: &AttrMap,
    name: &str,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<i32> {
    let (value, token) = attrs.get(name)?;
    let Some(raw) = fraction(value) else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{name} {} is not a number", quote(value)),
        );
        return None;
    };
    if name == "pan" {
        if raw < Fraction::integer(-1) || raw > Fraction::ONE {
            collector.add(
                Pos::new(unit.line, token.col),
                format!("pan must be -1..1; got {}", quote(value)),
            );
            return None;
        }
        let scaled = (raw + Fraction::ONE)
            / Fraction::integer(2)
            * Fraction::integer(127);
        return Some(round_half_up(&scaled) as i32);
    }
    if raw.is_negative() || raw > Fraction::ONE {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{name} must be 0..1; got {}", quote(value)),
        );
        return None;
    }
    Some(round_half_up(&(raw * Fraction::integer(127))) as i32)
}

fn part_velocity(
    attrs: &AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<i32> {
    let (value, token) = attrs.get("vel")?;
    match parse_velocity(value) {
        Ok(velocity) => Some(velocity),
        Err(error) => {
            collector.add(Pos::new(unit.line, token.col), error.to_string());
            None
        }
    }
}

fn parse_part_spec(unit: &Unit, collector: &mut Collector) -> Option<PartSpec> {
    if unit.tokens.len() < 2 {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%part is missing a part name",
        );
        return None;
    }
    let name_token = &unit.tokens[1];
    let name = &name_token.value;
    if !is_name(name) {
        collector.add(
            Pos::new(unit.line, name_token.col),
            format!(
                "invalid part name {}; expected [A-Za-z_][A-Za-z0-9_]*",
                quote(name)
            ),
        );
        return None;
    }
    let attrs = collect_attrs(
        &unit.tokens[2..],
        "part",
        unit.line,
        PART_ATTRS,
        collector,
    );
    Some(PartSpec {
        name: name.clone(),
        program: part_program(&attrs, unit, collector),
        has_program: attrs.contains_key("program"),
        explicit_channel: part_channel(&attrs, unit, collector),
        has_channel: attrs.contains_key("channel"),
        default_velocity: part_velocity(&attrs, unit, collector),
        volume: mix_value(&attrs, "volume", unit, collector),
        pan: mix_value(&attrs, "pan", unit, collector),
        reverb: mix_value(&attrs, "reverb", unit, collector),
        pos: Pos::new(unit.line, unit.col),
    })
}

/// Validate every `%part` line, rejecting duplicate names.
pub(crate) fn parse_part_specs(
    units: &[Unit],
    collector: &mut Collector,
) -> Vec<PartSpec> {
    let mut specs = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for unit in units {
        if unit.kind != UnitKind::Part {
            continue;
        }
        let Some(spec) = parse_part_spec(unit, collector) else {
            continue;
        };
        if !seen.insert(spec.name.clone()) {
            collector.add(
                spec.pos,
                format!("duplicate part name {}", quote(&spec.name)),
            );
            continue;
        }
        specs.push(spec);
    }
    specs
}

fn next_free_channel(used: &HashSet<i32>) -> Option<i32> {
    (1..=16).find(|channel| *channel != DRUM_CHANNEL && !used.contains(channel))
}

fn validate_part_type(spec: &PartSpec, is_drums: bool, collector: &mut Collector) {
    if !spec.has_channel && !spec.has_program {
        collector.add(
            spec.pos,
            format!(
                "part {} has neither 'program' nor 'channel'; cannot determine part type",
                quote(&spec.name)
            ),
        );
    } else if is_drums && spec.has_program {
        collector.add(
            spec.pos,
            format!(
                "drum part {} on channel 10 must not set 'program'",
                quote(&spec.name)
            ),
        );
    } else if !is_drums && !spec.has_program {
        collector.add(
            spec.pos,
            format!("melodic part {} requires 'program'", quote(&spec.name)),
        );
    }
}

/// Assign channels (skipping drums) and build [`Part`] objects.
pub(crate) fn build_parts(
    specs: &[PartSpec],
    collector: &mut Collector,
) -> Vec<Part> {
    let mut used: HashSet<i32> = specs
        .iter()
        .filter_map(|spec| spec.explicit_channel)
        .collect();
    let mut parts = Vec::new();
    for spec in specs {
        let channel = match spec.explicit_channel {
            Some(channel) => channel,
            None => match next_free_channel(&used) {
                Some(channel) => {
                    used.insert(channel);
                    channel
                }
                None => {
                    collector.add(
                        spec.pos,
                        "no free MIDI channel left (1..16 excluding 10)",
                    );
                    continue;
                }
            },
        };
        let is_drums = channel == DRUM_CHANNEL;
        validate_part_type(spec, is_drums, collector);
        let mut part = Part::new(
            spec.name.clone(),
            if is_drums { None } else { spec.program },
            channel,
        );
        part.is_drums = is_drums;
        part.default_velocity = spec.default_velocity;
        part.volume = spec.volume;
        part.pan = spec.pan;
        part.reverb = spec.reverb;
        part.pos = spec.pos;
        parts.push(part);
    }
    parts
}
