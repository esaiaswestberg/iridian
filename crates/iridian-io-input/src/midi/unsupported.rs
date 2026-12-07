//! For systems that there is no support for yet.

use std::sync::mpsc::{Receiver, Sender};

use super::{Event, Matcher, OnEvent, OnSync, Request};

pub fn run(_: Sender<Request>, requests: &Receiver<Request>, on_event: OnEvent) {
    on_event(Event::Problem("MIDI only works on macOS".into()));
    while !matches!(requests.recv(), Ok(Request::Stop) | Err(_)) {}
}

pub fn listen(
    _: Sender<Request>,
    requests: &Receiver<Request>,
    _: &Matcher,
    _: OnSync,
    on_problem: &dyn Fn(String),
) {
    on_problem("MIDI only works on macOS".into());
    while !matches!(requests.recv(), Ok(Request::Stop) | Err(_)) {}
}
