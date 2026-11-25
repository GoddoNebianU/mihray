//! `%notes` token grammar, `%def` expansion and the time-signature timeline.

use std::collections::{BTreeMap, HashMap};

use super::super::fraction::Fraction;
use super::super::instruments::parse_velocity;
use super::super::model::{
    Art, Bar, NoteCluster, Pos, Score, ScoreError, Span, TimeSigEvent,
    beats_to_tick, merge_tie_chains, overlap_errors, round_half_up,
};
use super::super::pitch::parse_pitch;
use super::maps::parse_timesig_changes;
use super::scan::{strip_comment, Unit, UnitKind};
use super::{quote, Collector, TimeSigChange};

/// One note token from a `%notes` body with its 1-based position.
#[derive(Clone, Debug)]
struct BodyToken {
    value: String,
    pos: Pos,
}

/// Tokens belonging to one bar slot between `|` markers.
#[derive(Clone, Debug)]
struct Segment {
    tokens: Vec<BodyToken>,
    pos: Pos,
}

/// A fully validated `head:duration[modifiers]` token.
#[derive(Clone, Debug)]
struct TokenSpec {
    duration: Fraction,
    pitches: Vec<i32>,
    velocity: Option<i32>,
    articulation: Art,
    tie: bool,
    has_velocity: bool,
    has_articulation: bool,
}

impl TokenSpec {
    fn is_rest(&self) -> bool {
        self.pitches.is_empty()
    }
}

/// A validated `%def` body split into whole-bar segments.
#[derive(Clone, Debug)]
struct Def {
    segments: Vec<Segment>,
}

fn art_by_name(name: &str) -> Option<Art> {
    match name {
        "staccato" => Some(Art::Staccato),
        "tenuto" => Some(Art::Tenuto),
        "accent" => Some(Art::Accent),
        "marcato" => Some(Art::Marcato),
        "legato" => Some(Art::Legato),
        _ => None,
    }
}

fn is_modifier(ch: char) -> bool {
    matches!(ch, '@' | '!' | '~')
}

fn is_name(text: &str) -> bool {
    let mut bytes = text.bytes();
    match bytes.next() {
        Some(first) if first == b'_' || first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    bytes.all(|byte| byte == b'_' || byte.is_ascii_alphanumeric())
}

/// Split one body line into tokens and `|` markers (`None`).
fn split_line_events(code: &str, line_no: usize) -> Vec<(Option<String>, Pos)> {
    let chars: Vec<char> = code.chars().collect();
    let length = chars.len();
    let mut events = Vec::new();
    let mut index = 0usize;
    while index < length {
        if chars[index].is_whitespace() {
            index += 1;
            continue;
        }
        if chars[index] == '|' {
            events.push((None, Pos::new(line_no, index + 1)));
            index += 1;
            continue;
        }
        let start = index;
        while index < length
            && !chars[index].is_whitespace()
            && chars[index] != '|'
        {
            index += 1;
        }
        events.push((
            Some(chars[start..index].iter().collect()),
            Pos::new(line_no, start + 1),
        ));
    }
    events
}

/// Flatten a `%notes` body into bar slots, dropping edge `|` markers.
fn bar_segments(unit: &Unit) -> Result<Vec<Segment>, ScoreError> {
    let mut events: Vec<(Option<String>, Pos)> = Vec::new();
    for (line_no, raw) in &unit.body {
        let code = strip_comment(raw, *line_no)?;
        events.extend(split_line_events(&code, *line_no));
    }

    struct RawSegment {
        tokens: Vec<BodyToken>,
        pos: Pos,
    }
    let mut raw_segments: Vec<RawSegment> = Vec::new();
    let mut current: Vec<BodyToken> = Vec::new();
    let mut first_pos: Option<Pos> = None;
    let mut last_pos = Pos::new(unit.line, unit.col);
    for (value, pos) in events.iter() {
        match value {
            None => {
                raw_segments.push(RawSegment {
                    tokens: std::mem::take(&mut current),
                    pos: first_pos.take().unwrap_or(*pos),
                });
                last_pos = *pos;
            }
            Some(value) => {
                if first_pos.is_none() {
                    first_pos = Some(*pos);
                }
                current.push(BodyToken {
                    value: value.clone(),
                    pos: *pos,
                });
            }
        }
    }
    raw_segments.push(RawSegment {
        tokens: current,
        pos: first_pos.unwrap_or(last_pos),
    });

    let had_marker = events.iter().any(|(value, _)| value.is_none());
    if had_marker && raw_segments.first().is_some_and(|s| s.tokens.is_empty()) {
        raw_segments.remove(0);
    }
    if had_marker && raw_segments.last().is_some_and(|s| s.tokens.is_empty()) {
        raw_segments.pop();
    }
    if !had_marker
        && raw_segments.len() == 1
        && raw_segments[0].tokens.is_empty()
    {
        return Ok(Vec::new());
    }
    Ok(raw_segments
        .into_iter()
        .map(|segment| Segment {
            tokens: segment.tokens,
            pos: segment.pos,
        })
        .collect())
}

/// Parse a rest, single pitch or chord; return `(pitches, is_rest)`.
fn parse_head(
    head: &str,
    pos: Pos,
    is_drums: bool,
    collector: &mut Collector,
) -> Option<(Vec<i32>, bool)> {
    if head.eq_ignore_ascii_case("r") {
        return Some((Vec::new(), true));
    }
    let chars: Vec<char> = head.chars().collect();
    if chars.first() == Some(&'[') || chars.last() == Some(&']') {
        if chars.len() < 2
            || chars.first() != Some(&'[')
            || chars.last() != Some(&']')
        {
            collector.add(
                pos,
                format!("malformed chord {}; expected [pitch,...]", quote(head)),
            );
            return None;
        }
        let inner: String = chars[1..chars.len() - 1].iter().collect();
        if inner.is_empty() {
            collector.add(pos, format!("empty chord {}", quote(head)));
            return None;
        }
        let mut pitches = Vec::new();
        let mut spellings: HashMap<i32, String> = HashMap::new();
        let mut valid = true;
        for item in inner.split(',') {
            if item.is_empty() {
                collector.add(
                    pos,
                    format!("empty chord member in {}", quote(head)),
                );
                valid = false;
                continue;
            }
            if item.eq_ignore_ascii_case("r") {
                collector.add(
                    pos,
                    format!("rest 'r' is not allowed in chord {}", quote(head)),
                );
                valid = false;
                continue;
            }
            let midi = match parse_pitch(item, is_drums) {
                Ok(midi) => midi,
                Err(error) => {
                    collector.add(pos, error.to_string());
                    valid = false;
                    continue;
                }
            };
            if let Some(previous) = spellings.get(&midi) {
                collector.add(
                    pos,
                    format!(
                        "chord {} has duplicate pitch: {} and {} both map to MIDI {midi}",
                        quote(head),
                        quote(previous),
                        quote(item)
                    ),
                );
                valid = false;
                continue;
            }
            spellings.insert(midi, item.to_string());
            pitches.push(midi);
        }
        if !valid {
            return None;
        }
        return Some((pitches, false));
    }
    match parse_pitch(head, is_drums) {
        Ok(midi) => Some((vec![midi], false)),
        Err(error) => {
            collector.add(pos, error.to_string());
            None
        }
    }
}

fn parse_duration(
    text: &str,
    pos: Pos,
    collector: &mut Collector,
) -> Option<Fraction> {
    if text.is_empty() {
        collector.add(pos, "missing duration; expected <head>:<duration>");
        return None;
    }
    let Ok(duration) = Fraction::parse(text) else {
        collector.add(pos, format!("invalid duration {}", quote(text)));
        return None;
    };
    if !duration.is_positive() {
        collector.add(pos, format!("duration must be > 0; got {}", quote(text)));
        return None;
    }
    Some(duration)
}

/// Parse `@vel` / `!art` / `~` in canonical order.
fn parse_modifiers(
    text: &str,
    pos: Pos,
    collector: &mut Collector,
) -> (Option<i32>, Art, bool, bool, bool) {
    let chars: Vec<char> = text.chars().collect();
    let length = chars.len();
    let mut velocity = None;
    let mut articulation = Art::None;
    let mut tie = false;
    let mut has_velocity = false;
    let mut has_articulation = false;
    let mut seen_velocity = false;
    let mut seen_articulation = false;
    let mut seen_tie = false;
    let mut rank = 0usize;
    let mut index = 0usize;
    while index < length {
        let ch = chars[index];
        if !is_modifier(ch) {
            collector.add(
                pos,
                format!(
                    "unexpected character {ch:?} in modifiers {}",
                    quote(text)
                ),
            );
            break;
        }
        let mut end = index + 1;
        while end < length && !is_modifier(chars[end]) {
            end += 1;
        }
        let payload: String = chars[index + 1..end].iter().collect();
        match ch {
            '@' => {
                if seen_velocity {
                    collector.add(
                        pos,
                        format!("duplicate @ velocity modifier in {}", quote(text)),
                    );
                } else if rank > 1 {
                    collector.add(
                        pos,
                        format!(
                            "misordered modifier @velocity in {}; expected @ then ! then ~",
                            quote(text)
                        ),
                    );
                } else {
                    has_velocity = true;
                    if payload.is_empty() {
                        collector.add(pos, "missing velocity after '@'");
                    } else {
                        match parse_velocity(&payload) {
                            Ok(value) => velocity = Some(value),
                            Err(error) => collector.add(pos, error.to_string()),
                        }
                    }
                }
                seen_velocity = true;
                rank = rank.max(1);
            }
            '!' => {
                if seen_articulation {
                    collector.add(
                        pos,
                        format!(
                            "duplicate ! articulation modifier in {}",
                            quote(text)
                        ),
                    );
                } else if rank > 2 {
                    collector.add(
                        pos,
                        format!(
                            "misordered modifier !articulation in {}; expected @ then ! then ~",
                            quote(text)
                        ),
                    );
                } else {
                    has_articulation = true;
                    match art_by_name(&payload) {
                        Some(art) => articulation = art,
                        None => collector.add(
                            pos,
                            format!(
                                "unknown articulation {} in {}",
                                quote(&payload),
                                quote(text)
                            ),
                        ),
                    }
                }
                seen_articulation = true;
                rank = rank.max(2);
            }
            _ => {
                if !payload.is_empty() {
                    collector.add(
                        pos,
                        format!(
                            "unexpected text {} after tie marker '~'",
                            quote(&payload)
                        ),
                    );
                } else if seen_tie {
                    collector.add(
                        pos,
                        format!("duplicate tie marker '~' in {}", quote(text)),
                    );
                } else {
                    tie = true;
                }
                seen_tie = true;
                rank = rank.max(3);
            }
        }
        index = end;
    }
    (
        velocity,
        articulation,
        tie,
        has_velocity,
        has_articulation,
    )
}

/// Parse one `head:duration[modifiers]` token.
fn parse_token(
    token: &BodyToken,
    is_drums: bool,
    collector: &mut Collector,
) -> Option<TokenSpec> {
    let value = &token.value;
    let pos = token.pos;
    let Some(colon) = value.find(':') else {
        collector.add(
            pos,
            format!("malformed note token {}; expected head:duration", quote(value)),
        );
        return None;
    };
    let head = &value[..colon];
    let rest = &value[colon + 1..];
    let cut = rest
        .char_indices()
        .find(|(_, ch)| is_modifier(*ch))
        .map(|(index, _)| index)
        .unwrap_or(rest.len());
    let (pitches, is_rest) = parse_head(head, pos, is_drums, collector)?;
    let duration = parse_duration(&rest[..cut], pos, collector)?;
    let modifier_text = &rest[cut..];
    if is_rest && !modifier_text.is_empty() {
        collector.add(
            pos,
            format!("rest {} may not carry a modifier (@, !, ~)", quote(value)),
        );
        return Some(TokenSpec {
            duration,
            pitches: Vec::new(),
            velocity: None,
            articulation: Art::None,
            tie: false,
            has_velocity: false,
            has_articulation: false,
        });
    }
    let (velocity, articulation, tie, has_velocity, has_articulation) =
        parse_modifiers(modifier_text, pos, collector);
    Some(TokenSpec {
        duration,
        pitches,
        velocity,
        articulation,
        tie,
        has_velocity,
        has_articulation,
    })
}

/// Per-part bar cursor and pending tie that survive across blocks.
#[derive(Default)]
struct PartNotesState {
    bar_index: i32,
    pending_tie: bool,
}

/// Turn one bar slot's tokens into clusters, validating the bar sum.
fn consume_segment(
    segment: &Segment,
    bar_index: &mut i32,
    pending_tie: &mut bool,
    is_drums: bool,
    clusters: &mut Vec<NoteCluster>,
    grid: &mut TimelineGrid,
    collector: &mut Collector,
) -> Result<(), ScoreError> {
    let index = *bar_index;
    *bar_index += 1;
    let capacity = grid.capacity(index);
    if segment.tokens.is_empty() {
        collector.add(
            segment.pos,
            format!(
                "bar {} is empty; expected {} beats of notes between '|' markers",
                index + 1,
                capacity
            ),
        );
        return Ok(());
    }
    let bar_start = grid.start(index);
    let mut cursor = Fraction::ZERO;
    let mut total = Fraction::ZERO;
    let mut had_error = false;
    for token in &segment.tokens {
        let Some(spec) = parse_token(token, is_drums, collector) else {
            had_error = true;
            continue;
        };
        total = total.checked_add(&spec.duration)?;
        let start = bar_start + cursor;
        if spec.is_rest() {
            *pending_tie = false;
            clusters.push(NoteCluster {
                start,
                duration: spec.duration,
                pitches: Vec::new(),
                velocity: None,
                articulation: Art::None,
                tie: false,
                pos: token.pos,
                source: token.value.clone(),
            });
        } else {
            if *pending_tie && (spec.has_velocity || spec.has_articulation) {
                collector.add(
                    token.pos,
                    format!(
                        "tie continuation {} must not carry a velocity or articulation modifier",
                        quote(&token.value)
                    ),
                );
            }
            clusters.push(NoteCluster {
                start,
                duration: spec.duration,
                pitches: spec.pitches,
                velocity: spec.velocity,
                articulation: spec.articulation,
                tie: spec.tie,
                pos: token.pos,
                source: token.value.clone(),
            });
            *pending_tie = spec.tie;
        }
        cursor = cursor.checked_add(&spec.duration)?;
    }
    if had_error {
        return Ok(());
    }
    if total != capacity {
        collector.add(
            segment.pos,
            format!(
                "bar {} sums to {} but capacity is {}",
                index + 1,
                total,
                capacity
            ),
        );
    }
    Ok(())
}

fn parse_def_name(unit: &Unit, collector: &mut Collector) -> Option<String> {
    if unit.tokens.len() < 2 {
        collector.add(
            Pos::new(unit.line, unit.col),
            "%def is missing a definition name",
        );
        return None;
    }
    if unit.tokens.len() > 2 {
        collector.add(
            Pos::new(unit.line, unit.tokens[2].col),
            "%def accepts exactly one definition name",
        );
        return None;
    }
    let token = &unit.tokens[1];
    if !is_name(&token.value) {
        collector.add(
            Pos::new(unit.line, token.col),
            format!(
                "invalid definition name {}; expected [A-Za-z_][A-Za-z0-9_]*",
                quote(&token.value)
            ),
        );
        return None;
    }
    Some(token.value.clone())
}

/// Collect every global `%def` before notes are expanded.
fn parse_defs(
    units: &[Unit],
    collector: &mut Collector,
) -> Result<BTreeMap<String, Def>, ScoreError> {
    let mut defs = BTreeMap::new();
    let mut seen: HashMap<String, ()> = HashMap::new();
    for unit in units {
        if unit.kind != UnitKind::Def {
            continue;
        }
        let Some(name) = parse_def_name(unit, collector) else {
            continue;
        };
        let pos = Pos::new(unit.line, unit.col);
        if seen.insert(name.clone(), ()).is_some() {
            collector.add(
                pos,
                format!("duplicate definition name {}", quote(&name)),
            );
            continue;
        }
        let segments = bar_segments(unit)?;
        let mut valid = !segments.is_empty();
        if segments.is_empty() {
            collector.add(pos, format!("definition {} is empty", quote(&name)));
        }
        for segment in &segments {
            if segment.tokens.is_empty() {
                collector.add(
                    segment.pos,
                    format!("definition {} has an empty bar", quote(&name)),
                );
                valid = false;
                continue;
            }
            for token in &segment.tokens {
                if token.value.starts_with('$') {
                    collector.add(
                        token.pos,
                        format!(
                            "nested definition reference {} is not allowed inside a definition",
                            quote(&token.value)
                        ),
                    );
                    valid = false;
                }
            }
        }
        if valid {
            defs.insert(name, Def { segments });
        }
    }
    Ok(defs)
}

fn parse_def_ref(value: &str) -> Option<(String, usize)> {
    let rest = value.strip_prefix('$')?;
    let (name, count) = match rest.split_once('*') {
        Some((name, count)) => (name, Some(count)),
        None => (rest, None),
    };
    if !is_name(name) {
        return None;
    }
    let count = match count {
        None => 1,
        Some(text) => {
            if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            text.parse::<usize>().ok()?
        }
    };
    Some((name.to_string(), count))
}

/// Replace whole-bar `$name`/`$name*N` slots with definition bars.
fn expand_defs(
    segments: Vec<Segment>,
    defs: &BTreeMap<String, Def>,
    collector: &mut Collector,
) -> Vec<Segment> {
    let mut expanded = Vec::new();
    for segment in segments {
        let has_reference = segment
            .tokens
            .iter()
            .any(|token| token.value.starts_with('$'));
        if !has_reference {
            expanded.push(segment);
            continue;
        }
        if segment.tokens.len() != 1 {
            collector.add(
                segment.pos,
                "definition reference must occupy a whole bar",
            );
            continue;
        }
        let token = &segment.tokens[0];
        let Some((name, count)) = parse_def_ref(&token.value) else {
            collector.add(
                token.pos,
                format!(
                    "invalid definition reference {}",
                    quote(&token.value)
                ),
            );
            continue;
        };
        if count < 1 {
            collector.add(token.pos, "definition repeat count must be >= 1");
            continue;
        }
        let Some(definition) = defs.get(&name) else {
            collector.add(
                token.pos,
                format!("reference to undefined definition {}", quote(&name)),
            );
            continue;
        };
        for _ in 0..count {
            for body_segment in &definition.segments {
                expanded.push(Segment {
                    tokens: body_segment
                        .tokens
                        .iter()
                        .map(|body| BodyToken {
                            value: body.value.clone(),
                            pos: token.pos,
                        })
                        .collect(),
                    pos: token.pos,
                });
            }
        }
    }
    expanded
}

/// Bar grid driven by a sorted sequence of time-signature changes.
struct TimelineGrid {
    pickup: Fraction,
    starts: Vec<Fraction>,
    caps: Vec<Fraction>,
    sigs: Vec<(i32, i32)>,
    next_start: Fraction,
    tail_sig: (i32, i32),
}

impl TimelineGrid {
    fn new(
        initial: (i32, i32),
        pickup: Fraction,
        changes: &[TimeSigChange],
        collector: &mut Collector,
    ) -> Self {
        let mut grid = TimelineGrid {
            pickup,
            starts: Vec::new(),
            caps: Vec::new(),
            sigs: Vec::new(),
            next_start: Fraction::ZERO,
            tail_sig: initial,
        };
        let mut active = initial;
        for change in changes {
            loop {
                grid.append(active);
                let bar_start = *grid.starts.last().expect("bar start");
                let bar_end = grid.next_start;
                if bar_end == change.at {
                    active = (change.numerator, change.denominator);
                    break;
                }
                if bar_end > change.at {
                    collector.add(
                        change.pos,
                        format!(
                            "%timesig at={} is not on a bar boundary; nearest boundaries are beat {} and beat {}",
                            change.at, bar_start, bar_end
                        ),
                    );
                    active = (change.numerator, change.denominator);
                    break;
                }
            }
        }
        grid.tail_sig = active;
        grid
    }

    fn append(&mut self, signature: (i32, i32)) {
        let index = self.starts.len();
        let capacity = if index == 0 && self.pickup.is_positive() {
            self.pickup
        } else {
            Fraction::new(
                i128::from(signature.0) * 4,
                i128::from(signature.1),
            )
            .expect("time-signature denominator is non-zero")
        };
        self.starts.push(self.next_start);
        self.caps.push(capacity);
        self.sigs.push(signature);
        self.next_start = self
            .next_start
            .checked_add(&capacity)
            .expect("timeline overflow");
    }

    fn ensure(&mut self, count: usize) {
        while self.starts.len() < count {
            self.append(self.tail_sig);
        }
    }

    fn capacity(&mut self, index: i32) -> Fraction {
        self.ensure(index as usize + 1);
        self.caps[index as usize]
    }

    fn start(&mut self, index: i32) -> Fraction {
        self.ensure(index as usize + 1);
        self.starts[index as usize]
    }

    fn bars(&mut self, count: i32) -> Vec<Bar> {
        self.ensure(count as usize);
        (0..count)
            .map(|index| {
                let slot = index as usize;
                Bar {
                    index,
                    start: self.starts[slot],
                    end: self.starts[slot] + self.caps[slot],
                    numerator: self.sigs[slot].0,
                    denominator: self.sigs[slot].1,
                }
            })
            .collect()
    }
}

/// Validate events and build the pickup-aware dynamic bar grid.
fn build_timeline(
    score: &mut Score,
    changes: Vec<TimeSigChange>,
    collector: &mut Collector,
) -> TimelineGrid {
    let mut unique: Vec<TimeSigChange> = Vec::new();
    let mut seen: HashMap<Fraction, usize> = HashMap::new();
    for change in changes {
        if seen.contains_key(&change.at) {
            collector.add(
                change.pos,
                format!("duplicate %timesig at={}", change.at),
            );
            continue;
        }
        seen.insert(change.at, unique.len());
        unique.push(change);
    }
    unique.sort_by(|left, right| left.at.cmp(&right.at));

    let zero = seen.get(&Fraction::ZERO).copied();
    let initial = match zero {
        Some(index) => {
            let signature = (unique[index].numerator, unique[index].denominator);
            score.time_signature = signature;
            signature
        }
        None => score.time_signature,
    };

    score.timesig = unique
        .iter()
        .map(|change| TimeSigEvent {
            at: change.at,
            numerator: change.numerator,
            denominator: change.denominator,
            pos: change.pos,
        })
        .collect();

    if score.pickup.is_positive() {
        let base_zero = Fraction::new(
            i128::from(initial.0) * 4,
            i128::from(initial.1),
        )
        .expect("time-signature denominator is non-zero");
        if score.pickup >= base_zero {
            let pos = zero
                .map(|index| unique[index].pos)
                .unwrap_or_else(|| Pos::new(1, 1));
            collector.add(
                pos,
                format!(
                    "pickup {} must be shorter than the bar capacity {}",
                    score.pickup, base_zero
                ),
            );
        }
    }

    let later: Vec<TimeSigChange> = unique
        .into_iter()
        .filter(|change| change.at.is_positive())
        .collect();
    TimelineGrid::new(initial, score.pickup, &later, collector)
}

/// Parse defs, build the timeline grid, then expand `%notes` bodies.
pub(crate) fn apply_notes(
    units: &[Unit],
    score: &mut Score,
    collector: &mut Collector,
) -> Result<(), ScoreError> {
    let defs = parse_defs(units, collector)?;
    let changes = parse_timesig_changes(units, collector);
    let mut grid = build_timeline(score, changes, collector);

    let parts_by_name: HashMap<String, (usize, bool)> = score
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| (part.name.clone(), (index, part.is_drums)))
        .collect();
    let mut states: HashMap<usize, PartNotesState> = HashMap::new();

    for unit in units {
        if unit.kind != UnitKind::Notes {
            continue;
        }
        if unit.tokens.len() < 2 {
            collector.add(
                Pos::new(unit.line, unit.col),
                "%notes is missing a part name",
            );
            continue;
        }
        if unit.tokens.len() > 2 {
            collector.add(
                Pos::new(unit.line, unit.tokens[2].col),
                "%notes accepts exactly one part name",
            );
            continue;
        }
        let name = &unit.tokens[1].value;
        let Some((index, is_drums)) = parts_by_name.get(name).copied() else {
            collector.add(
                Pos::new(unit.line, unit.tokens[1].col),
                format!("%notes references unknown part {}", quote(name)),
            );
            continue;
        };
        let segments = expand_defs(bar_segments(unit)?, &defs, collector);
        let state = states.entry(index).or_default();
        for segment in &segments {
            consume_segment(
                segment,
                &mut state.bar_index,
                &mut state.pending_tie,
                is_drums,
                &mut score.parts[index].clusters,
                &mut grid,
                collector,
            )?;
        }
    }

    let max_bars = states.values().map(|state| state.bar_index).max().unwrap_or(0);
    score.bars = grid.bars(max_bars);

    for part in &score.parts {
        if let Err(error) = merge_tie_chains(&part.clusters) {
            for message in error.errors() {
                collector.add_raw(message.clone());
            }
        }
    }
    Ok(())
}

/// Detect same-channel/pitch span overlaps after all notes are known.
pub(crate) fn validate_overlaps(
    score: &Score,
    collector: &mut Collector,
    lenient: bool,
) {
    if lenient {
        return;
    }
    let mut spans: Vec<Span> = Vec::new();
    let mut seq = 0i64;
    for part in &score.parts {
        let Ok(chains) = merge_tie_chains(&part.clusters) else {
            continue;
        };
        let channel = part.midi_channel();
        for chain in chains {
            if chain.pitches.is_empty() {
                continue;
            }
            let on = beats_to_tick(&chain.start);
            let musical_end =
                beats_to_tick(&(chain.start + chain.total_duration));
            let gated = Fraction::integer(i128::from(musical_end - on))
                * chain.articulation.gate();
            let sounding = round_half_up(&gated).max(1);
            let pos = chain.members[0].pos;
            for pitch in &chain.pitches {
                spans.push(Span {
                    start: on,
                    end: on + sounding,
                    pitch: *pitch,
                    channel,
                    pos,
                    part: part.name.clone(),
                    seq,
                });
                seq += 1;
            }
        }
    }
    for message in overlap_errors(&spans) {
        collector.add_raw(message);
    }
}
