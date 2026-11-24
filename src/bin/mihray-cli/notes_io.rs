use mihray::midi::MidiNote;
use serde_json::{json, Map, Value};

use crate::args::Opts;
use crate::error::CliError;

pub fn read(opts: &Opts) -> Result<Option<Vec<MidiNote>>, CliError> {
    match (opts.get("notes"), opts.get("notes-file")) {
        (Some(_), Some(_)) => Err(CliError::usage(
            "use only one of --notes or --notes-file",
        )),
        (None, None) => Ok(None),
        (Some(inline), None) => parse(inline).map(Some),
        (None, Some(path)) => parse(&read_source(path)?).map(Some),
    }
}

pub fn require(opts: &Opts) -> Result<Vec<MidiNote>, CliError> {
    read(opts)?.ok_or_else(|| CliError::usage("missing --notes or --notes-file"))
}

fn read_source(path: &str) -> Result<String, CliError> {
    if path == "-" {
        use std::io::Read;
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| CliError::io(format!("failed to read stdin: {error}")))?;
        Ok(buffer)
    } else {
        std::fs::read_to_string(path)
            .map_err(|error| CliError::io(format!("failed to read notes file {path}: {error}")))
    }
}

pub fn parse(text: &str) -> Result<Vec<MidiNote>, CliError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| CliError::validation(format!("invalid notes JSON: {error}")))?;
    let items = container_items(value)?;
    let mut notes = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        notes.push(parse_note(index, item)?);
    }
    Ok(notes)
}

fn container_items(value: Value) -> Result<Vec<Value>, CliError> {
    match value {
        Value::Array(items) => Ok(items),
        Value::Object(mut map) => {
            if let Some(key) = map.keys().find(|key| key.as_str() != "notes") {
                return Err(CliError::validation(format!(
                    "unknown field {key:?} in notes container"
                ))
                .with_field(key));
            }
            match map.remove("notes") {
                Some(Value::Array(items)) => Ok(items),
                Some(_) => Err(CliError::validation(
                    "notes container field \"notes\" must be an array",
                )
                .with_field("notes")),
                None => Err(CliError::validation(
                    "notes container must contain a \"notes\" array",
                )
                .with_field("notes")),
            }
        }
        _ => Err(CliError::validation(
            "notes must be a JSON array or {\"notes\":[...]}",
        )),
    }
}

fn parse_note(index: usize, value: &Value) -> Result<MidiNote, CliError> {
    let Some(object) = value.as_object() else {
        return Err(note_reason(index, "note", "must be an object"));
    };
    for key in object.keys() {
        if !matches!(key.as_str(), "key" | "velocity" | "start" | "length") {
            return Err(note_reason(index, key, "unknown field"));
        }
    }
    let key = int_field(object, index, "key")?;
    let velocity = int_field(object, index, "velocity")?;
    let start = number_field(object, index, "start")?;
    let length = number_field(object, index, "length")?;

    if !(0..=127).contains(&key) {
        return Err(note_reason(index, "key", "must be in 0..=127"));
    }
    if !(1..=127).contains(&velocity) {
        return Err(note_reason(index, "velocity", "must be in 1..=127"));
    }
    if !start.is_finite() || start < 0.0 {
        return Err(note_reason(index, "start", "must be finite and >= 0"));
    }
    if !length.is_finite() || length <= 0.0 {
        return Err(note_reason(index, "length", "must be finite and > 0"));
    }

    Ok(MidiNote {
        key: key as u8,
        velocity: velocity as u8,
        start,
        length,
    })
}

fn int_field(object: &Map<String, Value>, index: usize, name: &str) -> Result<i64, CliError> {
    let value = field(object, index, name)?;
    value
        .as_i64()
        .ok_or_else(|| note_reason(index, name, "must be an integer"))
}

fn number_field(object: &Map<String, Value>, index: usize, name: &str) -> Result<f64, CliError> {
    let value = field(object, index, name)?;
    value
        .as_f64()
        .ok_or_else(|| note_reason(index, name, "must be a number"))
}

fn field<'a>(
    object: &'a Map<String, Value>,
    index: usize,
    name: &str,
) -> Result<&'a Value, CliError> {
    object.get(name).ok_or_else(|| {
        CliError::validation(format!("note[{index}] is missing field {name:?}")).with_details(
            json!({ "index": index, "field": name, "reason": "missing" }),
        )
    })
}

fn note_reason(index: usize, field: &str, reason: &str) -> CliError {
    CliError::validation(format!("note[{index}] field {field:?} {reason}")).with_details(
        json!({ "index": index, "field": field, "reason": reason }),
    )
}

pub fn sort(notes: &mut [MidiNote]) {
    notes.sort_by(|left, right| {
        left.start
            .total_cmp(&right.start)
            .then_with(|| left.key.cmp(&right.key))
            .then_with(|| left.length.total_cmp(&right.length))
    });
}

pub fn to_json(notes: &[MidiNote]) -> Value {
    Value::Array(
        notes
            .iter()
            .map(|note| {
                json!({
                    "key": note.key,
                    "velocity": note.velocity,
                    "start": note.start,
                    "length": note.length,
                })
            })
            .collect(),
    )
}
