//! What happens outside a script that it has to know.

use std::{
    collections::{HashMap, HashSet, VecDeque},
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
    /// A MIDI device has sent a message.
    Midi {
        /// The position of the device among all that the script uses.
        device: usize,
        data: Vec<u8>,
        /// Whether this is only about the state that it is in, and not something new.
        again: bool,
        /// Goes up with everything that comes from devices and other apps.
        #[serde(skip)]
        seq: u64,
    },
    /// A MIDI device has come or gone.
    MidiConnected { device: usize, connected: bool },
    /// An OSC message was received.
    Osc {
        address: String,
        #[serde(flatten)]
        message: OscState,
        /// Whether this is only about the state that something is in, and not something new.
        again: bool,
        /// As for MIDI.
        #[serde(skip)]
        seq: u64,
    },
}

/// The last OSC message to an address.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OscState {
    pub args: Vec<OscValue>,
    /// Where it is from, and where answers go.
    pub from: String,
}

/// What comes with an OSC message.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OscValue {
    Number(f64),
    Text(String),
    Bool(bool),
    Nil,
}

impl OscState {
    /// Whether a button that sends this is pressed. Nothing if it is not that of a button.
    fn is_pressed(&self) -> Option<bool> {
        match self.args[..] {
            [OscValue::Number(value)] if value.is_finite() => Some(value > 0.0),
            [OscValue::Bool(value)] => Some(value),
            _ => None,
        }
    }
}

/// What is known of a MIDI device when a script starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidiState {
    pub connected: bool,
    /// What it has sent that still matters, such as where its faders are.
    pub messages: Vec<Vec<u8>>,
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
        let mut osc = HashMap::new();
        let end = inbox.iter().position(|input| match input {
            Input::Control {
                control,
                input: ControlInput::Press { .. },
                ..
            } => !buttons.insert((None, *control)),
            Input::Midi { device, data, .. } => match data[..] {
                [status @ 0x80..=0x9F, note, _] => {
                    let channel = usize::from(status & 0xF);
                    !buttons.insert((Some(*device), channel << 8 | usize::from(note)))
                }
                _ => false,
            },
            Input::Osc {
                address, message, ..
            } => match message.is_pressed() {
                Some(pressed) => osc
                    .insert(address, pressed)
                    .is_some_and(|before| before != pressed),
                None => false,
            },
            Input::Control { .. } | Input::MidiConnected { .. } => false,
        });
        let end = end.unwrap_or(inbox.len());
        inbox.drain(..end).collect()
    }
}
