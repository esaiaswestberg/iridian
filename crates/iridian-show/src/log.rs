//! What happened, for showing to the user.

use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use iridian_core::{Location, Problem};
use iridian_script::{LogEntry, LogLevel, ScriptError};
use serde::Serialize;

/// Older records are forgotten.
const CAPACITY: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogSource {
    /// Iridian itself.
    Iridian,
    /// The project's code, with `console`.
    Script,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRecord {
    /// Counts up from 1.
    pub number: u64,
    /// Milliseconds since 1970.
    pub time: u64,
    pub source: LogSource,
    pub level: LogLevel,
    pub message: String,
    pub location: Option<Location>,
}

#[derive(Default)]
struct State {
    records: VecDeque<LogRecord>,
    last: u64,
}

/// The most recent records, from anywhere in the app.
#[derive(Default)]
pub struct Log(Mutex<State>);

impl Log {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&self, source: LogSource, level: LogLevel, message: String, location: Option<Location>) {
        let time = SystemTime::now().duration_since(UNIX_EPOCH);
        let mut state = self.0.lock().unwrap();
        state.last += 1;
        let record = LogRecord {
            number: state.last,
            time: time.map_or(0, |time| time.as_millis() as u64),
            source,
            level,
            message,
            location,
        };
        if state.records.len() == CAPACITY {
            state.records.pop_front();
        }
        state.records.push_back(record);
    }

    /// Adds what Iridian itself has to say.
    pub fn write(&self, level: LogLevel, message: impl Into<String>) {
        self.add(LogSource::Iridian, level, message.into(), None);
    }

    pub fn problem(&self, problem: Problem) {
        let Problem { message, location } = problem;
        self.add(LogSource::Iridian, LogLevel::Error, message, location);
    }

    pub fn warning(&self, problem: Problem) {
        let Problem { message, location } = problem;
        self.add(LogSource::Iridian, LogLevel::Warn, message, location);
    }

    pub fn script(&self, entry: LogEntry) {
        self.add(
            LogSource::Script,
            entry.level,
            entry.message,
            entry.location,
        );
    }

    pub fn script_error(&self, error: &ScriptError) {
        let mut message = error.message.clone();
        // The first is the location.
        for caller in error.stack.iter().skip(1) {
            message += &format!("\n  called from {caller}");
        }
        let location = error.location.clone();
        self.add(LogSource::Script, LogLevel::Error, message, location);
    }

    /// The number of the latest record, or 0.
    pub fn last(&self) -> u64 {
        self.0.lock().unwrap().last
    }

    /// The records after the one with the given number, oldest first.
    pub fn since(&self, number: u64) -> Vec<LogRecord> {
        let state = self.0.lock().unwrap();
        let newer = state.records.iter().rev();
        let mut newer: Vec<_> = newer.take_while(|r| r.number > number).cloned().collect();
        newer.reverse();
        newer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_records_are_returned_and_old_ones_forgotten() {
        let log = Log::new();
        for i in 1..=CAPACITY + 10 {
            log.write(LogLevel::Info, i.to_string());
        }
        assert_eq!(log.since(0).len(), CAPACITY);
        let messages: Vec<_> = log
            .since(CAPACITY as u64 + 8)
            .into_iter()
            .map(|r| r.message)
            .collect();
        assert_eq!(messages, ["2009", "2010"]);
    }
}
