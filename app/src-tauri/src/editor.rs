//! Opens the project's code in an editor.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::state::State;

/// Editors that can open a file at a line, by the scheme of their links. The first one that is installed is used.
const EDITORS: [&str; 3] = ["vscode", "cursor", "zed"];

/// Opens a file of the project, until there is an editor in the app.
#[tauri::command(async)]
pub fn open_location(
    state: tauri::State<State>,
    file: &str,
    line: u32,
    column: u32,
) -> Result<(), String> {
    let project = match &*state.open.lock().unwrap() {
        Some(open) => open.session.project().to_owned(),
        None => return Err("No project is open".into()),
    };
    let path = find(&project, file).ok_or_else(|| format!("There is no file {file}"))?;
    let encoded = encode(&path.to_string_lossy());
    let link = |scheme| format!("{scheme}://file{encoded}:{line}:{column}");
    let opened = EDITORS.iter().any(|scheme| open(&[&link(scheme)]))
        // With `-t`, as macOS takes `.ts` files for videos.
        || open(&["-t", &path.to_string_lossy()]);
    match opened {
        true => Ok(()),
        false => Err(format!("Could not open {file}")),
    }
}

fn open(args: &[&str]) -> bool {
    let status = Command::new("/usr/bin/open")
        .args(args)
        .stderr(Stdio::null())
        .status();
    status.is_ok_and(|status| status.success())
}

/// The path of a file, if it is inside the project.
fn find(project: &Path, file: &str) -> Option<PathBuf> {
    let path = project.join(file).canonicalize().ok()?;
    (path.starts_with(project) && path.is_file()).then_some(path)
}

/// Escapes a path for use in a link.
fn encode(path: &str) -> String {
    let encode = |byte: u8| match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => {
            char::from(byte).to_string()
        }
        _ => format!("%{byte:02X}"),
    };
    path.bytes().map(encode).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_of_the_project_are_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let project = root.join("show");
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("src/main.ts"), "").unwrap();
        std::fs::write(root.join("secret.ts"), "").unwrap();
        let expected = Some(project.join("src/main.ts"));
        assert_eq!(find(&project, "src/main.ts"), expected);
        for file in ["src", "src/nope.ts", "../secret.ts", "iridian://sdk", ""] {
            assert_eq!(find(&project, file), None, "{file}");
        }
    }

    #[test]
    fn paths_are_escaped() {
        assert_eq!(encode("/a b/å?#.ts"), "/a%20b/%C3%A5%3F%23.ts");
    }
}
