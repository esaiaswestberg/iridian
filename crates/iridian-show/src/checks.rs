//! Checks the types of a project's code whenever it changes, and reports what is wrong.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{self, Sender},
    },
    thread::JoinHandle,
};

use iridian_core::Problem;
use iridian_script::LogLevel;

use crate::{Log, TypeChecker};

/// There may be thousands of errors if a type that is used everywhere is wrong.
const MOST_REPORTED: usize = 20;

/// Checks types in the background.
pub struct Checks {
    requests: Option<Sender<()>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    errors: Arc<Mutex<Vec<Problem>>>,
}

impl Checks {
    pub fn start(checker: TypeChecker, project: &Path, log: Arc<Log>) -> std::io::Result<Self> {
        let (requests, received) = mpsc::channel::<()>();
        let stop = Arc::new(AtomicBool::new(false));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let project = project.to_path_buf();
        let run = {
            let (stop, errors) = (stop.clone(), errors.clone());
            move || {
                let mut failed = false;
                if let Err(error) = checker.set_up(&project) {
                    let message =
                        format!("What checks types could not be set up in the project: {error}");
                    log.write(LogLevel::Warn, message);
                }
                while received.recv().is_ok() {
                    // One check is enough for all changes so far.
                    while received.try_recv().is_ok() {}
                    match checker.check(&project, || stop.load(SeqCst)) {
                        Ok(found) => {
                            failed = false;
                            let before =
                                std::mem::replace(&mut *errors.lock().unwrap(), found.clone());
                            report(&log, &before, &found);
                        }
                        Err(_) if stop.load(SeqCst) => return,
                        Err(error) if !failed => {
                            failed = true;
                            let message = format!("Types could not be checked: {error}");
                            log.write(LogLevel::Warn, message);
                        }
                        Err(_) => {}
                    }
                }
            }
        };
        let thread = std::thread::Builder::new()
            .name("type checks".into())
            .spawn(run)?;
        Ok(Self {
            requests: Some(requests),
            stop,
            thread: Some(thread),
            errors,
        })
    }

    /// Something that says that the code has changed.
    pub fn request(&self) -> impl Fn() + Send + 'static {
        let requests = self.requests.clone();
        move || {
            if let Some(requests) = &requests {
                let _ = requests.send(());
            }
        }
    }

    /// What was wrong when the code was last checked.
    pub fn errors(&self) -> Vec<Problem> {
        self.errors.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.errors.lock().unwrap().len()
    }
}

impl Drop for Checks {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Only about what is new, as errors can stay for a while, and move with the code around them.
fn report(log: &Log, before: &[Problem], found: &[Problem]) {
    let file = |problem: &Problem| problem.location.as_ref().map(|l| l.file.clone());
    let same = |a: &Problem, b: &Problem| a.message == b.message && file(a) == file(b);
    let mut known: Vec<_> = before.iter().collect();
    let mut new = Vec::new();
    for problem in found {
        match known.iter().position(|other| same(problem, other)) {
            Some(i) => {
                known.swap_remove(i);
            }
            None => new.push(problem),
        }
    }
    for problem in new.iter().take(MOST_REPORTED) {
        log.warning((*problem).clone());
    }
    if new.len() > MOST_REPORTED {
        let message = format!("There are {} more type errors", new.len() - MOST_REPORTED);
        log.write(LogLevel::Warn, message);
    }
    if found.iter().any(|p| {
        p.message.contains("module '@iridian-dmx/sdk'")
            || p.message.contains("module '@iridian/sdk'")
    }) && !new.is_empty()
    {
        log.write(
            LogLevel::Warn,
            "tsconfig.json does not say where @iridian-dmx/sdk is. Add \"extends\": \"./.iridian/tsconfig.json\" to it, and remove \"paths\"",
        );
    }
    if found.is_empty() && !before.is_empty() {
        log.write(LogLevel::Info, "There are no more type errors");
    }
}
