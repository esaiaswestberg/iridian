//! For systems that there is no support for yet.

use std::sync::mpsc::{Receiver, Sender};

use super::{Event, OnEvent, Request};

pub fn run(_: Sender<Request>, requests: &Receiver<Request>, on_event: OnEvent) {
    on_event(Event::Problem("MIDI only works on macOS".into()));
    while !matches!(requests.recv(), Ok(Request::Stop) | Err(_)) {}
}
