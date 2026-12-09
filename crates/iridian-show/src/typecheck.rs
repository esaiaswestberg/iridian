//! Checks the types of a project's code, in a process of its own.

use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use iridian_core::{Location, Problem};

/// Where the project's editor and compiler find what Iridian provides.
const TYPES_FOLDER: &str = ".iridian/types";
const BASE_CONFIG: &str = ".iridian/tsconfig.json";
const CONFIG: &str = "tsconfig.json";

/// It takes far less.
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// `paths` makes the app's own typings win over those in `node_modules`. The old names, `@iridian/...`, are
/// there for projects written before the packages were renamed (see ADR-0025).
const BASE_CONFIG_TEXT: &str = r#"// Iridian overwrites this file.
{
  "compilerOptions": {
    "target": "ES2023",
    "lib": ["ES2023"],
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "types": [],
    "strict": true,
    "isolatedModules": true,
    "skipLibCheck": true,
    "noEmit": true,
    "paths": {
      "@iridian-dmx/sdk": ["./types/sdk/index.d.ts"],
      "@iridian-dmx/sdk/stage": ["./types/sdk/stage.d.ts"],
      "@iridian-dmx/fixtures-generic": ["./types/fixtures-generic/index.d.ts"],
      "@iridian/sdk": ["./types/sdk/index.d.ts"],
      "@iridian/sdk/stage": ["./types/sdk/stage.d.ts"],
      "@iridian/fixtures-generic": ["./types/fixtures-generic/index.d.ts"],
      "@fixtures/*": ["../fixtures/*"]
    }
  }
}
"#;

const CONFIG_TEXT: &str = r#"{
  "extends": "./.iridian/tsconfig.json",
  "include": ["src", "fixtures"]
}
"#;

/// The TypeScript compiler, and the typings of what Iridian provides.
#[derive(Clone, Debug)]
pub struct TypeChecker {
    compiler: PathBuf,
    types: PathBuf,
}

impl TypeChecker {
    /// Finds them in a folder. Nothing if they are not there.
    pub fn find(resources: &Path) -> Option<Self> {
        let checker = Self {
            compiler: resources.join("typescript/tsc"),
            types: resources.join("types"),
        };
        (checker.compiler.is_file() && checker.types.is_dir()).then_some(checker)
    }

    /// The path of the compiler, which is also a language server.
    pub fn compiler(&self) -> &Path {
        &self.compiler
    }

    /// Writes the files that a project needs for its types to be checked, in Iridian and elsewhere.
    pub fn set_up(&self, project: &Path) -> io::Result<()> {
        for package in fs::read_dir(&self.types)? {
            let package = package?;
            let to = project.join(TYPES_FOLDER).join(package.file_name());
            fs::create_dir_all(&to)?;
            for file in fs::read_dir(package.path())? {
                let file = file?;
                let text = fs::read_to_string(file.path())?;
                write_if_different(&to.join(file.file_name()), &text)?;
            }
        }
        write_if_different(&project.join(BASE_CONFIG), BASE_CONFIG_TEXT)?;
        if !project.join(CONFIG).exists() {
            fs::write(project.join(CONFIG), CONFIG_TEXT)?;
        }
        Ok(())
    }

    /// Checks all of a project's code. Gives up once `stop` says so.
    pub fn check(&self, project: &Path, stop: impl Fn() -> bool) -> io::Result<Vec<Problem>> {
        // Everything else is more important.
        let mut child = Command::new("/usr/bin/nice")
            .args(["-n", "10"])
            .arg(&self.compiler)
            .args(["--project", CONFIG, "--noEmit", "--pretty", "false"])
            .current_dir(project)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdout = child.stdout.take().expect("it is piped");
        let reader = std::thread::spawn(move || {
            let mut output = Vec::new();
            stdout.read_to_end(&mut output).map(|_| output)
        });
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if started.elapsed() > TIME_LIMIT || stop() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let output = reader.join().expect("reading does not panic")?;
        let output = String::from_utf8_lossy(&output);
        let problems = parse(&output);
        if !status.success() && problems.is_empty() {
            return Err(io::Error::other(format!("{status}: {}", output.trim())));
        }
        Ok(problems)
    }
}

/// Files that stay the same are left alone, as others may watch them.
fn write_if_different(path: &Path, text: &str) -> io::Result<()> {
    match fs::read_to_string(path) {
        Ok(before) if before == text => Ok(()),
        _ => fs::write(path, text),
    }
}

/// Finds the errors in the output of the compiler, which are like this:
///
/// ```text
/// src/main.ts(3,5): error TS2322: Type 'string' is not assignable to type 'number'.
///   More about it.
/// error TS18003: No inputs were found.
/// ```
fn parse(output: &str) -> Vec<Problem> {
    let mut problems: Vec<Problem> = Vec::new();
    for line in output.lines() {
        if line.starts_with(' ') {
            if let Some(problem) = problems.last_mut() {
                problem.message += &format!("\n{line}");
            }
        } else if let Some((place, message)) = line.split_once("error TS")
            && let Some((_code, message)) = message.split_once(": ")
        {
            problems.push(Problem {
                message: message.into(),
                location: place.strip_suffix("): ").and_then(location),
            });
        }
    }
    problems
}

/// From `src/main.ts(3,5`.
fn location(text: &str) -> Option<Location> {
    let (file, place) = text.rsplit_once('(')?;
    let (line, column) = place.split_once(',')?;
    Some(Location {
        file: file.into(),
        line: line.parse().ok()?,
        column: column.parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_found() {
        let output = "src/a (b).ts(3,15): error TS2322: Type 'x' is not assignable to type 'y'.
  It really is not.
error TS18003: No inputs were found in config file: 'tsconfig.json'.
Found 2 errors.
";
        let problems: Vec<_> = parse(output).iter().map(Problem::to_string).collect();
        assert_eq!(
            problems,
            [
                "src/a (b).ts:3:15: Type 'x' is not assignable to type 'y'.\n  It really is not.",
                "No inputs were found in config file: 'tsconfig.json'."
            ]
        );
    }
}
