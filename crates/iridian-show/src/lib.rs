//! Runs a project: ties together the engine, the script and the outputs.

mod log;
pub mod offline;
mod outputs;
mod session;

pub use log::{Log, LogRecord, LogSource};
pub use outputs::OutputInfo;
pub use session::{OpenError, ScriptState, ScriptStatus, Session};
