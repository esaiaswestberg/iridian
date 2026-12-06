use std::{
    fs::File,
    io::{self, BufWriter},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{Parser, Subcommand};
use iridian_script::{LogEntry, LogLevel};
use iridian_show::offline::{self, Recording};

/// Runs Iridian projects without the app.
#[derive(Parser)]
#[command(name = "iridian")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a project and print what it outputs.
    Run {
        /// The project's folder.
        project: PathBuf,
        /// Run as fast as possible, without sending anything. Required for now.
        #[arg(long, required = true)]
        offline: bool,
        /// When to stop, such as 10s, 500ms or 2m.
        #[arg(long, value_parser = parse_time, default_value = "10s")]
        until: Duration,
        /// Write all frames to a file.
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
    },
}

fn parse_time(text: &str) -> Result<Duration, String> {
    let split = text.find(char::is_alphabetic).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let seconds = match unit {
        "ms" => 0.001,
        "s" | "" => 1.0,
        "m" => 60.0,
        _ => return Err(format!("unknown unit {unit:?}, use ms, s or m")),
    };
    let number: f64 = number.trim().parse().map_err(|_| "not a number")?;
    Duration::try_from_secs_f64(number * seconds).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let Command::Run {
        project,
        offline: _,
        until,
        record,
    } = Cli::parse().command;
    let recording = match offline::record(&project, until, print_log) {
        Ok(recording) => recording,
        Err(problems) => {
            for problem in problems {
                eprintln!("error: {problem}");
            }
            return ExitCode::FAILURE;
        }
    };
    print!("{recording}");
    if let Some(path) = record
        && let Err(e) = save(&recording, &path)
    {
        eprintln!("error: {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn save(recording: &Recording, path: &Path) -> io::Result<()> {
    recording.write(BufWriter::new(File::create(path)?))
}

/// Goes to stderr, so that stdout is only what the project outputs.
fn print_log(entry: LogEntry) {
    let level = match entry.level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warning",
        LogLevel::Error => "error",
    };
    match entry.location {
        Some(location) => eprintln!("{level}: {location}: {}", entry.message),
        None => eprintln!("{level}: {}", entry.message),
    }
}
