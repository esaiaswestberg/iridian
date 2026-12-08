//! Opens the project's code in another editor.

use std::process::{Command, Stdio};

use iridian_project::files;

use crate::state::State;

/// Editors that can open a file at a line, by the scheme of their links. The first one that is installed is used.
const EDITORS: [&str; 3] = ["vscode", "cursor", "zed"];

/// Opens a file of the project.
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
    let path = files::find(&project, file).ok_or_else(|| format!("There is no file {file}"))?;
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
    fn paths_are_escaped() {
        assert_eq!(encode("/a b/å?#.ts"), "/a%20b/%C3%A5%3F%23.ts");
    }
}
