//! ScoreScript v2: exact musical time, model, pitch/instrument tables, parser,
//! MIDI compiler, and mihray-apply conversion.

pub mod apply;
pub mod compiler;
pub mod fraction;
pub mod instruments;
pub mod model;
pub mod parser;
pub mod pitch;

pub use apply::resolved_part_notes;
pub use compiler::{render_score_midi, write_score_midi};
pub use parser::{parse_score, parse_score_file};

#[cfg(test)]
mod tests;
