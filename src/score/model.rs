//! ScoreScript v2 frozen shared model: data types and pure helpers.
//!
//! Every timing value is an exact [`Fraction`]; floating point appears only in
//! tempo (BPM), which is not musical time.

use std::collections::BTreeMap;
use std::fmt;

use super::fraction::Fraction;

pub const PPQ: i32 = 480;
pub const DEFAULT_VELOCITY: i32 = 96;

/// Aggregate of one or more positioned score diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreError {
    errors: Vec<String>,
}

impl ScoreError {
    pub fn new(errors: Vec<String>) -> Self {
        ScoreError { errors }
    }

    pub fn single(message: impl Into<String>) -> Self {
        ScoreError {
            errors: vec![message.into()],
        }
    }

    pub fn errors(&self) -> &[String] {
        &self.errors
    }
}

impl fmt::Display for ScoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.errors.len();
        if count == 1 {
            return f.write_str(&self.errors[0]);
        }
        writeln!(f, "{count} score errors:")?;
        for (index, error) in self.errors.iter().enumerate() {
            if index + 1 == count {
                write!(f, "  - {error}")?;
            } else {
                writeln!(f, "  - {error}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for ScoreError {}

impl From<super::fraction::FractionError> for ScoreError {
    fn from(value: super::fraction::FractionError) -> Self {
        ScoreError::single(value.to_string())
    }
}

/// Source position: 1-based line and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Self {
        Pos { line, col }
    }

    pub fn at(line: usize) -> Self {
        Pos { line, col: 1 }
    }
}

impl Default for Pos {
    fn default() -> Self {
        Pos { line: 1, col: 1 }
    }
}

/// Note articulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    None,
    Staccato,
    Tenuto,
    Accent,
    Marcato,
    Legato,
}

impl Art {
    /// Fraction of the written duration the note actually sounds.
    pub fn gate(self) -> Fraction {
        match self {
            Art::Staccato => Fraction::HALF,
            Art::Marcato => Fraction::THREE_FIFTHS,
            Art::None | Art::Tenuto | Art::Accent | Art::Legato => Fraction::ONE,
        }
    }

    /// Velocity added on top of the part velocity.
    pub fn velocity_bonus(self) -> i32 {
        match self {
            Art::Accent => 20,
            Art::Marcato => 30,
            Art::None | Art::Staccato | Art::Tenuto | Art::Legato => 0,
        }
    }
}

/// Simultaneously sounding pitches with one onset and articulation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteCluster {
    pub start: Fraction,
    pub duration: Fraction,
    pub pitches: Vec<i32>,
    pub velocity: Option<i32>,
    pub articulation: Art,
    pub tie: bool,
    pub pos: Pos,
    pub source: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoEvent {
    pub at: Fraction,
    pub bpm: f64,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSigEvent {
    pub at: Fraction,
    pub numerator: i32,
    pub denominator: i32,
    pub pos: Pos,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerEvent {
    pub at: Fraction,
    pub text: String,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CCEvent {
    pub at: Fraction,
    pub cc: i32,
    pub value: i32,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PitchBendEvent {
    pub at: Fraction,
    pub value: i32,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub index: i32,
    pub start: Fraction,
    pub end: Fraction,
    pub numerator: i32,
    pub denominator: i32,
}

/// A tick span occupied by one pitch on one MIDI channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
    pub pitch: i32,
    pub channel: i32,
    pub pos: Pos,
    pub part: String,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub program: Option<i32>,
    pub channel: i32,
    pub is_drums: bool,
    pub default_velocity: Option<i32>,
    pub volume: Option<i32>,
    pub pan: Option<i32>,
    pub reverb: Option<i32>,
    pub clusters: Vec<NoteCluster>,
    pub cc_events: Vec<CCEvent>,
    pub pitchbends: Vec<PitchBendEvent>,
    pub pos: Pos,
}

impl Part {
    pub fn new(name: impl Into<String>, program: Option<i32>, channel: i32) -> Self {
        Part {
            name: name.into(),
            program,
            channel,
            is_drums: false,
            default_velocity: None,
            volume: None,
            pan: None,
            reverb: None,
            clusters: Vec::new(),
            cc_events: Vec::new(),
            pitchbends: Vec::new(),
            pos: Pos::default(),
        }
    }

    /// Zero-based MIDI channel; drum parts land on channel 9.
    pub fn midi_channel(&self) -> i32 {
        if self.is_drums || self.channel == 10 {
            9
        } else {
            self.channel - 1
        }
    }

    /// Total number of sounding pitches across all clusters.
    pub fn note_count(&self) -> usize {
        self.clusters.iter().map(|cluster| cluster.pitches.len()).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub bpm: f64,
    pub time_signature: (i32, i32),
    pub ppq: i32,
    pub key: Option<String>,
    pub humanize_timing: Fraction,
    pub humanize_velocity: i32,
    pub seed: i64,
    pub pickup: Fraction,
    pub parts: Vec<Part>,
    pub tempo: Vec<TempoEvent>,
    pub timesig: Vec<TimeSigEvent>,
    pub markers: Vec<MarkerEvent>,
    pub bars: Vec<Bar>,
    pub warnings: Vec<String>,
}

impl Score {
    pub fn new(bpm: f64, time_signature: (i32, i32)) -> Self {
        Score {
            bpm,
            time_signature,
            ppq: PPQ,
            key: None,
            humanize_timing: Fraction::ZERO,
            humanize_velocity: 0,
            seed: 0,
            pickup: Fraction::ZERO,
            parts: Vec::new(),
            tempo: Vec::new(),
            timesig: Vec::new(),
            markers: Vec::new(),
            bars: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Total sounding pitches across every part.
    pub fn note_count(&self) -> usize {
        self.parts.iter().map(Part::note_count).sum()
    }

    /// Length of the score in ticks (0 when there is nothing to play).
    pub fn total_ticks(&self) -> i64 {
        let mut beats: Vec<Fraction> = self.bars.iter().map(|bar| bar.end).collect();
        for part in &self.parts {
            for cluster in &part.clusters {
                if let Ok(end) = cluster.start.checked_add(&cluster.duration) {
                    beats.push(end);
                }
            }
            for event in &part.cc_events {
                beats.push(event.at);
            }
            for event in &part.pitchbends {
                beats.push(event.at);
            }
        }
        for event in &self.tempo {
            beats.push(event.at);
        }
        for event in &self.timesig {
            beats.push(event.at);
        }
        for event in &self.markers {
            beats.push(event.at);
        }
        let mut maximum = 0;
        for beat in beats {
            maximum = maximum.max(beats_to_tick(&beat));
        }
        maximum
    }
}

impl Default for Score {
    fn default() -> Self {
        Score::new(120.0, (4, 4))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TieChain {
    pub members: Vec<NoteCluster>,
    pub start: Fraction,
    pub total_duration: Fraction,
    pub pitches: Vec<i32>,
    pub articulation: Art,
    pub velocity: Option<i32>,
}

fn position(pos: Pos) -> String {
    format!("line {}, col {}", pos.line, pos.col)
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn format_pitches(pitches: &[i32]) -> String {
    let members: Vec<String> = pitches.iter().map(i32::to_string).collect();
    format!("({})", members.join(", "))
}

fn sorted_pitches(pitches: &[i32]) -> Vec<i32> {
    let mut sorted = pitches.to_vec();
    sorted.sort_unstable();
    sorted
}

/// Round a Fraction half away from zero towards `+inf` (`floor(x + 1/2)`).
pub fn round_half_up(x: &Fraction) -> i64 {
    let rounded = x.round_half_up();
    match i64::try_from(rounded) {
        Ok(value) => value,
        Err(_) => {
            if rounded < 0 {
                i64::MIN
            } else {
                i64::MAX
            }
        }
    }
}

/// Convert a beat value to integer ticks at [`PPQ`].
pub fn beats_to_tick(beats: &Fraction) -> i64 {
    match beats.checked_mul(&Fraction::integer(i128::from(PPQ))) {
        Ok(scaled) => round_half_up(&scaled),
        Err(_) => {
            if beats.is_zero() {
                0
            } else if beats.is_positive() {
                i64::MAX
            } else {
                i64::MIN
            }
        }
    }
}

/// Collapse contiguous tied clusters into one [`TieChain`] each.
pub fn merge_tie_chains(clusters: &[NoteCluster]) -> Result<Vec<TieChain>, ScoreError> {
    let mut chains = Vec::new();
    let mut index = 0;
    while index < clusters.len() {
        let first = &clusters[index];
        let mut members = vec![first.clone()];
        let mut current = index;
        let mut cursor = index;
        while clusters[current].tie {
            let following_index = cursor + 1;
            if following_index >= clusters.len() {
                return Err(ScoreError::single(format!(
                    "{}: dangling tie on {}",
                    position(clusters[current].pos),
                    quote(&clusters[current].source)
                )));
            }
            let following = &clusters[following_index];
            if following.pitches.is_empty() {
                return Err(ScoreError::single(format!(
                    "{}: tie continues into a rest in {}",
                    position(following.pos),
                    quote(&following.source)
                )));
            }
            if sorted_pitches(&following.pitches)
                != sorted_pitches(&clusters[current].pitches)
            {
                return Err(ScoreError::single(format!(
                    "{}: tie pitch set {} does not match {} in {}",
                    position(following.pos),
                    format_pitches(&following.pitches),
                    format_pitches(&clusters[current].pitches),
                    quote(&following.source)
                )));
            }
            let expected = clusters[current]
                .start
                .checked_add(&clusters[current].duration)?;
            if following.start != expected {
                return Err(ScoreError::single(format!(
                    "{}: tie is not contiguous; expected beat {}, got {} in {}",
                    position(following.pos),
                    expected,
                    following.start,
                    quote(&following.source)
                )));
            }
            members.push(following.clone());
            current = following_index;
            cursor += 1;
        }

        let mut total_duration = Fraction::ZERO;
        for member in &members {
            total_duration = total_duration.checked_add(&member.duration)?;
        }

        chains.push(TieChain {
            members,
            start: first.start,
            total_duration,
            pitches: first.pitches.clone(),
            articulation: first.articulation,
            velocity: first.velocity,
        });
        index = cursor + 1;
    }
    Ok(chains)
}

fn group_spans(spans: &[Span]) -> BTreeMap<(i32, i32), Vec<&Span>> {
    let mut grouped: BTreeMap<(i32, i32), Vec<&Span>> = BTreeMap::new();
    for span in spans {
        grouped
            .entry((span.channel, span.pitch))
            .or_default()
            .push(span);
    }
    grouped
}

fn span_sort_key(span: &Span) -> (i64, i64, i64) {
    (span.start, span.end, span.seq)
}

/// Return positioned messages for every overlapping span pair.
pub fn overlap_errors(spans: &[Span]) -> Vec<String> {
    let mut errors = Vec::new();
    for ordered in group_spans(spans).values_mut() {
        ordered.sort_by_key(|span| span_sort_key(span));
        let mut leader: &Span = ordered[0];
        for span in ordered[1..].iter().copied() {
            if span.start < leader.end {
                errors.push(format!(
                    "{}: part {} overlaps part {} on channel {} pitch {} at beat {} (spans [{}, {}) and [{}, {}))",
                    position(span.pos),
                    quote(&span.part),
                    quote(&leader.part),
                    span.channel,
                    span.pitch,
                    span.start,
                    span.start,
                    span.end,
                    leader.start,
                    leader.end
                ));
            }
            if span.end > leader.end {
                leader = span;
            }
        }
    }
    errors
}

/// Shorten earlier spans so that same channel/pitch spans never overlap.
pub fn truncate_spans(spans: &[Span], drop_on_equal: bool) -> (Vec<Span>, Vec<String>) {
    let mut kept = Vec::new();
    let mut errors = Vec::new();
    for ordered in group_spans(spans).values_mut() {
        ordered.sort_by_key(|span| span_sort_key(span));
        let mut kept_group: Vec<Span> = Vec::new();
        for span in ordered.iter().copied() {
            if let Some(previous) = kept_group.last() {
                if span.start < previous.end {
                    if span.start == previous.start {
                        if drop_on_equal {
                            kept_group.pop();
                        } else {
                            errors.push(format!(
                                "{}: part {} shares onset beat {} with part {} on channel {} pitch {}",
                                position(span.pos),
                                quote(&span.part),
                                span.start,
                                quote(&previous.part),
                                span.channel,
                                span.pitch
                            ));
                            continue;
                        }
                    } else {
                        let mut truncated = previous.clone();
                        truncated.end = span.start;
                        kept_group.pop();
                        if truncated.end > truncated.start {
                            kept_group.push(truncated);
                        }
                    }
                }
            }
            if span.end > span.start {
                kept_group.push(Span::clone(span));
            }
        }
        kept.extend(kept_group);
    }
    (kept, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frac(text: &str) -> Fraction {
        Fraction::parse(text).unwrap()
    }

    fn cluster(start: &str, duration: &str, pitches: &[i32], tie: bool) -> NoteCluster {
        NoteCluster {
            start: frac(start),
            duration: frac(duration),
            pitches: pitches.to_vec(),
            velocity: None,
            articulation: Art::None,
            tie,
            pos: Pos::at(1),
            source: "test".to_string(),
        }
    }

    fn span(start: i64, end: i64, pitch: i32, seq: i64) -> Span {
        Span {
            start,
            end,
            pitch,
            channel: 0,
            pos: Pos::at(1),
            part: "piano".to_string(),
            seq,
        }
    }

    #[test]
    fn score_error_display_matches_reference() {
        let single = ScoreError::single("boom");
        assert_eq!(single.to_string(), "boom");
        let multi = ScoreError::new(vec!["a".to_string(), "b".to_string()]);
        assert_eq!(multi.to_string(), "2 score errors:\n  - a\n  - b");
    }

    #[test]
    fn art_gate_and_bonus() {
        assert_eq!(Art::Staccato.gate(), frac("1/2"));
        assert_eq!(Art::Marcato.gate(), frac("3/5"));
        assert_eq!(Art::None.gate(), Fraction::ONE);
        assert_eq!(Art::Accent.velocity_bonus(), 20);
        assert_eq!(Art::Marcato.velocity_bonus(), 30);
        assert_eq!(Art::Legato.velocity_bonus(), 0);
    }

    #[test]
    fn beats_and_ticks_round_half_up() {
        assert_eq!(beats_to_tick(&frac("0.5")), 240);
        assert_eq!(beats_to_tick(&frac("1/3")), 160);
        assert_eq!(beats_to_tick(&frac("1/480")), 1);
        assert_eq!(beats_to_tick(&Fraction::ZERO), 0);
        assert_eq!(round_half_up(&frac("1/2")), 1);
        assert_eq!(round_half_up(&frac("-1/2")), 0);
    }

    #[test]
    fn part_channels_and_note_count() {
        let mut melodic = Part::new("piano", Some(0), 1);
        assert_eq!(melodic.midi_channel(), 0);
        melodic.clusters.push(cluster("0", "1", &[60, 64], false));
        assert_eq!(melodic.note_count(), 2);

        let mut drums = Part::new("kit", None, 10);
        drums.is_drums = true;
        assert_eq!(drums.midi_channel(), 9);
        assert_eq!(Part::new("other", Some(0), 10).midi_channel(), 9);
    }

    #[test]
    fn merges_contiguous_ties() {
        let clusters = vec![
            cluster("0", "1", &[60, 64], true),
            cluster("1", "2", &[64, 60], false),
        ];
        let chains = merge_tie_chains(&clusters).unwrap();
        assert_eq!(chains.len(), 1);
        assert_eq!(chains[0].total_duration, frac("3"));
        assert_eq!(chains[0].members.len(), 2);
        assert_eq!(chains[0].pitches, vec![60, 64]);
    }

    #[test]
    fn rejects_broken_ties() {
        let dangling = vec![cluster("0", "1", &[60], true)];
        assert!(merge_tie_chains(&dangling).is_err());

        let rest = vec![
            cluster("0", "1", &[60], true),
            cluster("1", "1", &[], false),
        ];
        assert!(merge_tie_chains(&rest).is_err());

        let mismatch = vec![
            cluster("0", "1", &[60], true),
            cluster("1", "1", &[62], false),
        ];
        assert!(merge_tie_chains(&mismatch).is_err());

        let gap = vec![
            cluster("0", "1", &[60], true),
            cluster("2", "1", &[60], false),
        ];
        assert!(merge_tie_chains(&gap).is_err());
    }

    #[test]
    fn overlap_detection_allows_touching_spans() {
        let touching = vec![span(0, 100, 60, 0), span(100, 200, 60, 1)];
        assert!(overlap_errors(&touching).is_empty());

        let overlapping = vec![span(0, 150, 60, 0), span(100, 200, 60, 1)];
        let errors = overlap_errors(&overlapping);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("overlaps"));
        assert!(errors[0].contains("pitch 60"));
    }

    #[test]
    fn truncates_earlier_spans() {
        let spans = vec![span(0, 200, 60, 0), span(100, 300, 60, 1)];
        let (kept, errors) = truncate_spans(&spans, false);
        assert!(errors.is_empty());
        assert_eq!(kept.len(), 2);
        assert_eq!((kept[0].start, kept[0].end), (0, 100));
        assert_eq!((kept[1].start, kept[1].end), (100, 300));
    }

    #[test]
    fn truncate_drops_earlier_same_onset_span_when_requested() {
        let spans = vec![span(0, 100, 60, 0), span(0, 100, 60, 1)];
        let (kept, errors) = truncate_spans(&spans, true);
        assert!(errors.is_empty());
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].seq, 1);
    }

    #[test]
    fn score_totals() {
        let mut score = Score::new(120.0, (4, 4));
        let mut part = Part::new("piano", Some(0), 1);
        part.clusters.push(cluster("0", "1", &[60, 64], false));
        part.clusters.push(cluster("2", "1", &[67], false));
        score.parts.push(part);
        assert_eq!(score.note_count(), 3);
        assert_eq!(score.total_ticks(), 1440);

        let empty = Score::new(120.0, (4, 4));
        assert_eq!(empty.total_ticks(), 0);
    }
}
