mod args;
mod cmd_channel;
mod cmd_clip;
mod cmd_export;
mod cmd_info;
mod cmd_notes;
mod cmd_pattern;
mod cmd_project;
mod cmd_schema;
mod cmd_score;
mod cmd_track;
mod error;
mod help;
mod notes_io;
mod project_io;
mod selectors;
mod values;

use serde_json::Value;

use crate::args::{Command, Invocation, Parsed};
use crate::error::CliError;

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match args::parse(&argv) {
        Ok(Parsed::Help) => {
            print!("{}", help::HELP);
            0
        }
        Ok(Parsed::Version) => {
            println!("{}", args::VERSION_LINE);
            0
        }
        Ok(Parsed::Run(invocation)) => match dispatch(&invocation) {
            Ok(value) => emit_stdout(&value),
            Err(error) => emit_error(&error),
        },
        Err(error) => emit_error(&error),
    }
}

fn dispatch(invocation: &Invocation) -> Result<Value, CliError> {
    match invocation.command {
        Command::Info => cmd_info::run(invocation),
        Command::Schema => cmd_schema::run(),
        Command::ChannelAdd => cmd_channel::add(invocation),
        Command::ChannelSet => cmd_channel::set(invocation),
        Command::ChannelDelete => cmd_channel::delete(invocation),
        Command::PatternAdd => cmd_pattern::add(invocation),
        Command::PatternSet => cmd_pattern::set(invocation),
        Command::PatternDelete => cmd_pattern::delete(invocation),
        Command::TrackAdd => cmd_track::add(invocation),
        Command::TrackSet => cmd_track::set(invocation),
        Command::TrackDelete => cmd_track::delete(invocation),
        Command::ClipAdd => cmd_clip::add(invocation),
        Command::ClipSet => cmd_clip::set(invocation),
        Command::ClipDelete => cmd_clip::delete(invocation),
        Command::NotesGet => cmd_notes::get(invocation),
        Command::NotesSet => cmd_notes::set(invocation),
        Command::NotesAdd => cmd_notes::add(invocation),
        Command::NotesTranspose => cmd_notes::transpose(invocation),
        Command::NotesClear => cmd_notes::clear(invocation),
        Command::ProjectSet => cmd_project::set(invocation),
        Command::Export => cmd_export::run(invocation),
        Command::ScoreCheck => cmd_score::check(invocation),
        Command::ScoreApply => cmd_score::apply(invocation),
        Command::ScoreRender => cmd_score::render(invocation),
    }
}

fn emit_stdout(value: &Value) -> i32 {
    match serde_json::to_string(value) {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(_) => emit_error(&CliError::internal("failed to encode output")),
    }
}

fn emit_error(error: &CliError) -> i32 {
    eprintln!("{}", error.render());
    error.exit_code()
}
