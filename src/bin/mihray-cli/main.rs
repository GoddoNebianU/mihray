mod args;
mod cmd_export;
mod cmd_info;
mod cmd_notes;
mod cmd_project;
mod cmd_scene;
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
        Command::NotesGet => cmd_notes::get(invocation),
        Command::NotesSet => cmd_notes::set(invocation),
        Command::NotesAdd => cmd_notes::add(invocation),
        Command::NotesTranspose => cmd_notes::transpose(invocation),
        Command::NotesClear => cmd_notes::clear(invocation),
        Command::SceneAdd => cmd_scene::add(invocation),
        Command::SceneSet => cmd_scene::set(invocation),
        Command::SceneDelete => cmd_scene::delete(invocation),
        Command::TrackAdd => cmd_track::add(invocation),
        Command::TrackSet => cmd_track::set(invocation),
        Command::TrackDelete => cmd_track::delete(invocation),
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
