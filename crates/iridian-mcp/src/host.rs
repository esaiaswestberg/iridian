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
    /// Errors and warnings while loading, with their locations. Type errors that the change made
    /// are among them, if types were checked in time.
    pub problems: Vec<String>,
    /// How many type errors the project has, once the check that covers the change has ended. None
    /// if it took too long, or types are not checked.
    pub type_errors: Option<usize>,
}

/// A time, as show code writes one: seconds, a timecode string such as `"00:01:30:00"`,
/// `{ "bar": 17, "beat": 1 }` with a tempo map, or `{ "marker": "chorus" }`.
pub type Time = serde_json::Value;

/// What is wrong, and what was logged.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Diagnostics {
    /// `running`, `failed`, `stopped` or `loading`.
    pub script: String,
    /// Each as `file:line:column: message`.
    pub type_errors: Vec<String>,
    /// Whether the types of the code as it is on disk have been checked.
    pub types_checked: bool,
    /// What was logged, oldest first.
    pub records: Vec<LogEntry>,
    /// The number of the last record there is, to ask for those after it next time.
    pub last: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LogEntry {
    pub number: u64,
    /// `debug`, `info`, `warn` or `error`.
    pub level: String,
    /// `script` for the show's `console`, or `iridian`.
    pub source: String,
    pub message: String,
    /// `file:line:column`.
    pub location: Option<String>,
}

/// The values of a DMX universe.
#[derive(Clone, Debug, PartialEq)]
pub struct Universe {
    /// 512 of them.
    pub values: Vec<u8>,
    /// What each channel that is patched is, by its number from 1: the fixture, and the channel's
    /// attribute.
    pub owners: Vec<(usize, String)>,
}

/// Where a picture is taken from.
#[derive(Clone, Debug, PartialEq)]
pub enum Camera {
    /// `audience`, `front`, `top`, `side`, or the name of a camera saved in the app's stage view.
    Named(String),
    /// In metres, in stage coordinates, with the vertical field of view in degrees.
    At {
        position: [f64; 3],
        target: [f64; 3],
        fov: f64,
    },
}

/// A picture of the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Render {
    pub camera: Camera,
    pub width: u32,
    pub height: u32,
    /// The look at a time of the transport, worked out offline, instead of the look now.
    pub at: Option<Time>,
}

/// Pictures of a section of the show, worked out offline.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanRequest {
    pub camera: Camera,
    pub from: Time,
    pub to: Time,
    /// Seconds between pictures.
    pub every: f64,
    /// Of each picture.
    pub width: u32,
    pub height: u32,
}

pub struct Span {
    /// A PNG with the pictures in a grid, each with its time.
    pub image: Vec<u8>,
    /// What runs at each of those times.
    pub summary: String,
}

/// What the transport is told to do.
#[derive(Clone, Debug, PartialEq)]
pub enum TransportCommand {
    Play,
    Pause,
    Seek(Time),
    /// Plays the section over and over.
    Loop(Time, Time),
    ClearLoop,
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

    /// Analyses a song of the project, `file` from the project, and writes its analysis next to it.
    /// Asks the user first if there is one already, and before a program that the project names runs
    /// for the first time. `provider` is `iridian` for the analyser in Iridian, `project` for the one
    /// that `iridian.json` names, or nothing for that one if there is one. Returns where the analysis
    /// was written, from the project. Blocks until it is done, which can take minutes.
    fn analyse(&self, file: &str, provider: Option<&str>) -> Result<String, String>;

    /// The fixture types of the project that runs, with their modes, attributes and ranges.
    fn fixtures(&self) -> Result<serde_json::Value, String>;

    /// The typings of the packages that the app provides, by path, such as `sdk/index.d.ts`.
    fn typings(&self) -> Vec<(String, String)>;

    /// The type errors, the script's state, and the log after the record `since`, or its last few.
    fn diagnostics(&self, since: Option<u64>) -> Result<Diagnostics, String>;

    /// The values of fixtures' attributes, what runs, where cue stacks are, and the transport and
    /// tempo: now, or at a time of the transport, worked out offline. `fixtures` narrows it down to
    /// fixtures with those ids, or in groups or with tags of those names.
    fn state(&self, fixtures: &[String], at: Option<Time>) -> Result<serde_json::Value, String>;

    /// A universe as it is sent now, by its number.
    fn dmx(&self, universe: u16) -> Result<Universe, String>;

    /// A PNG of the 3D view.
    fn render(&self, render: Render) -> Result<Vec<u8>, String>;

    fn render_span(&self, span: SpanRequest) -> Result<Span, String>;

    /// Says what the transport does then.
    fn transport(&self, command: TransportCommand) -> Result<String, String>;
}
