//! What happens outside a script that it has to know.

use std::{
    collections::{HashSet, VecDeque},
    sync::{Arc, Mutex},
};

use iridian_core::control::ControlInput;
use serde::Serialize;

/// What a script that does not take anything out can miss. The latest is what counts.
const CAPACITY: usize = 10_000;

/// Matches `Input` in packages/sdk/src/bridge.ts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Input {
    Control {
        /// The position of the control among all.
        control: usize,
        /// Goes up with every input.
        #[serde(skip)]
        seq: u64,
        input: ControlInput,
    },
}

/// Where inputs wait for the script's next frame.
#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<VecDeque<Input>>>);

impl Inbox {
    /// Never waits for the script.
    pub fn push(&self, input: Input) {
        let mut inbox = self.0.lock().unwrap();
        if inbox.len() == CAPACITY {
            inbox.pop_front();
        }
        inbox.push_back(input);
    }

    /// What is for one frame. A button is pressed or let go of at most once, so that a short tap is
    /// not over before anything has noticed.
    pub(crate) fn take(&self) -> Vec<Input> {
        let mut inbox = self.0.lock().unwrap();
        let mut buttons = HashSet::new();
        let end = inbox.iter().position(|input| match input {
            Input::Control {
                control,
                input: ControlInput::Press { .. },
                ..
            } => !buttons.insert(*control),
            Input::Control { .. } => false,
        });
        let end = end.unwrap_or(inbox.len());
        inbox.drain(..end).collect()
    }
}
