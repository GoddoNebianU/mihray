use std::path::PathBuf;

use mihray::render::{self, AudioFormat, ExportOptions};
use serde_json::{json, Value};

use crate::args::{self, Invocation};
use crate::error::CliError;
use crate::project_io;

pub fn run(invocation: &Invocation) -> Result<Value, CliError> {
    let project_path = project_io::resolve_project_path(invocation.project.as_deref());
    if !project_path.exists() {
        return Err(CliError::not_found(format!(
            "project {} not found",
            project_path.display()
        )));
    }

    let output = invocation.opts.require("output")?;
    if output.is_empty() {
        return Err(
            CliError::validation("--output must not be empty").with_field("output")
        );
    }
    let mut output = PathBuf::from(output);
    let format = resolve_format(&invocation.opts, &mut output)?;

    let start = args::opt_f64(&invocation.opts, "start")?.unwrap_or(0.0);
    if start < 0.0 {
        return Err(
            CliError::validation("--start must be >= 0").with_field("start")
        );
    }
    let end = args::opt_f64(&invocation.opts, "end")?;
    if let Some(end) = end {
        if end <= start {
            return Err(CliError::validation("--end must be greater than --start")
                .with_field("end"));
        }
    }
    let sample_rate = match args::opt_i64(&invocation.opts, "sample-rate")? {
        Some(rate) if (8000..=192_000).contains(&rate) => rate as u32,
        Some(_) => {
            return Err(CliError::validation("--sample-rate must be in 8000..=192000")
                .with_field("sample-rate"))
        }
        None => render::DEFAULT_SAMPLE_RATE,
    };

    let options = ExportOptions {
        output: output.clone(),
        format,
        start,
        end,
        sample_rate,
        tail_seconds: render::DEFAULT_TAIL_SECONDS,
    };
    let report = render::export_project(&project_path, &options).map_err(CliError::io)?;

    let absolute = project_io::absolute(&report.output);
    Ok(json!({
        "ok": true,
        "command": "export",
        "output": absolute.display().to_string(),
        "format": report.format.extension(),
        "start": report.start,
        "end": report.end,
        "duration": report.duration,
        "sample_rate": report.sample_rate,
        "frames": report.frames,
        "bytes": report.bytes,
    }))
}

fn resolve_format(
    opts: &args::Opts,
    output: &mut PathBuf,
) -> Result<AudioFormat, CliError> {
    let inferred = output
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(AudioFormat::from_extension);
    let format = match opts.get("format") {
        Some(raw) => parse_format(raw)?,
        None => inferred.unwrap_or(AudioFormat::Wav),
    };

    match inferred {
        Some(existing) if opts.has("format") && existing != format => Err(
            CliError::validation("--format conflicts with the output extension")
                .with_field("format"),
        ),
        Some(_) => Ok(format),
        None => {
            output.set_extension(format.extension());
            Ok(format)
        }
    }
}

fn parse_format(raw: &str) -> Result<AudioFormat, CliError> {
    AudioFormat::from_extension(raw).ok_or_else(|| {
        CliError::validation("--format must be wav or mp3").with_field("format")
    })
}
