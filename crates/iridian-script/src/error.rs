//! Problems with a script, described in terms of the project's own files.

use std::{fmt, path::Path};

use deno_core::{
    ModuleSpecifier,
    error::{CoreError, CoreErrorKind, JsError},
};
use serde::{Deserialize, Serialize};

/// A place in the project's code.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Location {
    /// Relative to the project, if inside it.
    pub file: String,
    /// From 1.
    pub line: u32,
    /// From 1.
    pub column: u32,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

impl Location {
    /// Returns nothing for code that is not in a file, such as Iridian's own.
    pub(crate) fn from_url(project: &Path, url: &str, line: i64, column: i64) -> Option<Self> {
        let path = ModuleSpecifier::parse(url).ok()?.to_file_path().ok()?;
        Some(Self {
            file: relative(project, &path),
            line: line.try_into().ok()?,
            column: column.try_into().ok()?,
        })
    }
}

pub(crate) fn relative(project: &Path, path: &Path) -> String {
    let path = path.strip_prefix(project).unwrap_or(path);
    path.to_string_lossy().into_owned()
}

/// Why a script could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub struct ScriptError {
    pub message: String,
    /// Where it happened.
    pub location: Option<Location>,
    /// The calls that led there, innermost first, without Iridian's own code.
    pub stack: Vec<Location>,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.location {
            Some(location) => write!(f, "{location}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl ScriptError {
    pub(crate) fn new(message: impl Into<String>, location: Option<Location>) -> Self {
        Self {
            message: message.into(),
            stack: location.iter().cloned().collect(),
            location,
        }
    }

    pub(crate) fn from_core(project: &Path, error: &CoreError) -> Self {
        match &**error {
            CoreErrorKind::Js(error) => Self::from_js(project, error),
            other => Self::new(other.to_string(), None),
        }
    }

    pub(crate) fn from_js(project: &Path, error: &JsError) -> Self {
        let stack: Vec<_> = error
            .frames
            .iter()
            .filter_map(|frame| {
                let url = frame.file_name.as_deref()?;
                Location::from_url(project, url, frame.line_number?, frame.column_number?)
            })
            .collect();
        let message = error.exception_message.as_str();
        let message = message.strip_prefix("Uncaught ").unwrap_or(message);
        let message = message.strip_prefix("(in promise) ").unwrap_or(message);
        Self {
            message: message.into(),
            location: stack.first().cloned(),
            stack,
        }
    }
}
