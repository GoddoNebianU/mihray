//! Lexing scaffold: tokens, units and positioned fatal diagnostics.

use super::super::model::{Pos, ScoreError};
use super::{fatal, quote, Collector};

/// One whitespace/quote-delimited token with its 1-based column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    pub value: String,
    pub col: usize,
    pub quoted: bool,
}

/// The kind of a scanned top-level unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnitKind {
    Notes,
    Def,
    Score,
    Part,
    Tempo,
    Timesig,
    Marker,
    Cc,
    Pitchbend,
}

/// A scanned directive or a raw `%notes` / `%def` block.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    pub kind: UnitKind,
    pub line: usize,
    pub col: usize,
    pub tokens: Vec<Token>,
    pub body: Vec<(usize, String)>,
}

/// Strip a trailing `#` comment, honouring double-quoted spans.
///
/// `#` starts a comment only at line start or after whitespace, and never
/// inside a quote.  Quotes have no escapes; an unterminated quote is fatal.
pub(crate) fn strip_comment(line: &str, line_no: usize) -> Result<String, ScoreError> {
    let chars: Vec<char> = line.chars().collect();
    let mut in_quote = false;
    let mut quote_col = 0usize;
    for (index, ch) in chars.iter().enumerate() {
        if *ch == '"' {
            if in_quote {
                in_quote = false;
            } else {
                in_quote = true;
                quote_col = index + 1;
            }
        } else if *ch == '#' && !in_quote {
            if index == 0 || chars[index - 1].is_whitespace() {
                return Ok(chars[..index].iter().collect());
            }
        }
    }
    if in_quote {
        return Err(fatal(
            Some(Pos::new(line_no, quote_col)),
            "unterminated double quote",
        ));
    }
    Ok(line.to_string())
}

/// Split `text` on whitespace, keeping double-quoted spans intact.
pub(crate) fn tokenize(
    text: &str,
    base_col: usize,
    line_no: usize,
) -> Result<Vec<Token>, ScoreError> {
    let chars: Vec<char> = text.chars().collect();
    let length = chars.len();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < length {
        if chars[index].is_whitespace() {
            index += 1;
            continue;
        }
        let start = index;
        let mut value = String::new();
        let mut quoted = false;
        while index < length && !chars[index].is_whitespace() {
            if chars[index] == '"' {
                quoted = true;
                index += 1;
                while index < length && chars[index] != '"' {
                    value.push(chars[index]);
                    index += 1;
                }
                if index >= length {
                    return Err(fatal(
                        Some(Pos::new(line_no, base_col + start)),
                        "unterminated double quote",
                    ));
                }
                index += 1;
            } else {
                value.push(chars[index]);
                index += 1;
            }
        }
        tokens.push(Token {
            value,
            col: base_col + start,
            quoted,
        });
    }
    Ok(tokens)
}

/// Collect raw lines until the next `%` line (or EOF).
fn consume_body(lines: &[String], start: usize) -> (Vec<(usize, String)>, usize) {
    let mut index = start;
    let mut body = Vec::new();
    while index < lines.len() && !lines[index].trim_start().starts_with('%') {
        body.push((index + 1, lines[index].clone()));
        index += 1;
    }
    (body, index)
}

/// Collect raw lines until `%enddef`; report whether it was closed.
fn consume_def(
    lines: &[String],
    start: usize,
    collector: &mut Collector,
) -> Result<(Vec<(usize, String)>, usize, bool), ScoreError> {
    let mut index = start;
    let mut body = Vec::new();
    while index < lines.len() {
        let raw = &lines[index];
        if raw.trim_start().starts_with("%enddef") {
            let line_no = index + 1;
            let code = strip_comment(raw, line_no)?;
            if code.trim() != "%enddef" {
                let leading =
                    code.chars().count() - code.trim_start().chars().count();
                collector.add(
                    Pos::new(line_no, leading + "%enddef".len() + 1),
                    "unexpected text after %enddef",
                );
            }
            return Ok((body, index + 1, true));
        }
        body.push((index + 1, raw.clone()));
        index += 1;
    }
    Ok((body, index, false))
}

/// Turn source lines into a flat list of meaningful units.
pub(crate) fn scan(
    lines: &[String],
    collector: &mut Collector,
) -> Result<Vec<Unit>, ScoreError> {
    let mut units = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let raw = &lines[index];
        let line_no = index + 1;
        let code = strip_comment(raw, line_no)?;
        let stripped = code.trim_start();
        if stripped.trim().is_empty() {
            index += 1;
            continue;
        }
        if !stripped.starts_with('%') {
            let leading = code.chars().count() - stripped.chars().count();
            collector.add(
                Pos::new(line_no, leading + 1),
                format!("stray text outside %notes: {}", quote(stripped.trim())),
            );
            index += 1;
            continue;
        }
        let leading = code.chars().count() - stripped.chars().count();
        let tokens = tokenize(stripped, leading + 1, line_no)?;
        let directive = tokens[0]
            .value
            .strip_prefix('%')
            .unwrap_or_default()
            .to_string();
        let col = leading + 1;
        match directive.as_str() {
            "notes" => {
                let (body, next) = consume_body(lines, index + 1);
                units.push(Unit {
                    kind: UnitKind::Notes,
                    line: line_no,
                    col,
                    tokens,
                    body,
                });
                index = next;
            }
            "def" => {
                let (body, next, closed) =
                    consume_def(lines, index + 1, collector)?;
                if !closed {
                    return Err(fatal(
                        Some(Pos::new(line_no, col)),
                        "unterminated %def; missing %enddef",
                    ));
                }
                units.push(Unit {
                    kind: UnitKind::Def,
                    line: line_no,
                    col,
                    tokens,
                    body,
                });
                index = next;
            }
            "score" => push_standalone(
                &mut units,
                UnitKind::Score,
                line_no,
                col,
                tokens,
            ),
            "part" => push_standalone(
                &mut units,
                UnitKind::Part,
                line_no,
                col,
                tokens,
            ),
            "tempo" => push_standalone(
                &mut units,
                UnitKind::Tempo,
                line_no,
                col,
                tokens,
            ),
            "timesig" => push_standalone(
                &mut units,
                UnitKind::Timesig,
                line_no,
                col,
                tokens,
            ),
            "marker" => push_standalone(
                &mut units,
                UnitKind::Marker,
                line_no,
                col,
                tokens,
            ),
            "cc" => push_standalone(
                &mut units,
                UnitKind::Cc,
                line_no,
                col,
                tokens,
            ),
            "pitchbend" => push_standalone(
                &mut units,
                UnitKind::Pitchbend,
                line_no,
                col,
                tokens,
            ),
            "enddef" => {
                collector.add(
                    Pos::new(line_no, col),
                    "unexpected %enddef without %def",
                );
                index += 1;
            }
            other => {
                collector.add(
                    Pos::new(line_no, col),
                    format!("unknown % directive %{other}"),
                );
                index += 1;
            }
        }
        if matches!(
            directive.as_str(),
            "score"
                | "part"
                | "tempo"
                | "timesig"
                | "marker"
                | "cc"
                | "pitchbend"
        ) {
            index += 1;
        }
    }
    Ok(units)
}

fn push_standalone(
    units: &mut Vec<Unit>,
    kind: UnitKind,
    line: usize,
    col: usize,
    tokens: Vec<Token>,
) {
    units.push(Unit {
        kind,
        line,
        col,
        tokens,
        body: Vec::new(),
    });
}

/// Return the single first `%score` unit, raising fatal errors otherwise.
pub(crate) fn require_score(units: &[Unit]) -> Result<&Unit, ScoreError> {
    let score_units: Vec<&Unit> = units
        .iter()
        .filter(|unit| unit.kind == UnitKind::Score)
        .collect();
    if score_units.is_empty() {
        return Err(ScoreError::single(
            "missing %score directive; a ScoreScript v2 file must begin with %score",
        ));
    }
    if score_units.len() > 1 {
        let duplicate = score_units[1];
        return Err(ScoreError::single(format!(
            "line {} col {}: duplicate %score directive",
            duplicate.line, duplicate.col
        )));
    }
    let first = score_units[0];
    match units.first() {
        Some(unit) if std::ptr::eq(unit, first) => Ok(first),
        _ => Err(ScoreError::single(format!(
            "line {} col {}: %score must be the first directive",
            first.line, first.col
        ))),
    }
}

/// Strip a leading UTF-8 BOM and split into lines.
pub(crate) fn split_lines(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines().map(str::to_string).collect()
}
