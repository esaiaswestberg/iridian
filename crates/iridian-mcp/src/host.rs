//! What the server needs from the app. See ADR-0027.

use std::path::PathBuf;

use serde::Serialize;

/// The project that the app has open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// Its folder, canonical, so that paths can be compared with it.
    pub path: PathBuf,
    /// Whether Show Lock is on.
    pub locked: bool,
}

/// How loading the code went, after files were changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoadReport {
    /// `running`, `failed`, `stopped`, or `loading` if it took too long to tell.
    pub state: String,
    /// Errors and warnings while loading, with their locations.
    pub problems: Vec<String>,
}

/// The app, as the server sees it. Methods may block, and are not called on the server's own threads
/// when they do.
pub trait Host: Send + Sync + 'static {
    /// Nothing if no project is open.
    fn project(&self) -> Option<Project>;

    /// The files with changes in the built-in editor that are not saved, relative to the project.
    fn unsaved(&self) -> Vec<String>;

    /// Changes to files load nothing until [`Host::finish_changes`] or [`Host::release_reloads`].
    fn hold_reloads(&self);

    /// Loads the code once, for every change since [`Host::hold_reloads`], and says how that went.
    /// Blocks until it is known, or for at most a few seconds.
    fn finish_changes(&self) -> LoadReport;

    /// Changes to files load again, from now on, without loading the code for those made meanwhile.
    fn release_reloads(&self);

    /// Asks the user in the app. Blocks until they answer. False if they say no, or do not answer in
    /// time.
    fn confirm(&self, title: &str, message: &str) -> bool;

    /// The fixture types of the project that runs, with their modes, attributes and ranges.
    fn fixtures(&self) -> Result<serde_json::Value, String>;

    /// The typings of the packages that the app provides, by path, such as `sdk/index.d.ts`.
    fn typings(&self) -> Vec<(String, String)>;
}
