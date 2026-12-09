//! Carrying on after Iridian has ended unexpectedly.
//!
//! While a project is open, `recovery.json` in the app's config directory says how it is doing. It is deleted
//! when the project is closed, so if there is one when Iridian starts, it has crashed.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::{Arc, Mutex},
    time::Duration,
};

use iridian_show::{LockedCode, Recovery};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{
    crash::{self, Reports},
    files, project,
    state::State,
};

/// How often it is saved how the show is doing.
const INTERVAL: Duration = Duration::from_secs(1);

/// If a show that was restored does not run for this long, it is not restored again by itself, as that would
/// only go wrong again.
const TOO_SOON: u64 = 30_000;

/// What is saved. Times are in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    /// Whose it is.
    process: u32,
    pub project: PathBuf,
    /// Whether it was restored then.
    restored: bool,
    opened: u64,
    saved: u64,
    pub outputs_enabled: bool,
    pub show: Recovery,
}

impl Saved {
    /// Whether to restore it without being asked.
    fn is_worth_it(&self) -> bool {
        !self.restored || self.saved.saturating_sub(self.opened) >= TOO_SOON
    }
}

/// What the user is told.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    /// When it ended, or a little earlier. Nothing if that is not known.
    time: Option<u64>,
    project: Option<PathBuf>,
    /// Whether the show has been restored.
    restored: bool,
    /// Whether the transport was paused instead of carrying on.
    paused: bool,
    /// Where the crash report is.
    report: Option<PathBuf>,
}

pub struct Keeper {
    folder: PathBuf,
    /// Nothing if another Iridian is running, whose files they are.
    files: Option<Mutex<Files>>,
    notice: Mutex<Option<Notice>>,
    /// What to restore if the user wants that.
    offered: Mutex<Option<Arc<Saved>>>,
}

#[derive(Default)]
struct Files {
    /// Which project is open, and how it was when it was last saved.
    current: Option<(u64, Saved)>,
    code: Option<Arc<LockedCode>>,
}

/// What was found when Iridian started.
#[derive(Debug, PartialEq)]
enum Found {
    Nothing,
    /// Another Iridian that is still running.
    Other,
    Crash(Box<Saved>),
    Damaged,
}

fn file(folder: &Path) -> PathBuf {
    folder.join("recovery.json")
}

fn code_file(folder: &Path) -> PathBuf {
    folder.join("recovery-code.json")
}

fn find(folder: &Path, is_running: impl Fn(u32) -> bool) -> Found {
    let text = match files::read(&file(folder)) {
        Ok(Some(text)) => text,
        Ok(None) => return Found::Nothing,
        Err(_) => return Found::Damaged,
    };
    let Ok(mut saved) = serde_json::from_str::<Saved>(&text) else {
        return Found::Damaged;
    };
    if is_running(saved.process) {
        return Found::Other;
    }
    if saved.show.locked {
        let code = files::read(&code_file(folder)).ok().flatten();
        let code = code.and_then(|code| serde_json::from_str(&code).ok());
        saved.show.code = code.map(Arc::new);
    }
    Found::Crash(Box::new(saved))
}

/// Whether a process is an Iridian like this one.
#[cfg(target_os = "macos")]
fn is_iridian(process: u32) -> bool {
    let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as long as it says.
    let length = unsafe {
        libc::proc_pidpath(
            process.cast_signed(),
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
        )
    };
    let path = &buffer[..usize::try_from(length).unwrap_or(0)];
    let own = std::env::current_exe();
    let name = own.as_ref().ok().and_then(|own| own.file_name());
    process != self::process::id()
        && name.is_some_and(|name| path.ends_with(name.as_encoded_bytes()))
}

#[cfg(not(target_os = "macos"))]
fn is_iridian(_process: u32) -> bool {
    false
}

fn delete(path: &Path) {
    let _ = fs::remove_file(path);
}

impl Keeper {
    /// Finds out whether Iridian has ended unexpectedly. Returns what to restore, if anything. `wanted` is the
    /// project that Iridian was started with.
    pub fn start(
        folder: PathBuf,
        reports: &Arc<Reports>,
        wanted: Option<&Path>,
    ) -> (Self, Option<Arc<Saved>>) {
        let found = find(&folder, is_iridian);
        let mut keeper = Self {
            folder,
            files: Some(Mutex::default()),
            notice: Mutex::default(),
            offered: Mutex::default(),
        };
        match found {
            Found::Nothing => {}
            Found::Other => keeper.files = None,
            Found::Damaged => {
                let damaged = keeper.folder.join("recovery.damaged.json");
                if fs::rename(file(&keeper.folder), damaged).is_err() {
                    delete(&file(&keeper.folder));
                }
                *keeper.notice.lock().unwrap() = Some(Notice {
                    time: None,
                    project: None,
                    restored: false,
                    paused: false,
                    report: reports.crashed(None),
                });
            }
            Found::Crash(saved) => {
                let other = wanted.is_some_and(|wanted| {
                    wanted.canonicalize().ok().as_ref() != Some(&saved.project)
                });
                let restore = saved.is_worth_it() && !other;
                let playback = &saved.show.playback;
                *keeper.notice.lock().unwrap() = Some(Notice {
                    time: Some(saved.saved),
                    project: Some(saved.project.clone()),
                    restored: restore,
                    paused: playback.playing
                        && playback.source == iridian_core::transport::ClockSource::Audio,
                    report: reports.crashed(Some(&format!(
                        "Project: {}\nOpened: {}\nLast saved: {}\nShow Lock: {}",
                        saved.project.display(),
                        crash::time(saved.opened),
                        crash::time(saved.saved),
                        saved.show.locked
                    ))),
                });
                let saved = Arc::new(*saved);
                if restore {
                    return (keeper, Some(saved));
                }
                *keeper.offered.lock().unwrap() = Some(saved);
            }
        }
        (keeper, None)
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice.lock().unwrap().clone()
    }

    /// What the user was told that has not been restored.
    pub fn take_offer(&self) -> Option<Arc<Saved>> {
        self.offered.lock().unwrap().take()
    }

    /// A project is about to be opened, which may be what makes Iridian crash. `id` must be its id.
    pub fn opening(&self, id: u64, project: &Path, outputs_enabled: bool, from: Option<&Saved>) {
        let now = crash::now();
        let saved = Saved {
            process: process::id(),
            project: project.into(),
            restored: from.is_some(),
            opened: now,
            saved: now,
            outputs_enabled,
            show: from.map(|from| from.show.clone()).unwrap_or_default(),
        };
        let Some(files) = &self.files else { return };
        let mut files = files.lock().unwrap();
        files.code = None;
        let _ = self.write(&mut files, id, saved);
    }

    /// No project is open any more.
    pub fn closed(&self) {
        if let Some(files) = &self.files {
            *files.lock().unwrap() = Files::default();
            delete(&file(&self.folder));
            delete(&code_file(&self.folder));
        }
    }

    /// Saves how a project is doing, if it is still open.
    fn save(&self, id: u64, outputs_enabled: bool, show: Recovery) {
        let Some(files) = &self.files else { return };
        let mut files = files.lock().unwrap();
        let Some((current, before)) = &files.current else {
            return;
        };
        if *current != id {
            return;
        }
        let saved = Saved {
            saved: crash::now(),
            outputs_enabled,
            show,
            ..before.clone()
        };
        let same = Saved {
            saved: before.saved,
            ..saved.clone()
        } == *before;
        // Even if nothing has changed, so that it is known how long it has been running.
        if !same || saved.saved.saturating_sub(before.saved) >= TOO_SOON / 2 {
            // It is tried again the next time.
            let _ = self.write(&mut files, id, saved);
        }
    }

    fn write(&self, files: &mut Files, id: u64, saved: Saved) -> io::Result<()> {
        // Before what refers to it.
        if let Some(code) = &saved.show.code
            && !files.code.as_ref().is_some_and(|c| Arc::ptr_eq(c, code))
        {
            files::write(&code_file(&self.folder), &serde_json::to_string(&**code)?)?;
            files.code = Some(code.clone());
        }
        files::write(&file(&self.folder), &serde_json::to_string_pretty(&saved)?)?;
        files.current = Some((id, saved));
        Ok(())
    }
}

/// Keeps saving how the show is doing.
pub fn start_saving(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(INTERVAL);
            let state = app.state::<State>();
            let show = {
                let open = state.open.lock().unwrap();
                open.as_ref().map(|open| (open.id, open.session.recovery()))
            };
            if let Some((id, show)) = show {
                // Not while the project is locked, as that would hold up everything else.
                state.recovery.save(id, state.outputs_enabled(), show);
            }
        }
    });
}

#[tauri::command]
pub fn dismiss_recovery(state: tauri::State<State>) {
    *state.recovery.notice.lock().unwrap() = None;
    state.recovery.take_offer();
}

/// Restores a show that was not restored by itself, or only opens its project.
#[tauri::command]
pub fn restore(app: AppHandle, show: bool) {
    let state = app.state::<State>();
    let Some(saved) = state.recovery.take_offer() else {
        return;
    };
    *state.recovery.notice.lock().unwrap() = None;
    match show {
        true => project::restore(&app, saved),
        false => project::open(&app, saved.project.clone()),
    }
}

/// Shows the crash report in the Finder.
#[tauri::command(async)]
pub fn show_crash_report(state: tauri::State<State>) {
    if let Some(report) = state.recovery.notice().and_then(|notice| notice.report) {
        crash::reveal(&report);
    }
}

/// Has the user report the crash. Iridian itself sends nothing.
#[tauri::command(async)]
pub fn report_crash(state: tauri::State<State>) {
    show_crash_report(state);
    crash::open_issue();
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "/show";

    fn keeper(folder: &Path) -> Keeper {
        Keeper {
            folder: folder.into(),
            files: Some(Mutex::default()),
            notice: Mutex::default(),
            offered: Mutex::default(),
        }
    }

    fn found(folder: &Path) -> Option<Saved> {
        match find(folder, |_| false) {
            Found::Crash(saved) => Some(*saved),
            _ => None,
        }
    }

    #[test]
    fn only_a_crash_leaves_something_behind() {
        let dir = tempfile::tempdir().unwrap();
        let keeper = keeper(dir.path());
        assert_eq!(find(dir.path(), |_| false), Found::Nothing);
        keeper.opening(1, Path::new(PROJECT), true, None);
        let show = Recovery {
            blackout: true,
            ..Default::default()
        };
        keeper.save(1, false, show.clone());
        // Of a project that has been closed.
        keeper.save(7, true, Recovery::default());
        let saved = found(dir.path()).unwrap();
        assert_eq!((saved.show, saved.outputs_enabled), (show, false));
        assert_eq!(saved.project, Path::new(PROJECT));
        assert_eq!(find(dir.path(), |_| true), Found::Other);

        keeper.closed();
        keeper.save(1, true, Recovery::default());
        assert_eq!(find(dir.path(), |_| false), Found::Nothing);
    }

    #[test]
    fn what_crashes_again_at_once_is_not_restored_again() {
        let dir = tempfile::tempdir().unwrap();
        let keeper = keeper(dir.path());
        keeper.opening(1, Path::new(PROJECT), true, None);
        let first = found(dir.path()).unwrap();
        assert!(first.is_worth_it());
        keeper.opening(2, Path::new(PROJECT), true, Some(&first));
        let second = found(dir.path()).unwrap();
        assert!(!second.is_worth_it());
        let later = Saved {
            saved: second.opened + TOO_SOON,
            ..second
        };
        assert!(later.is_worth_it());
    }

    #[test]
    fn damage_does_not_matter() {
        let dir = tempfile::tempdir().unwrap();
        let reports = Arc::new(Reports::new(dir.path().join("reports")));
        for text in ["", "{", "[]", "{\"process\": 1}", "\u{0}\u{0}"] {
            fs::write(file(dir.path()), text).unwrap();
            let (keeper, restore) = Keeper::start(dir.path().into(), &reports, None);
            assert!(restore.is_none());
            assert!(keeper.notice().is_some_and(|notice| !notice.restored));
            assert_eq!(find(dir.path(), |_| false), Found::Nothing);
        }
        // What was running with Show Lock on can be damaged too.
        let keeper = keeper(dir.path());
        keeper.opening(1, Path::new(PROJECT), true, None);
        let show = Recovery {
            locked: true,
            ..Default::default()
        };
        keeper.save(1, true, show.clone());
        fs::write(code_file(dir.path()), "{").unwrap();
        assert_eq!(found(dir.path()).unwrap().show, show);
    }
}
