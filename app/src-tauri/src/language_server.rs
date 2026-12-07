//! Runs TypeScript's language server for the editor, and relays messages between the two.

use std::{
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc,
    },
};

use tauri::ipc::Channel;

use crate::state::State;

/// No message is nearly as large.
const MAX_LENGTH: usize = 100_000_000;

/// Stops when dropped.
pub struct LanguageServer {
    id: u32,
    child: Child,
    messages: mpsc::Sender<String>,
}

impl Drop for LanguageServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts one for a project, instead of any other, and returns its id. Its messages go to the channel. Null means that it has stopped.
#[tauri::command(async)]
pub fn start_language_server(
    state: tauri::State<State>,
    project: PathBuf,
    channel: Channel<Option<String>>,
) -> Result<u32, String> {
    let checker = state.type_checker.as_ref();
    let checker = checker.ok_or("This build of Iridian has no TypeScript compiler")?;
    let mut server = state.language_server.lock().unwrap();
    *server = None;
    // Everything else is more important.
    let mut child = Command::new("/usr/bin/nice")
        .args(["-n", "10"])
        .arg(checker.compiler())
        .args(["--lsp", "--stdio"])
        .current_dir(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start the language server: {error}"))?;
    let mut stdin = child.stdin.take().expect("it is piped");
    let mut stdout = BufReader::new(child.stdout.take().expect("it is piped"));
    let (messages, outgoing) = mpsc::channel::<String>();
    // On threads of their own, as the server can be busy.
    std::thread::spawn(move || {
        for message in outgoing {
            let header = format!("Content-Length: {}\r\n\r\n", message.len());
            let sent = stdin.write_all((header + message.as_str()).as_bytes());
            if sent.and_then(|()| stdin.flush()).is_err() {
                return;
            }
        }
    });
    std::thread::spawn(move || {
        while let Ok(Some(message)) = read(&mut stdout) {
            let _ = channel.send(Some(message));
        }
        let _ = channel.send(None);
    });
    static LAST_ID: AtomicU32 = AtomicU32::new(0);
    let id = LAST_ID.fetch_add(1, Relaxed) + 1;
    *server = Some(LanguageServer {
        id,
        child,
        messages,
    });
    Ok(id)
}

#[tauri::command]
pub fn send_to_language_server(state: tauri::State<State>, id: u32, messages: Vec<String>) {
    let server = state.language_server.lock().unwrap();
    if let Some(server) = server.as_ref().filter(|server| server.id == id) {
        for message in messages {
            let _ = server.messages.send(message);
        }
    }
}

#[tauri::command(async)]
pub fn stop_language_server(state: tauri::State<State>, id: u32) {
    let mut server = state.language_server.lock().unwrap();
    if server.as_ref().is_some_and(|server| server.id == id) {
        *server = None;
    }
}

/// Reads a message. There is none if the stream has ended.
fn read(stream: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok().filter(|n| *n <= MAX_LENGTH);
        }
    }
    let length = length.ok_or(io::ErrorKind::InvalidData)?;
    let mut message = vec![0; length];
    stream.read_exact(&mut message)?;
    String::from_utf8(message)
        .map(Some)
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read() {
        let mut stream =
            &b"Content-Length: 3\r\nContent-Type: x\r\n\r\n\xc3\xa5!content-length:2\r\n\r\n{}"[..];
        assert_eq!(read(&mut stream).unwrap().as_deref(), Some("å!"));
        assert_eq!(read(&mut stream).unwrap().as_deref(), Some("{}"));
        assert_eq!(read(&mut stream).unwrap(), None);
        assert!(read(&mut &b"Content-Length: x\r\n\r\n"[..]).is_err());
    }
}
