//! Analysing songs: with the analyser that is built in, or with a provider that the project names.
//!
//! A provider is a program. It is given the path of the audio, prints the analysis as JSON on stdout,
//! and may print its progress on stderr, a line of JSON each, such as
//! `{"stage": "Finding beats", "progress": 0.4}`. Other lines on stderr are kept, to say why it failed.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iridian_core::analysis::{self, Analysis};
use iridian_project::ProviderCommand;
use serde_json::Value;

/// What analyses a song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Provider {
    /// The analyser in Iridian.
    BuiltIn,
    /// A program that the project names in `iridian.json`.
    Command(ProviderCommand),
}

impl Provider {
    pub fn describe(&self) -> String {
        match self {
            Self::BuiltIn => "Iridian's analyser".into(),
            Self::Command(command) => format!("'{}'", command.describe()),
        }
    }
}

/// How far it is: what it does now, and how much of all of it is done, from 0 to 1, if it is known.
pub type Progress<'a> = &'a mut dyn FnMut(&str, Option<f64>);

/// The most lines of stderr that are kept, to say why a provider failed.
const KEPT_LINES: usize = 20;

/// The path of an audio file in the project, checked: relative, and inside it.
pub fn audio_path(project: &Path, audio: &str) -> Result<PathBuf, String> {
    let relative = Path::new(audio);
    let inside = relative
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if audio.is_empty() || !inside {
        return Err(format!(
            "'{audio}' must be a path in the project, such as 'assets/song.wav'"
        ));
    }
    let path = project.join(relative);
    if !path.is_file() {
        return Err(format!("There is no file '{audio}' in the project"));
    }
    Ok(path)
}

/// Analyses an audio file of the project, and returns the analysis, as it is to be written: checked,
/// with what the audio was, so that a change to it is noticed. Stops early if `cancel` is set.
pub fn analyse(
    project: &Path,
    audio: &str,
    provider: &Provider,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    let path = audio_path(project, audio)?;
    let fingerprint = analysis::fingerprint(&path).map_err(|e| format!("{audio}: {e}"))?;
    let mut value = match provider {
        Provider::BuiltIn => {
            let mut report = |stage: iridian_audio::song::Stage, done: f64| {
                progress(stage.describe(), Some(done));
            };
            let analysis = iridian_audio::song::analyse_file(&path, &mut report)?;
            serde_json::to_value(&analysis).map_err(|e| e.to_string())?
        }
        Provider::Command(command) => run(project, &path, command, progress, cancel)?,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("The analysis was stopped".into());
    }
    let Value::Object(fields) = &mut value else {
        return Err(format!(
            "{} printed {}, not an analysis",
            provider.describe(),
            kind(&value)
        ));
    };
    fields.insert(
        "audio".into(),
        serde_json::to_value(&fingerprint).map_err(|e| e.to_string())?,
    );
    let checked = serde_json::from_value::<Analysis>(value.clone())
        .map_err(|e| e.to_string())
        .and_then(|analysis| analysis.check());
    checked.map_err(|e| {
        format!(
            "{} printed an analysis that is wrong: {e}",
            provider.describe()
        )
    })?;
    Ok(value)
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Runs a provider in the project's folder.
fn run(
    project: &Path,
    audio: &Path,
    command: &ProviderCommand,
    progress: Progress,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    let name = format!("'{}'", command.describe());
    let file = audio.to_string_lossy();
    let mut process = match command {
        ProviderCommand::Shell(line) => {
            let mut process = Command::new("/bin/sh");
            process.arg("-c").arg(line.replace("{file}", &quote(&file)));
            process
        }
        ProviderCommand::Program(parts) => {
            let Some((program, arguments)) = parts.split_first() else {
                return Err("The provider in iridian.json is an empty list".into());
            };
            let mut process = Command::new(program);
            process.args(arguments.iter().map(|a| a.replace("{file}", &file)));
            process
        }
    };
    let mut child = process
        .current_dir(project)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{name} could not be started: {e}"))?;
    let mut stdout = child.stdout.take().expect("piped");
    let output = std::thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).map(|_| text)
    });
    // Progress, as it comes, and the last lines that are not progress.
    let reports = Arc::new(Mutex::new(VecDeque::<(String, Option<f64>)>::new()));
    let kept = Arc::new(Mutex::new(VecDeque::<String>::new()));
    let stderr = BufReader::new(child.stderr.take().expect("piped"));
    let errors = {
        let (reports, kept) = (reports.clone(), kept.clone());
        std::thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                match parse_progress(&line) {
                    Some(report) => reports.lock().unwrap().push_back(report),
                    None if line.trim().is_empty() => {}
                    None => {
                        let mut kept = kept.lock().unwrap();
                        if kept.len() == KEPT_LINES {
                            kept.pop_front();
                        }
                        kept.push_back(line);
                    }
                }
            }
        })
    };
    let status = loop {
        for (stage, done) in reports.lock().unwrap().drain(..) {
            progress(&stage, done);
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The analysis was stopped".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(format!("{name}: {error}")),
        }
    };
    let _ = errors.join();
    let text = output
        .join()
        .map_err(|_| format!("{name}'s output could not be read"))?
        .map_err(|e| format!("{name}'s output could not be read: {e}"))?;
    let said = kept
        .lock()
        .unwrap()
        .iter()
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    let said = if said.is_empty() {
        String::new()
    } else {
        format!(". It said:\n{said}")
    };
    if !status.success() {
        let how = match status.code() {
            Some(code) => format!("with code {code}"),
            None => "as it was stopped".into(),
        };
        return Err(format!("{name} failed, {how}{said}"));
    }
    serde_json::from_str(&text)
        .map_err(|e| format!("{name} did not print an analysis as JSON on stdout: {e}{said}"))
}

/// A line of progress on stderr: an object with `stage` or `progress`, or both.
fn parse_progress(line: &str) -> Option<(String, Option<f64>)> {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    let stage = fields.get("stage").and_then(Value::as_str);
    let done = fields.get("progress").and_then(Value::as_f64);
    if stage.is_none() && done.is_none() {
        return None;
    }
    Some((
        stage.unwrap_or("Analysing").to_owned(),
        done.map(|d| d.clamp(0.0, 1.0)),
    ))
}

/// For the shell, as one word.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Writes an analysis next to its audio, at once, so that the show never loads half of it. Returns
/// its path, relative to the project.
pub fn write(project: &Path, audio: &str, analysis: &Value) -> Result<String, String> {
    let relative = analysis::path_for(audio);
    let path = project.join(&relative);
    let mut text = serde_json::to_string_pretty(analysis).map_err(|e| e.to_string())?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            format!("{relative} could not be written: {e}")
        })?;
    Ok(relative)
}

/// Whether the audio has changed since it was analysed. False if that is not known: when the
/// analysis does not say what the audio was, or the audio cannot be read.
pub fn stale(project: &Path, audio: &str, analysis: &Analysis) -> bool {
    let Some(was) = &analysis.audio else {
        return false;
    };
    match analysis::fingerprint(&project.join(audio)) {
        Ok(now) => now != *was,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/song.wav"), b"not really audio").unwrap();
        dir
    }

    fn command(line: &str) -> Provider {
        Provider::Command(ProviderCommand::Shell(line.into()))
    }

    fn analyse_with(dir: &Path, provider: &Provider) -> (Result<Value, String>, Vec<String>) {
        let mut seen = Vec::new();
        let mut progress = |stage: &str, done: Option<f64>| seen.push(format!("{stage} {done:?}"));
        let result = analyse(
            dir,
            "assets/song.wav",
            provider,
            &mut progress,
            &AtomicBool::new(false),
        );
        (result, seen)
    }

    #[test]
    fn a_provider_prints_the_analysis_and_its_progress() {
        let dir = project();
        let script = r#"echo '{"stage": "Listening", "progress": 0.5}' >&2; echo "got $(basename {file})" >&2; echo '{"version": 1, "tempo": [{"at": 0.5, "bpm": 120, "bar": 1}], "x-mine": 1}'"#;
        let (result, seen) = analyse_with(dir.path(), &command(script));
        let value = result.unwrap();
        assert_eq!(seen, ["Listening Some(0.5)"]);
        assert_eq!(value["x-mine"], 1, "keys of its own are kept");
        assert_eq!(value["audio"]["bytes"], 16);
        let path = write(dir.path(), "assets/song.wav", &value).unwrap();
        assert_eq!(path, "assets/song.analysis.json");
        let text = std::fs::read_to_string(dir.path().join(&path)).unwrap();
        let analysis: Analysis = serde_json::from_str(&text).unwrap();
        assert!(!stale(dir.path(), "assets/song.wav", &analysis));
        std::fs::write(dir.path().join("assets/song.wav"), b"other audio").unwrap();
        assert!(stale(dir.path(), "assets/song.wav", &analysis));
    }

    #[test]
    fn a_provider_that_fails_says_why() {
        let dir = project();
        let (result, _) = analyse_with(dir.path(), &command("echo 'no model' >&2; exit 3"));
        let error = result.unwrap_err();
        assert!(error.contains("failed, with code 3"), "{error}");
        assert!(error.contains("no model"), "{error}");
        let (result, _) = analyse_with(dir.path(), &command("echo hello"));
        assert!(
            result
                .unwrap_err()
                .contains("did not print an analysis as JSON")
        );
        let (result, _) = analyse_with(dir.path(), &command(r#"echo '{"version": 2}'"#));
        assert!(result.unwrap_err().contains("is wrong"));
    }

    #[test]
    fn a_program_is_given_the_path_as_one_argument() {
        let dir = project();
        std::fs::rename(
            dir.path().join("assets/song.wav"),
            dir.path().join("assets/it's a song.wav"),
        )
        .unwrap();
        let program = Provider::Command(ProviderCommand::Program(vec![
            "/bin/sh".into(),
            "-c".into(),
            r#"test -f "$0" && echo '{"version": 1}'"#.into(),
            "{file}".into(),
        ]));
        let mut progress = |_: &str, _: Option<f64>| {};
        let cancel = AtomicBool::new(false);
        let found = analyse(
            dir.path(),
            "assets/it's a song.wav",
            &program,
            &mut progress,
            &cancel,
        );
        assert!(found.is_ok(), "{found:?}");
        let shell = command(r#"test -f {file} && echo '{"version": 1}'"#);
        let found = analyse(
            dir.path(),
            "assets/it's a song.wav",
            &shell,
            &mut progress,
            &cancel,
        );
        assert!(found.is_ok(), "{found:?}");
    }

    #[test]
    fn only_audio_in_the_project_is_analysed() {
        let dir = project();
        for audio in ["../song.wav", "/etc/hosts", "assets/missing.wav", ""] {
            assert!(audio_path(dir.path(), audio).is_err(), "{audio}");
        }
    }
}
