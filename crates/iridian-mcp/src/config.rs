//! Where the app keeps the token and the port, so that the bridge finds them too.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The port, unless the settings say otherwise.
pub const DEFAULT_PORT: u16 = 47323;
/// The path of the server.
pub const PATH: &str = "/mcp";
/// The token's file, in the app's config directory.
pub const TOKEN_FILE: &str = "mcp-token";
/// The app's settings, in the same directory.
pub const SETTINGS_FILE: &str = "settings.json";
/// The app's identifier, which names its config directory.
const IDENTIFIER: &str = "io.github.esaiaswestberg.iridian";

/// The app's config directory, as Tauri has it.
pub fn config_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support").join(IDENTIFIER));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or(home.join(".config"), PathBuf::from);
    Some(config.join(IDENTIFIER))
}

/// The token, if there is one.
pub fn read_token(dir: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(dir.join(TOKEN_FILE)) {
        Ok(token) if !token.trim().is_empty() => Ok(Some(token.trim().to_owned())),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The token, made if there is none yet.
pub fn token(dir: &Path) -> io::Result<String> {
    match read_token(dir)? {
        Some(token) => Ok(token),
        None => new_token(dir),
    }
}

/// Replaces the token with a new one, which only the user can read.
pub fn new_token(dir: &Path) -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    fs::create_dir_all(dir)?;
    let temporary = dir.join(format!("{TOKEN_FILE}.tmp"));
    let _ = fs::remove_file(&temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temporary)?.write_all(token.as_bytes())?;
    fs::rename(temporary, dir.join(TOKEN_FILE))?;
    Ok(token)
}

/// The port in the app's settings, or the default.
pub fn read_port(dir: &Path) -> u16 {
    let settings = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap_or_default();
    let settings: serde_json::Value = serde_json::from_str(&settings).unwrap_or_default();
    settings
        .get("aiPort")
        .and_then(serde_json::Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .filter(|&port| port != 0)
        .unwrap_or(DEFAULT_PORT)
}

/// Whether two tokens are the same, taking as long whatever they are.
pub fn same_token(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_kept_until_a_new_one_is_made() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_token(dir.path()).unwrap(), None);
        let first = token(dir.path()).unwrap();
        assert_eq!(first.len(), 64);
        assert_eq!(token(dir.path()).unwrap(), first);
        let second = new_token(dir.path()).unwrap();
        assert_ne!(second, first);
        assert_eq!(read_token(dir.path()).unwrap(), Some(second));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join(TOKEN_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn the_port_comes_from_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_port(dir.path()), DEFAULT_PORT);
        fs::write(dir.path().join(SETTINGS_FILE), r#"{ "aiPort": 5000 }"#).unwrap();
        assert_eq!(read_port(dir.path()), 5000);
        fs::write(dir.path().join(SETTINGS_FILE), r#"{ "aiPort": 70000 }"#).unwrap();
        assert_eq!(read_port(dir.path()), DEFAULT_PORT);
    }

    #[test]
    fn tokens_are_compared_whole() {
        assert!(same_token(b"abc", b"abc"));
        assert!(!same_token(b"abc", b"abd"));
        assert!(!same_token(b"abc", b"abcd"));
        assert!(!same_token(b"", b"a"));
    }
}
