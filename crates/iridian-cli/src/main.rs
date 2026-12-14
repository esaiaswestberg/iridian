use std::{
    error::Error,
    fs::File,
    io::{self, BufWriter},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{Parser, Subcommand};
use iridian_import::{Import, Plan};
use iridian_project::{MANIFEST_FILE, files::Saved};
use iridian_script::{LogEntry, LogLevel};
use iridian_show::offline::{self, Recording};

/// Works with Iridian projects without the app.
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
    /// Convert a fixture from another program's library to code.
    Import {
        /// The file.
        file: PathBuf,
        /// The project's folder.
        #[arg(long, default_value = ".")]
        project: PathBuf,
        /// Replace code that was imported before, even if it has been edited since. Without this, only
        /// show what would change.
        #[arg(long)]
        overwrite: bool,
    },
    /// Speak MCP on stdin and stdout, for AI assistants such as Claude Desktop, and pass everything to
    /// the app, which must be running with AI integration on.
    Mcp {
        /// The app's port. By default, the one in its settings.
        #[arg(long)]
        port: Option<u16>,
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
    match Cli::parse().command {
        Command::Run {
            project,
            offline: _,
            until,
            record,
        } => run(&project, until, record.as_deref()),
        Command::Import {
            file,
            project,
            overwrite,
        } => match import(&file, &project, overwrite) {
            Ok(code) => code,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Command::Mcp { port } => mcp(port),
    }
}

/// See ADR-0027. The token is in the app's config directory, or `IRIDIAN_MCP_TOKEN`.
fn mcp(port: Option<u16>) -> ExitCode {
    let dir = iridian_mcp::config_dir();
    let port = port.unwrap_or_else(|| {
        dir.as_deref()
            .map_or(iridian_mcp::DEFAULT_PORT, iridian_mcp::read_port)
    });
    let token = match std::env::var("IRIDIAN_MCP_TOKEN") {
        Ok(token) if !token.is_empty() => Some(token),
        _ => dir
            .as_deref()
            .and_then(|dir| iridian_mcp::read_token(dir).ok().flatten()),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let bridged = runtime.block_on(iridian_mcp::bridge(
        tokio::io::stdin(),
        tokio::io::stdout(),
        address,
        token,
    ));
    match bridged {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(project: &Path, until: Duration, record: Option<&Path>) -> ExitCode {
    let recording = match offline::record(project, until, print_log) {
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
        && let Err(e) = save(&recording, path)
    {
        eprintln!("error: {}: {e}", path.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn import(file: &Path, project: &Path, overwrite: bool) -> Result<ExitCode, Box<dyn Error>> {
    if !project.join(MANIFEST_FILE).is_file() {
        return Err(format!("{} is not an Iridian project", project.display()).into());
    }
    let project = project.canonicalize()?;
    let import = Import::read(file)?;
    for note in &import.notes {
        eprintln!("warning: {note}");
    }
    let plan = Plan::new(&project, &import)?;
    if plan.overwrites() {
        print!("{}", plan.diff());
        if !overwrite {
            eprintln!(
                "error: {} is different. Use --overwrite to replace it",
                plan.path
            );
            return Ok(ExitCode::FAILURE);
        }
    }
    match plan.write(&project)? {
        Saved::Saved => println!("{}", plan.path),
        Saved::Conflict => return Err(format!("{} has just changed", plan.path).into()),
    }
    Ok(ExitCode::SUCCESS)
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
