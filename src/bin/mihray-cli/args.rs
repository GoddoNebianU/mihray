use std::collections::HashMap;

use crate::error::CliError;
use crate::values;

pub use crate::values::{opt_bool, opt_f64, opt_i32, opt_i64};

pub const VERSION_LINE: &str = "mihray-cli 0.1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Info,
    Schema,
    ChannelAdd,
    ChannelSet,
    ChannelDelete,
    PatternAdd,
    PatternSet,
    PatternDelete,
    TrackAdd,
    TrackSet,
    TrackDelete,
    ClipAdd,
    ClipSet,
    ClipDelete,
    NotesGet,
    NotesSet,
    NotesAdd,
    NotesTranspose,
    NotesClear,
    ProjectSet,
    Export,
    ScoreCheck,
    ScoreApply,
    ScoreRender,
}

impl Command {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Schema => "schema",
            Self::ChannelAdd => "channel.add",
            Self::ChannelSet => "channel.set",
            Self::ChannelDelete => "channel.delete",
            Self::PatternAdd => "pattern.add",
            Self::PatternSet => "pattern.set",
            Self::PatternDelete => "pattern.delete",
            Self::TrackAdd => "track.add",
            Self::TrackSet => "track.set",
            Self::TrackDelete => "track.delete",
            Self::ClipAdd => "clip.add",
            Self::ClipSet => "clip.set",
            Self::ClipDelete => "clip.delete",
            Self::NotesGet => "notes.get",
            Self::NotesSet => "notes.set",
            Self::NotesAdd => "notes.add",
            Self::NotesTranspose => "notes.transpose",
            Self::NotesClear => "notes.clear",
            Self::ProjectSet => "project.set",
            Self::Export => "export",
            Self::ScoreCheck => "score.check",
            Self::ScoreApply => "score.apply",
            Self::ScoreRender => "score.render",
        }
    }

    fn allowed_options(self) -> &'static [&'static str] {
        match self {
            Self::Info | Self::Schema => &[],
            Self::ChannelAdd => &[
                "name",
                "midi-channel",
                "program",
                "volume",
                "pan",
                "muted",
                "solo",
                "articulation",
            ],
            Self::ChannelSet => &[
                "channel",
                "name",
                "midi-channel",
                "program",
                "volume",
                "pan",
                "muted",
                "solo",
                "articulation",
            ],
            Self::ChannelDelete => &["channel"],
            Self::PatternAdd => &["name", "file"],
            Self::PatternSet => &["pattern", "name", "file"],
            Self::PatternDelete => &["pattern"],
            Self::TrackAdd => &["name", "muted", "solo", "linked-channel"],
            Self::TrackSet => &["track", "name", "muted", "solo", "linked-channel"],
            Self::TrackDelete => &["track"],
            Self::ClipAdd => &["track", "pattern", "start", "length", "offset", "muted"],
            Self::ClipSet => &[
                "track",
                "clip",
                "pattern",
                "start",
                "length",
                "offset",
                "muted",
            ],
            Self::ClipDelete => &["track", "clip"],
            Self::NotesGet | Self::NotesClear => &["pattern", "channel"],
            Self::NotesSet | Self::NotesAdd => {
                &["pattern", "channel", "notes", "notes-file", "ppq"]
            }
            Self::NotesTranspose => &["pattern", "channel", "semitones"],
            Self::ProjectSet => &["loop", "soundfont", "bpm", "key"],
            Self::Export => &["output", "format", "start", "end", "sample-rate"],
            Self::ScoreCheck => &["input", "lenient"],
            Self::ScoreApply => &["pattern", "channel", "input", "part", "lenient"],
            Self::ScoreRender => &["input", "output", "lenient", "velocity"],
        }
    }
}

#[derive(Debug, Default)]
pub struct Opts {
    map: HashMap<String, String>,
}

impl Opts {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.map.get(name).map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    pub fn require(&self, name: &str) -> Result<&str, CliError> {
        self.get(name)
            .ok_or_else(|| CliError::usage(format!("missing required option --{name}")))
    }

    fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }
}

#[derive(Debug)]
pub struct Invocation {
    pub project: Option<String>,
    pub command: Command,
    pub opts: Opts,
}

#[derive(Debug)]
pub enum Parsed {
    Help,
    Version,
    Run(Invocation),
}

pub fn parse(argv: &[String]) -> Result<Parsed, CliError> {
    // `--help` / `--version` win over any other error. Scan up to the `--`
    // terminator so literal positionals after it are not misread.
    let mut help = false;
    let mut version = false;
    for token in argv {
        if token == "--" {
            break;
        }
        if token == "-h" || token == "--help" {
            help = true;
        } else if token == "-V" || token == "--version" {
            version = true;
        }
    }
    if help {
        return Ok(Parsed::Help);
    }
    if version {
        return Ok(Parsed::Version);
    }

    let mut project = None;
    let mut words: Vec<String> = Vec::new();
    let mut options: HashMap<String, String> = HashMap::new();
    let mut deferred: Option<CliError> = None;

    let mut index = 0;
    while index < argv.len() {
        let token = &argv[index];
        if token == "--" {
            words.extend(argv[index + 1..].iter().cloned());
            break;
        }
        if token == "-p" || token == "--project" {
            match argv.get(index + 1) {
                Some(value) => {
                    project = Some(value.clone());
                    index += 1;
                }
                None => set_once(
                    &mut deferred,
                    CliError::usage("option --project requires a value"),
                ),
            }
        } else if let Some(value) = token.strip_prefix("--project=") {
            project = Some(value.to_owned());
        } else if let Some(value) = token.strip_prefix("-p=") {
            project = Some(value.to_owned());
        } else if let Some(body) = token.strip_prefix("--") {
            if let Some(split) = body.find('=') {
                let (name, value) = body.split_at(split);
                options.insert(name.to_owned(), value[1..].to_owned());
            } else if is_flag(body) {
                options.insert(body.to_owned(), "true".to_owned());
            } else {
                match argv.get(index + 1) {
                    Some(value) => {
                        options.insert(body.to_owned(), value.clone());
                        index += 1;
                    }
                    None => set_once(
                        &mut deferred,
                        CliError::usage(format!("option --{body} requires a value")),
                    ),
                }
            }
        } else if token.starts_with('-') && token != "-" {
            set_once(
                &mut deferred,
                CliError::usage(format!("unknown option {token}")),
            );
        } else {
            words.push(token.clone());
        }
        index += 1;
    }

    if let Some(error) = deferred {
        return Err(error);
    }

    let command = resolve_command(&words)?;
    let opts = Opts { map: options };
    validate_options(command, &opts)?;
    values::validate_requirements(command, &opts)?;
    Ok(Parsed::Run(Invocation {
        project,
        command,
        opts,
    }))
}

fn is_flag(name: &str) -> bool {
    matches!(name, "lenient")
}

fn set_once(slot: &mut Option<CliError>, error: CliError) {
    if slot.is_none() {
        *slot = Some(error);
    }
}

fn resolve_command(words: &[String]) -> Result<Command, CliError> {
    let Some(first) = words.first() else {
        return Err(CliError::usage("no command given; run with --help"));
    };
    let command = match first.as_str() {
        "info" => {
            expect_len(words, 1)?;
            Command::Info
        }
        "schema" => {
            expect_len(words, 1)?;
            Command::Schema
        }
        "export" => {
            expect_len(words, 1)?;
            Command::Export
        }
        "channel" => resolve_two(
            words,
            "channel",
            &[
                ("add", Command::ChannelAdd),
                ("set", Command::ChannelSet),
                ("delete", Command::ChannelDelete),
            ],
        )?,
        "pattern" => resolve_two(
            words,
            "pattern",
            &[
                ("add", Command::PatternAdd),
                ("set", Command::PatternSet),
                ("delete", Command::PatternDelete),
            ],
        )?,
        "track" => resolve_two(
            words,
            "track",
            &[
                ("add", Command::TrackAdd),
                ("set", Command::TrackSet),
                ("delete", Command::TrackDelete),
            ],
        )?,
        "clip" => resolve_two(
            words,
            "clip",
            &[
                ("add", Command::ClipAdd),
                ("set", Command::ClipSet),
                ("delete", Command::ClipDelete),
            ],
        )?,
        "notes" => resolve_two(
            words,
            "notes",
            &[
                ("get", Command::NotesGet),
                ("set", Command::NotesSet),
                ("add", Command::NotesAdd),
                ("transpose", Command::NotesTranspose),
                ("clear", Command::NotesClear),
            ],
        )?,
        "project" => resolve_two(words, "project", &[("set", Command::ProjectSet)])?,
        "score" => resolve_two(
            words,
            "score",
            &[
                ("check", Command::ScoreCheck),
                ("apply", Command::ScoreApply),
                ("render", Command::ScoreRender),
            ],
        )?,
        other => return Err(CliError::usage(format!("unknown command {other:?}"))),
    };
    Ok(command)
}

fn resolve_two(
    words: &[String],
    parent: &str,
    subs: &[(&str, Command)],
) -> Result<Command, CliError> {
    let Some(sub) = words.get(1) else {
        let names: Vec<&str> = subs.iter().map(|(name, _)| *name).collect();
        return Err(CliError::usage(format!(
            "{parent} requires a subcommand: {}",
            names.join(", ")
        )));
    };
    let Some((_, command)) = subs.iter().find(|(name, _)| name == sub) else {
        return Err(CliError::usage(format!(
            "unknown {parent} subcommand {sub:?}"
        )));
    };
    expect_len(words, 2)?;
    Ok(*command)
}

fn expect_len(words: &[String], expected: usize) -> Result<(), CliError> {
    if words.len() > expected {
        return Err(CliError::usage(format!(
            "unexpected argument {:?}",
            words[expected]
        )));
    }
    Ok(())
}

fn validate_options(command: Command, opts: &Opts) -> Result<(), CliError> {
    let allowed = command.allowed_options();
    for name in opts.keys() {
        if !allowed.contains(&name.as_str()) {
            return Err(CliError::usage(format!(
                "option --{name} is not valid for {}",
                command.name()
            ))
            .with_field(name));
        }
    }
    Ok(())
}
