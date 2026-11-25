//! Timed map directives: `%timesig`, `%tempo`, `%marker`, `%cc`, `%pitchbend`.

use std::collections::{HashMap, HashSet};

use super::super::fraction::Fraction;
use super::super::instruments::parse_cc;
use super::super::model::{
    CCEvent, MarkerEvent, PitchBendEvent, Pos, Score, TempoEvent,
};
use super::directives::collect_attrs;
use super::scan::{Unit, UnitKind};
use super::{quote, Collector, TimeSigChange};

const TEMPO_ATTRS: &[&str] = &["at", "bpm"];
const CC_ATTRS: &[&str] = &["at", "cc", "value"];
const PITCHBEND_ATTRS: &[&str] = &["at", "value"];

fn parse_map_at(
    attrs: &super::directives::AttrMap,
    unit: &Unit,
    kind: &str,
    collector: &mut Collector,
) -> Option<(Fraction, usize)> {
    let Some((value, token)) = attrs.get("at") else {
        collector.add(
            Pos::new(unit.line, unit.col),
            format!("%{kind} is missing 'at='"),
        );
        return None;
    };
    let Some(at) = Fraction::parse(value).ok() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{kind} at {} is not a fraction", quote(value)),
        );
        return None;
    };
    if at.is_negative() {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{kind} at must be >= 0; got {}", quote(value)),
        );
        return None;
    }
    Some((at, token.col))
}

fn parse_map_bpm(
    attrs: &super::directives::AttrMap,
    unit: &Unit,
    collector: &mut Collector,
) -> Option<f64> {
    let Some((value, token)) = attrs.get("bpm") else {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%tempo is missing 'bpm='",
        );
        return None;
    };
    let Ok(bpm) = value.parse::<f64>() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("bpm {} is not a number", quote(value)),
        );
        return None;
    };
    if !bpm.is_finite() || bpm <= 0.0 {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("bpm must be a positive number; got {}", quote(value)),
        );
        return None;
    }
    Some(bpm)
}

fn parse_map_integer(
    attrs: &super::directives::AttrMap,
    unit: &Unit,
    kind: &str,
    key: &str,
    bounds: (i32, i32),
    collector: &mut Collector,
) -> Option<i32> {
    let Some((value, token)) = attrs.get(key) else {
        collector.add(
            Pos::new(unit.line, unit.col),
            format!("%{kind} is missing {key:?}"),
        );
        return None;
    };
    let Ok(number) = value.parse::<i32>() else {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{kind} {key} {} is not an integer", quote(value)),
        );
        return None;
    };
    let (low, high) = bounds;
    if number < low || number > high {
        collector.add(
            Pos::new(unit.line, token.col),
            format!("{kind} {key} must be {low}..{high}; got {number}"),
        );
        return None;
    }
    Some(number)
}

fn parse_tempo_event(
    unit: &Unit,
    collector: &mut Collector,
) -> Option<TempoEvent> {
    let attrs = collect_attrs(
        &unit.tokens[1..],
        "tempo",
        unit.line,
        TEMPO_ATTRS,
        collector,
    );
    let at = parse_map_at(&attrs, unit, "tempo", collector);
    let bpm = parse_map_bpm(&attrs, unit, collector);
    let (at, col) = at?;
    let bpm = bpm?;
    Some(TempoEvent {
        at,
        bpm,
        pos: Pos::new(unit.line, col),
    })
}

fn parse_marker_event(
    unit: &Unit,
    collector: &mut Collector,
) -> Option<MarkerEvent> {
    let mut at: Option<Fraction> = None;
    let mut at_col: Option<usize> = None;
    let mut text: Option<String> = None;
    let mut valid = true;
    for token in &unit.tokens[1..] {
        let pos = Pos::new(unit.line, token.col);
        if token.quoted {
            if text.is_some() {
                collector.add(pos, "duplicate marker text");
                valid = false;
            } else {
                text = Some(token.value.clone());
            }
            continue;
        }
        let Some(raw) = token.value.strip_prefix("at=") else {
            collector.add(
                pos,
                format!(
                    "unexpected %marker token {}; marker text must be double-quoted",
                    quote(&token.value)
                ),
            );
            valid = false;
            continue;
        };
        if at.is_some() {
            collector.add(pos, "duplicate 'at' attribute in %marker");
            valid = false;
            continue;
        }
        let Some(candidate) = Fraction::parse(raw).ok() else {
            collector.add(
                pos,
                format!("marker at {} is not a fraction", quote(raw)),
            );
            valid = false;
            continue;
        };
        if candidate.is_negative() {
            collector.add(
                pos,
                format!("marker at must be >= 0; got {}", quote(raw)),
            );
            valid = false;
            continue;
        }
        at = Some(candidate);
        at_col = Some(token.col);
    }
    if at.is_none() {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%marker is missing 'at='",
        );
        valid = false;
    }
    if text.is_none() {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%marker is missing a double-quoted text",
        );
        valid = false;
    }
    if !valid {
        return None;
    }
    Some(MarkerEvent {
        at: at?,
        text: text?,
        pos: Pos::new(unit.line, at_col?),
    })
}

fn parse_part_target(
    unit: &Unit,
    kind: &str,
    parts_by_name: &HashMap<String, usize>,
    collector: &mut Collector,
) -> Option<String> {
    if unit.tokens.len() < 2 {
        collector.add(
            Pos::new(unit.line, unit.col),
            format!("%{kind} is missing a part name"),
        );
        return None;
    }
    let token = &unit.tokens[1];
    if token.value.contains('=') {
        collector.add(
            Pos::new(unit.line, token.col),
            format!(
                "%{kind} is missing a part name; the first token must be a bare part name"
            ),
        );
        return None;
    }
    if !parts_by_name.contains_key(&token.value) {
        collector.add(
            Pos::new(unit.line, token.col),
            format!(
                "%{kind} references unknown part {}",
                quote(&token.value)
            ),
        );
        return None;
    }
    Some(token.value.clone())
}

fn parse_cc_event(
    unit: &Unit,
    parts_by_name: &HashMap<String, usize>,
    collector: &mut Collector,
) -> Option<(String, CCEvent)> {
    let part_name = parse_part_target(unit, "cc", parts_by_name, collector)?;
    let attrs = collect_attrs(
        &unit.tokens[2..],
        "cc",
        unit.line,
        CC_ATTRS,
        collector,
    );
    let at = parse_map_at(&attrs, unit, "cc", collector);
    let cc = match attrs.get("cc") {
        None => {
            collector.add(
                Pos::new(unit.line, unit.col),
                "%cc is missing 'cc='",
            );
            None
        }
        Some((value, token)) => match parse_cc(value) {
            Ok(cc) => Some(cc),
            Err(error) => {
                collector.add(Pos::new(unit.line, token.col), error.to_string());
                None
            }
        },
    };
    let value = parse_map_integer(&attrs, unit, "cc", "value", (0, 127), collector);
    let (at, col) = at?;
    let cc = cc?;
    let value = value?;
    Some((
        part_name,
        CCEvent {
            at,
            cc,
            value,
            pos: Pos::new(unit.line, col),
        },
    ))
}

fn parse_pitchbend_event(
    unit: &Unit,
    parts_by_name: &HashMap<String, usize>,
    collector: &mut Collector,
) -> Option<(String, PitchBendEvent)> {
    let part_name =
        parse_part_target(unit, "pitchbend", parts_by_name, collector)?;
    let attrs = collect_attrs(
        &unit.tokens[2..],
        "pitchbend",
        unit.line,
        PITCHBEND_ATTRS,
        collector,
    );
    let at = parse_map_at(&attrs, unit, "pitchbend", collector);
    let value = parse_map_integer(
        &attrs,
        unit,
        "pitchbend",
        "value",
        (-8192, 8191),
        collector,
    );
    let (at, col) = at?;
    let value = value?;
    Some((
        part_name,
        PitchBendEvent {
            at,
            value,
            pos: Pos::new(unit.line, col),
        },
    ))
}

/// Parse every `%timesig` unit; the timeline validates boundaries later.
pub(crate) fn parse_timesig_changes(
    units: &[Unit],
    collector: &mut Collector,
) -> Vec<TimeSigChange> {
    let mut changes = Vec::new();
    for unit in units {
        if unit.kind != UnitKind::Timesig {
            continue;
        }
        if let Some(change) = parse_timesig(unit, collector) {
            changes.push(change);
        }
    }
    changes
}

fn parse_ts_pair(
    value: &str,
    pos: Pos,
    collector: &mut Collector,
) -> Option<(i32, i32)> {
    let parts: Vec<&str> = value.split('/').collect();
    if parts.len() != 2 {
        collector.add(
            pos,
            format!("time signature {} must be <n>/<d>", quote(value)),
        );
        return None;
    }
    let (Ok(numerator), Ok(denominator)) =
        (parts[0].parse::<i32>(), parts[1].parse::<i32>())
    else {
        collector.add(
            pos,
            format!("time signature {} must be integer <n>/<d>", quote(value)),
        );
        return None;
    };
    if numerator <= 0 {
        collector.add(
            pos,
            format!("time signature numerator must be > 0; got {numerator}"),
        );
        return None;
    }
    if denominator <= 0 || denominator & (denominator - 1) != 0 {
        collector.add(
            pos,
            format!(
                "time signature denominator must be a power of two; got {denominator}"
            ),
        );
        return None;
    }
    Some((numerator, denominator))
}

fn parse_timesig(unit: &Unit, collector: &mut Collector) -> Option<TimeSigChange> {
    let mut at: Option<Fraction> = None;
    let mut at_col: Option<usize> = None;
    let mut signature: Option<(i32, i32)> = None;
    let mut valid = true;
    for token in &unit.tokens[1..] {
        let pos = Pos::new(unit.line, token.col);
        if let Some(raw) = token.value.strip_prefix("at=") {
            if at.is_some() {
                collector.add(pos, "duplicate 'at' attribute in %timesig");
                valid = false;
                continue;
            }
            let Some(candidate) = Fraction::parse(raw).ok() else {
                collector.add(
                    pos,
                    format!("timesig at {} is not a fraction", quote(raw)),
                );
                valid = false;
                continue;
            };
            if candidate.is_negative() {
                collector.add(
                    pos,
                    format!("timesig at must be >= 0; got {}", quote(raw)),
                );
                valid = false;
                continue;
            }
            at = Some(candidate);
            at_col = Some(token.col);
        } else if !token.value.contains('=') && token.value.contains('/') {
            if signature.is_some() {
                collector.add(pos, "duplicate time signature in %timesig");
                valid = false;
                continue;
            }
            signature = parse_ts_pair(&token.value, pos, collector);
            if signature.is_none() {
                valid = false;
            }
        } else {
            collector.add(
                pos,
                format!("unexpected %timesig token {}", quote(&token.value)),
            );
            valid = false;
        }
    }
    if at.is_none() {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%timesig is missing 'at='",
        );
        valid = false;
    }
    if signature.is_none() {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%timesig is missing a time signature <n>/<d>",
        );
        valid = false;
    }
    if !valid {
        return None;
    }
    let (numerator, denominator) = signature?;
    Some(TimeSigChange {
        at: at?,
        numerator,
        denominator,
        pos: Pos::new(unit.line, at_col?),
    })
}

/// Parse `%tempo`/`%marker`/`%cc`/`%pitchbend` into the score.
///
/// Events are appended in declaration order, duplicate identities are
/// collected errors that keep the first event, and every list is stably sorted
/// by position afterwards.
pub(crate) fn apply_timed_maps(
    units: &[Unit],
    score: &mut Score,
    collector: &mut Collector,
) {
    let parts_by_name: HashMap<String, usize> = score
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| (part.name.clone(), index))
        .collect();
    let mut tempo_seen: HashSet<Fraction> = HashSet::new();
    let mut marker_seen: HashSet<(Fraction, String)> = HashSet::new();
    let mut cc_seen: HashSet<(String, Fraction, i32)> = HashSet::new();
    let mut bend_seen: HashSet<(String, Fraction)> = HashSet::new();

    for unit in units {
        match unit.kind {
            UnitKind::Tempo => {
                let Some(event) = parse_tempo_event(unit, collector) else {
                    continue;
                };
                if !tempo_seen.insert(event.at) {
                    collector.add(
                        event.pos,
                        format!("duplicate %tempo at={}", event.at),
                    );
                    continue;
                }
                score.tempo.push(event);
            }
            UnitKind::Marker => {
                let Some(marker) = parse_marker_event(unit, collector) else {
                    continue;
                };
                let identity = (marker.at, marker.text.clone());
                if !marker_seen.insert(identity) {
                    collector.add(
                        marker.pos,
                        format!(
                            "duplicate %marker at={} text={}",
                            marker.at,
                            quote(&marker.text)
                        ),
                    );
                    continue;
                }
                score.markers.push(marker);
            }
            UnitKind::Cc => {
                let Some((part_name, event)) =
                    parse_cc_event(unit, &parts_by_name, collector)
                else {
                    continue;
                };
                let identity = (part_name.clone(), event.at, event.cc);
                if !cc_seen.insert(identity) {
                    collector.add(
                        event.pos,
                        format!(
                            "duplicate %cc for part {} at={} cc={}",
                            quote(&part_name),
                            event.at,
                            event.cc
                        ),
                    );
                    continue;
                }
                if let Some(index) = parts_by_name.get(&part_name) {
                    score.parts[*index].cc_events.push(event);
                }
            }
            UnitKind::Pitchbend => {
                let Some((part_name, bend)) =
                    parse_pitchbend_event(unit, &parts_by_name, collector)
                else {
                    continue;
                };
                let identity = (part_name.clone(), bend.at);
                if !bend_seen.insert(identity) {
                    collector.add(
                        bend.pos,
                        format!(
                            "duplicate %pitchbend for part {} at={}",
                            quote(&part_name),
                            bend.at
                        ),
                    );
                    continue;
                }
                if let Some(index) = parts_by_name.get(&part_name) {
                    score.parts[*index].pitchbends.push(bend);
                }
            }
            _ => {}
        }
    }

    score.tempo.sort_by_key(|event| event.at);
    score.markers.sort_by_key(|event| event.at);
    for part in &mut score.parts {
        part.cc_events.sort_by_key(|event| event.at);
        part.pitchbends.sort_by_key(|event| event.at);
    }
}
