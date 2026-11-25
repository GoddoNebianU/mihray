//! ScoreScript v2 pitch parsing and formatting.

use super::instruments::parse_drum;
use super::model::ScoreError;

const MIDI_MIN: i32 = 0;
const MIDI_MAX: i32 = 127;
const LOWEST_OCTAVE: i32 = -1;
const HIGHEST_OCTAVE: i32 = 9;

const SHARP_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn pitch_class(letter: u8) -> Option<i32> {
    match letter {
        b'C' => Some(0),
        b'D' => Some(2),
        b'E' => Some(4),
        b'F' => Some(5),
        b'G' => Some(7),
        b'A' => Some(9),
        b'B' => Some(11),
        _ => None,
    }
}

fn midi_note_digits(token: &str) -> Option<&str> {
    let bytes = token.as_bytes();
    if bytes.len() < 2 || !bytes[0].eq_ignore_ascii_case(&b'm') {
        return None;
    }
    let rest = token.get(1..)?;
    if rest.as_bytes().iter().all(u8::is_ascii_digit) {
        Some(rest)
    } else {
        None
    }
}

fn octave_like(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let start = if bytes[0] == b'-' { 1 } else { 0 };
    start < bytes.len() && bytes[start..].iter().all(u8::is_ascii_digit)
}

fn check_midi_range(midi: i32, text: &str) -> Result<i32, ScoreError> {
    if !(MIDI_MIN..=MIDI_MAX).contains(&midi) {
        return Err(ScoreError::single(format!(
            "pitch {} is outside the MIDI range 0..127",
            quote(text)
        )));
    }
    Ok(midi)
}

fn invalid_pitch_message(text: &str) -> String {
    let token = text.trim();
    if token.eq_ignore_ascii_case("r") {
        return format!("{} is a rest, not a pitch", quote(text));
    }
    if token.contains('[') || token.contains(',') {
        return format!(
            "{} looks like a chord; parse_pitch accepts one pitch at a time",
            quote(text)
        );
    }
    format!(
        "invalid pitch {}; expected scientific pitch such as 'C4', 'F#3' or 'Bb5', or a MIDI note m0..m127",
        quote(text)
    )
}

fn parse_scientific(text: &str) -> Result<i32, ScoreError> {
    let bytes = text.as_bytes();
    let letter = match bytes.first() {
        Some(letter) if (b'A'..=b'G').contains(letter) => *letter,
        _ => return Err(ScoreError::single(invalid_pitch_message(text))),
    };
    let mut index = 1;
    let mut accidental = 0;
    if let Some(byte) = bytes.get(index) {
        match *byte {
            b'#' => {
                accidental = 1;
                index += 1;
            }
            b'b' => {
                accidental = -1;
                index += 1;
            }
            _ => {}
        }
    }
    let octave_text = &text[index..];
    if !octave_like(octave_text) {
        return Err(ScoreError::single(invalid_pitch_message(text)));
    }
    let octave = match octave_text.parse::<i32>() {
        Ok(octave) => octave,
        Err(_) => {
            return Err(ScoreError::single(format!(
                "pitch {} has octave {}; expected -1..9",
                quote(text),
                octave_text
            )))
        }
    };
    if !(LOWEST_OCTAVE..=HIGHEST_OCTAVE).contains(&octave) {
        return Err(ScoreError::single(format!(
            "pitch {} has octave {}; expected -1..9",
            quote(text),
            octave
        )));
    }
    let class = pitch_class(letter).unwrap_or(0);
    let midi = 12 * (octave + 1) + class + accidental;
    check_midi_range(midi, text)
}

/// Parse one pitch into a MIDI note number (`0..127`).
pub fn parse_pitch(text: &str, drums: bool) -> Result<i32, ScoreError> {
    let token = text.trim();
    if drums {
        return parse_drum(token);
    }
    if let Some(digits) = midi_note_digits(token) {
        let midi = digits.parse::<i128>().unwrap_or(i128::MAX);
        if midi > i128::from(MIDI_MAX) {
            return Err(ScoreError::single(format!(
                "pitch {} is out of range; expected m0..m127",
                quote(text)
            )));
        }
        return Ok(midi as i32);
    }
    parse_scientific(token)
}

/// Format a MIDI note number using sharp spelling, e.g. `60` -> `C4`.
pub fn format_pitch(midi: i32) -> Result<String, ScoreError> {
    if !(MIDI_MIN..=MIDI_MAX).contains(&midi) {
        return Err(ScoreError::single(format!(
            "MIDI pitch {midi} is out of range; expected 0..127"
        )));
    }
    let octave = midi / 12 - 1;
    let name = SHARP_NAMES[(midi % 12) as usize];
    Ok(format!("{name}{octave}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scientific_pitches() {
        assert_eq!(parse_pitch("C4", false).unwrap(), 60);
        assert_eq!(parse_pitch("F#5", false).unwrap(), 78);
        assert_eq!(parse_pitch("Bb3", false).unwrap(), 58);
        assert_eq!(parse_pitch("C-1", false).unwrap(), 0);
        assert_eq!(parse_pitch("G9", false).unwrap(), 127);
        assert_eq!(parse_pitch("A0", false).unwrap(), 21);
    }

    #[test]
    fn rejects_bad_pitch_ranges_and_spellings() {
        assert!(parse_pitch("G#9", false).is_err());
        assert!(parse_pitch("C10", false).is_err());
        assert!(parse_pitch("C-2", false).is_err());
        assert!(parse_pitch("H4", false).is_err());
        assert!(parse_pitch("C", false).is_err());
        assert!(parse_pitch("c4", false).is_err());
        assert!(parse_pitch("r", false).is_err());
        assert!(parse_pitch("[C4,E4]", false).is_err());
    }

    #[test]
    fn accepts_midi_note_form() {
        assert_eq!(parse_pitch("m0", false).unwrap(), 0);
        assert_eq!(parse_pitch("m60", false).unwrap(), 60);
        assert_eq!(parse_pitch("M127", false).unwrap(), 127);
        assert!(parse_pitch("m128", false).is_err());
    }

    #[test]
    fn drum_mode_uses_percussion_tables() {
        assert_eq!(parse_pitch("kick", true).unwrap(), 36);
        assert_eq!(parse_pitch("closed_hat", true).unwrap(), 42);
        assert_eq!(parse_pitch("acoustic_bass_drum", true).unwrap(), 35);
        assert_eq!(parse_pitch("m35", true).unwrap(), 35);
        assert!(parse_pitch("C4", true).is_err());
    }

    #[test]
    fn formats_with_sharps() {
        assert_eq!(format_pitch(60).unwrap(), "C4");
        assert_eq!(format_pitch(61).unwrap(), "C#4");
        assert_eq!(format_pitch(0).unwrap(), "C-1");
        assert_eq!(format_pitch(127).unwrap(), "G9");
        assert!(format_pitch(128).is_err());
        assert!(format_pitch(-1).is_err());
    }
}
