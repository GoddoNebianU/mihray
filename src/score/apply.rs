//! Resolve one ScoreScript part into mihray piano-roll notes.
//!
//! The result is the part's tie-merged sounding spans with articulation gates
//! applied, expressed in beats.  Humanization is never applied here.

use crate::midi::MidiNote;

use super::compiler;
use super::fraction::Fraction;
use super::model::{Score, ScoreError, DEFAULT_VELOCITY};

/// Return the sounding notes of one part, in beats, sorted by onset then pitch.
///
/// An unknown part name yields a [`ScoreError`] with a clear message; callers
/// own any ambiguity handling (the parser rejects duplicate part names).
pub fn resolved_part_notes(
    score: &Score,
    part_name: &str,
) -> Result<Vec<MidiNote>, ScoreError> {
    let Some(index) = score
        .parts
        .iter()
        .position(|part| part.name == part_name)
    else {
        return Err(ScoreError::single(format!(
            "unknown part '{part_name}'"
        )));
    };

    let build = compiler::build_spans(score, DEFAULT_VELOCITY)?;
    let ppq = Fraction::integer(i128::from(score.ppq.max(1)));
    let channel = score.parts[index].midi_channel().clamp(0, 15) as u8;

    let mut entries: Vec<(i64, i64, i32, i32)> = Vec::new();
    for span in &build.spans {
        if build.part_by_seq.get(&span.seq).copied() != Some(index) {
            continue;
        }
        let velocity = build
            .velocities
            .get(&span.seq)
            .copied()
            .unwrap_or(DEFAULT_VELOCITY)
            .clamp(1, 127);
        entries.push((span.start, span.end, span.pitch, velocity));
    }
    entries.sort_by_key(|(start, end, pitch, _)| (*start, *pitch, *end));

    let mut notes = Vec::with_capacity(entries.len());
    for (start, end, pitch, velocity) in entries {
        let start_beat = Fraction::integer(i128::from(start))
            .checked_div(&ppq)?;
        let length = Fraction::integer(i128::from(end - start))
            .checked_div(&ppq)?;
        notes.push(MidiNote {
            channel,
            key: pitch.clamp(0, 127) as u8,
            velocity: velocity as u8,
            start: start_beat.to_f64(),
            length: length.to_f64(),
        });
    }
    Ok(notes)
}
