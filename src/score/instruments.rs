//! ScoreScript v2 instrument, percussion, controller and key tables.

use super::model::ScoreError;

/// General MIDI program names in 0-based program order (`gm1` is index 0).
pub const GM_PROGRAM_NAMES: &[&str] = &[
    "acoustic_grand_piano",
    "bright_acoustic_piano",
    "electric_grand_piano",
    "honky_tonk_piano",
    "electric_piano_1",
    "electric_piano_2",
    "harpsichord",
    "clavinet",
    "celesta",
    "glockenspiel",
    "music_box",
    "vibraphone",
    "marimba",
    "xylophone",
    "tubular_bells",
    "dulcimer",
    "drawbar_organ",
    "percussive_organ",
    "rock_organ",
    "church_organ",
    "reed_organ",
    "accordion",
    "harmonica",
    "tango_accordion",
    "acoustic_guitar_nylon",
    "acoustic_guitar_steel",
    "electric_guitar_jazz",
    "electric_guitar_clean",
    "electric_guitar_muted",
    "overdriven_guitar",
    "distortion_guitar",
    "guitar_harmonics",
    "acoustic_bass",
    "electric_bass_finger",
    "electric_bass_pick",
    "fretless_bass",
    "slap_bass_1",
    "slap_bass_2",
    "synth_bass_1",
    "synth_bass_2",
    "violin",
    "viola",
    "cello",
    "contrabass",
    "tremolo_strings",
    "pizzicato_strings",
    "orchestral_harp",
    "timpani",
    "string_ensemble_1",
    "string_ensemble_2",
    "synth_strings_1",
    "synth_strings_2",
    "choir_aahs",
    "voice_oohs",
    "synth_choir",
    "orchestra_hit",
    "trumpet",
    "trombone",
    "tuba",
    "muted_trumpet",
    "french_horn",
    "brass_section",
    "synth_brass_1",
    "synth_brass_2",
    "soprano_sax",
    "alto_sax",
    "tenor_sax",
    "baritone_sax",
    "oboe",
    "english_horn",
    "bassoon",
    "clarinet",
    "piccolo",
    "flute",
    "recorder",
    "pan_flute",
    "blown_bottle",
    "shakuhachi",
    "whistle",
    "ocarina",
    "lead_1_square",
    "lead_2_sawtooth",
    "lead_3_calliope",
    "lead_4_chiff",
    "lead_5_charang",
    "lead_6_voice",
    "lead_7_fifths",
    "lead_8_bass_lead",
    "pad_1_new_age",
    "pad_2_warm",
    "pad_3_polysynth",
    "pad_4_choir",
    "pad_5_bowed",
    "pad_6_metallic",
    "pad_7_halo",
    "pad_8_sweep",
    "fx_1_rain",
    "fx_2_soundtrack",
    "fx_3_crystal",
    "fx_4_atmosphere",
    "fx_5_brightness",
    "fx_6_goblins",
    "fx_7_echoes",
    "fx_8_sci_fi",
    "sitar",
    "banjo",
    "shamisen",
    "koto",
    "kalimba",
    "bag_pipe",
    "fiddle",
    "shanai",
    "tinkle_bell",
    "agogo",
    "steel_drums",
    "woodblock",
    "taiko_drum",
    "melodic_tom",
    "synth_drum",
    "reverse_cymbal",
    "guitar_fret_noise",
    "breath_noise",
    "seashore",
    "bird_tweet",
    "telephone_ring",
    "helicopter",
    "applause",
    "gunshot",
];

/// Canonical General MIDI percussion names, starting at note 35.
pub const DRUM_NOTE_NAMES: &[&str] = &[
    "acoustic_bass_drum",
    "bass_drum_1",
    "side_stick",
    "acoustic_snare",
    "hand_clap",
    "electric_snare",
    "low_floor_tom",
    "closed_hi_hat",
    "high_floor_tom",
    "pedal_hi_hat",
    "low_tom",
    "open_hi_hat",
    "low_mid_tom",
    "hi_mid_tom",
    "crash_cymbal_1",
    "high_tom",
    "ride_cymbal_1",
    "chinese_cymbal",
    "ride_bell",
    "tambourine",
    "splash_cymbal",
    "cowbell",
    "crash_cymbal_2",
    "vibraslap",
    "ride_cymbal_2",
    "hi_bongo",
    "low_bongo",
    "mute_hi_conga",
    "open_hi_conga",
    "low_conga",
    "high_timbale",
    "low_timbale",
    "high_agogo",
    "low_agogo",
    "cabasa",
    "maracas",
    "short_whistle",
    "long_whistle",
    "short_guiro",
    "long_guiro",
    "claves",
    "hi_wood_block",
    "low_wood_block",
    "mute_cuica",
    "open_cuica",
    "mute_triangle",
    "open_triangle",
];

/// Extra percussion aliases mapped onto canonical MIDI note numbers.
pub const DRUM_ALIASES: &[(&str, i32)] = &[
    ("kick", 36),
    ("bass_drum", 36),
    ("snare", 38),
    ("clap", 39),
    ("closed_hat", 42),
    ("hihat", 42),
    ("pedal_hat", 44),
    ("open_hat", 46),
    ("crash", 49),
    ("ride", 51),
];

pub const CC_NAMES: &[(&str, i32)] = &[
    ("volume", 7),
    ("pan", 10),
    ("expression", 11),
    ("sustain", 64),
    ("reverb", 91),
];

pub const DYNAMICS: &[(&str, i32)] = &[
    ("ppp", 16),
    ("pp", 32),
    ("p", 48),
    ("mp", 64),
    ("mf", 80),
    ("f", 96),
    ("ff", 112),
    ("fff", 127),
];

/// Exact, case-sensitive key-signature whitelist.
pub const KEY_SIGNATURES: &[&str] = &[
    "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#",
    "Abm", "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "F#m", "C#m", "G#m",
    "D#m", "A#m",
];

const MIDI_MAX: i32 = 127;
const DRUM_FIRST_NOTE: i32 = 35;

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Lowercase `text` and collapse every non-alphanumeric run to `_`.
pub fn normalize_name(text: &str) -> String {
    let mut out = String::new();
    let mut separator = false;
    for ch in text.to_lowercase().chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            if separator && !out.is_empty() {
                out.push('_');
            }
            separator = false;
            out.push(ch);
        } else if !out.is_empty() {
            separator = true;
        }
    }
    out
}

fn integer_like(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let start = if bytes[0] == b'+' || bytes[0] == b'-' {
        1
    } else {
        0
    };
    start < bytes.len() && bytes[start..].iter().all(u8::is_ascii_digit)
}

fn prefix_digits<'a>(token: &'a str, prefix: &[u8]) -> Option<&'a str> {
    let bytes = token.as_bytes();
    if bytes.len() <= prefix.len() {
        return None;
    }
    let head = bytes.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = token.get(prefix.len()..)?;
    if rest.as_bytes().iter().all(u8::is_ascii_digit) {
        Some(rest)
    } else {
        None
    }
}

fn parse_integer(
    token: &str,
    kind: &str,
    low: i32,
    high: i32,
) -> Result<Option<i32>, ScoreError> {
    if !integer_like(token) {
        return Ok(None);
    }
    match token.parse::<i128>() {
        Ok(number) if i128::from(low) <= number && number <= i128::from(high) => {
            Ok(Some(number as i32))
        }
        _ => Err(ScoreError::single(format!(
            "{kind} {} is out of range; expected {low}..{high}",
            quote(token)
        ))),
    }
}

fn find_gm_program(normalized: &str) -> Option<i32> {
    GM_PROGRAM_NAMES
        .iter()
        .position(|name| *name == normalized)
        .map(|index| index as i32)
}

fn find_drum(normalized: &str) -> Option<i32> {
    if let Some((_, note)) = DRUM_ALIASES
        .iter()
        .find(|(name, _)| *name == normalized)
    {
        return Some(*note);
    }
    DRUM_NOTE_NAMES
        .iter()
        .position(|name| *name == normalized)
        .map(|index| DRUM_FIRST_NOTE + index as i32)
}

fn find_table(table: &[(&str, i32)], normalized: &str) -> Option<i32> {
    table
        .iter()
        .find(|(name, _)| *name == normalized)
        .map(|(_, value)| *value)
}

fn unknown(kind: &str, value: &str) -> ScoreError {
    ScoreError::single(format!("unknown {kind} {}.", quote(value)))
}

/// Parse a General MIDI program name or `gm1`..`gm128` into `0..127`.
pub fn parse_program(value: &str) -> Result<i32, ScoreError> {
    let token = value.trim();
    if let Some(digits) = prefix_digits(token, b"gm") {
        let number = digits.parse::<i128>().unwrap_or(i128::MAX);
        if !(1..=128).contains(&number) {
            return Err(ScoreError::single(format!(
                "GM program {} is out of range; expected gm1..gm128",
                quote(token)
            )));
        }
        return Ok((number - 1) as i32);
    }
    if integer_like(token) {
        return Err(ScoreError::single(format!(
            "program {} is a bare number; use a GM program name such as 'acoustic_grand_piano' or gm1..gm128",
            quote(value)
        )));
    }
    let normalized = normalize_name(value);
    find_gm_program(&normalized).ok_or_else(|| unknown("GM program", value))
}

/// Parse a percussion name or `m0`..`m127` into a MIDI note number.
pub fn parse_drum(value: &str) -> Result<i32, ScoreError> {
    let token = value.trim();
    if let Some(digits) = prefix_digits(token, b"m") {
        let note = digits.parse::<i128>().unwrap_or(i128::MAX);
        if note > i128::from(MIDI_MAX) {
            return Err(ScoreError::single(format!(
                "drum note {} is out of range; expected m0..m127",
                quote(token)
            )));
        }
        return Ok(note as i32);
    }
    if prefix_digits(token, b"gm").is_some() {
        return Err(ScoreError::single(format!(
            "drum note {}: gmN selects a melodic program; use a drum name or mN",
            quote(value)
        )));
    }
    let normalized = normalize_name(value);
    find_drum(&normalized).ok_or_else(|| unknown("drum note", value))
}

/// Parse a controller number `0..127` or a [`CC_NAMES`] entry.
pub fn parse_cc(value: &str) -> Result<i32, ScoreError> {
    let token = value.trim();
    if let Some(number) = parse_integer(token, "CC number", 0, MIDI_MAX)? {
        return Ok(number);
    }
    let normalized = normalize_name(value);
    find_table(CC_NAMES, &normalized).ok_or_else(|| unknown("controller", value))
}

/// Parse a velocity `0..127` or a [`DYNAMICS`] entry.
pub fn parse_velocity(value: &str) -> Result<i32, ScoreError> {
    let token = value.trim();
    if let Some(number) = parse_integer(token, "velocity", 0, MIDI_MAX)? {
        return Ok(number);
    }
    let normalized = normalize_name(value);
    find_table(DYNAMICS, &normalized).ok_or_else(|| unknown("dynamic", value))
}

/// Validate an exact, case-sensitive key-signature name.
pub fn parse_key(value: &str) -> Result<String, ScoreError> {
    let token = value.trim();
    if !KEY_SIGNATURES.contains(&token) {
        return Err(ScoreError::single(format!(
            "unknown key signature {}; expected a major key such as 'C', 'F#' or a minor key such as 'Am', 'D#m'",
            quote(value)
        )));
    }
    Ok(token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_have_reference_shapes() {
        assert_eq!(GM_PROGRAM_NAMES.len(), 128);
        assert_eq!(DRUM_NOTE_NAMES.len(), 47);
        assert_eq!(DRUM_ALIASES.len(), 10);
        assert_eq!(KEY_SIGNATURES.len(), 30);
        assert_eq!(GM_PROGRAM_NAMES[0], "acoustic_grand_piano");
        assert_eq!(DRUM_NOTE_NAMES[0], "acoustic_bass_drum");
    }

    #[test]
    fn normalize_collapses_and_trims() {
        assert_eq!(normalize_name("Acoustic Grand Piano"), "acoustic_grand_piano");
        assert_eq!(normalize_name(" closed-hat "), "closed_hat");
        assert_eq!(normalize_name("GM 1"), "gm_1");
        assert_eq!(normalize_name("--a__b--"), "a_b");
    }

    #[test]
    fn programs_accept_gm_and_names_but_not_bare_numbers() {
        assert_eq!(parse_program("gm1").unwrap(), 0);
        assert_eq!(parse_program("GM128").unwrap(), 127);
        assert_eq!(parse_program("acoustic_grand_piano").unwrap(), 0);
        assert_eq!(parse_program("Electric Bass Finger").unwrap(), 33);
        assert!(parse_program("gm0").is_err());
        assert!(parse_program("gm129").is_err());
        assert!(parse_program("42").is_err());
        assert!(parse_program("nope").is_err());
    }

    #[test]
    fn drums_accept_canonical_aliases_and_midi_notes() {
        assert_eq!(parse_drum("kick").unwrap(), 36);
        assert_eq!(parse_drum("bass_drum").unwrap(), 36);
        assert_eq!(parse_drum("snare").unwrap(), 38);
        assert_eq!(parse_drum("closed_hat").unwrap(), 42);
        assert_eq!(parse_drum("hihat").unwrap(), 42);
        assert_eq!(parse_drum("acoustic_bass_drum").unwrap(), 35);
        assert_eq!(parse_drum("open_triangle").unwrap(), 81);
        assert_eq!(parse_drum("m127").unwrap(), 127);
        assert_eq!(parse_drum("Kick").unwrap(), 36);
        assert!(parse_drum("m128").is_err());
        assert!(parse_drum("gm1").is_err());
        assert!(parse_drum("C4").is_err());
    }

    #[test]
    fn controllers_and_dynamics_accept_names_and_numbers() {
        assert_eq!(parse_cc("volume").unwrap(), 7);
        assert_eq!(parse_cc("pan").unwrap(), 10);
        assert_eq!(parse_cc("64").unwrap(), 64);
        assert!(parse_cc("128").is_err());

        assert_eq!(parse_velocity("mf").unwrap(), 80);
        assert_eq!(parse_velocity("fff").unwrap(), 127);
        assert_eq!(parse_velocity("0").unwrap(), 0);
        assert!(parse_velocity("128").is_err());
        assert!(parse_velocity("loud").is_err());
    }

    #[test]
    fn keys_are_exact_and_case_sensitive() {
        assert_eq!(parse_key("C").unwrap(), "C");
        assert_eq!(parse_key("F#").unwrap(), "F#");
        assert_eq!(parse_key("Am").unwrap(), "Am");
        assert_eq!(parse_key("D#m").unwrap(), "D#m");
        assert!(parse_key("c").is_err());
        assert!(parse_key("H").is_err());
        assert!(parse_key("Cb").is_ok());
    }
}
