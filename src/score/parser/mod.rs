//! ScoreScript v2 text parser: directives, notes and timed maps.
//!
//! Timing is always an exact [`Fraction`]; floating point only appears in tempo
//! (`bpm`).  The parser resolves `%score`, `%part`, `%def`/`$name` expansion,
//! `%notes` bodies, the dynamic `%timesig` timeline, the
//! `%tempo`/`%marker`/`%cc`/`%pitchbend` timed maps, and final overlap
//! validation.
//!
//! The public surface is [`parse_score`] and [`parse_score_file`].

use std::path::Path;

use super::fraction::Fraction;
use super::model::{Pos, Score, ScoreError};

pub(crate) mod directives;
pub(crate) mod maps;
pub(crate) mod notes;
pub(crate) mod scan;

/// Diagnostics are aggregated up to this many entries.
const MAX_COLLECTED_ERRORS: usize = 20;

/// Collects positioned diagnostics and caps the aggregate at
/// [`MAX_COLLECTED_ERRORS`].
pub(crate) struct Collector {
    errors: Vec<String>,
}

impl Collector {
    pub(crate) fn new() -> Self {
        Collector { errors: Vec::new() }
    }

    /// Record a non-fatal diagnostic; silently drop past the cap.
    pub(crate) fn add(&mut self, pos: Pos, message: impl Into<String>) {
        if self.errors.len() >= MAX_COLLECTED_ERRORS {
            return;
        }
        self.errors.push(format!(
            "line {} col {}: {}",
            pos.line,
            pos.col,
            message.into()
        ));
    }

    /// Record an already-positioned diagnostic; silently drop past the cap.
    pub(crate) fn add_raw(&mut self, message: String) {
        if self.errors.len() >= MAX_COLLECTED_ERRORS {
            return;
        }
        self.errors.push(message);
    }

    /// Raise the aggregate when at least one diagnostic was collected.
    pub(crate) fn finish(self) -> Result<(), ScoreError> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(ScoreError::new(self.errors))
        }
    }
}

/// Build a fatal, single-message error, optionally positioned.
pub(crate) fn fatal(pos: Option<Pos>, message: impl Into<String>) -> ScoreError {
    let message = message.into();
    match pos {
        Some(pos) => ScoreError::single(format!(
            "line {} col {}: {}",
            pos.line, pos.col, message
        )),
        None => ScoreError::single(message),
    }
}

/// Approximate Python `repr` for a string in diagnostics.
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// One parsed `%timesig` event before timeline validation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TimeSigChange {
    pub at: Fraction,
    pub numerator: i32,
    pub denominator: i32,
    pub pos: Pos,
}

/// Parse ScoreScript v2 text into a fully validated [`Score`].
///
/// `%score` settings, `%part` declarations, `%def` expansion, `%notes` bodies,
/// the time-signature timeline, the timed maps, and final overlap validation
/// are all resolved here.  When `lenient` is true, overlaps are suppressed for
/// the compiler to truncate; every other diagnostic still raises.
pub fn parse_score(text: &str, lenient: bool) -> Result<Score, ScoreError> {
    let mut collector = Collector::new();
    let lines = scan::split_lines(text);
    let units = scan::scan(&lines, &mut collector)?;
    let score_unit = scan::require_score(&units)?;
    let mut score = directives::parse_global(score_unit, &mut collector);
    let specs = directives::parse_part_specs(&units, &mut collector);
    score.parts.extend(directives::build_parts(&specs, &mut collector));
    notes::apply_notes(&units, &mut score, &mut collector)?;
    maps::apply_timed_maps(&units, &mut score, &mut collector);
    notes::validate_overlaps(&score, &mut collector, lenient);
    collector.finish()?;
    Ok(score)
}

/// Read a UTF-8 (BOM-tolerant) file and parse it as ScoreScript v2.
pub fn parse_score_file(path: &Path, lenient: bool) -> Result<Score, ScoreError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        ScoreError::single(format!("failed to read {}: {error}", path.display()))
    })?;
    parse_score(&text, lenient)
}
