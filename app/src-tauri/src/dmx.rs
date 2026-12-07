//! Shows the UI the values of one universe.

use std::time::Duration;

use iridian_core::{Frame, UniverseId};
use serde::Serialize;
use tauri::{
    AppHandle, Manager,
    ipc::{Channel, InvokeResponseBody},
};

use crate::state::State;

/// How often values are sent: some 30 times a second.
const INTERVAL: Duration = Duration::from_millis(33);

/// What the UI is watching.
pub struct Watching {
    universe: UniverseId,
    channel: Channel<InvokeResponseBody>,
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let state = app.state::<State>();
            if let Some(watching) = &*state.watching.lock().unwrap() {
                let open = state.open.lock().unwrap();
                let frame = open.as_ref().map(|open| open.session.frame());
                drop(open);
                let values = frame.map(|frame| values(&frame, watching.universe));
                let values = values.unwrap_or_else(|| vec![0; 512]);
                let _ = watching.channel.send(InvokeResponseBody::Raw(values));
            }
            std::thread::sleep(INTERVAL);
        }
    });
}

fn values(frame: &Frame, universe: UniverseId) -> Vec<u8> {
    frame
        .universe(universe)
        .map_or_else(|| vec![0; 512], |universe| universe.slots.to_vec())
}

/// Sends a universe's 512 values to the UI many times a second, instead of any other.
#[tauri::command]
pub fn watch_universe(
    state: tauri::State<State>,
    universe: u32,
    channel: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let universe = UniverseId::new(universe).map_err(|e| e.to_string())?;
    *state.watching.lock().unwrap() = Some(Watching { universe, channel });
    Ok(())
}

#[tauri::command]
pub fn unwatch_universe(state: tauri::State<State>, channel: u32) {
    let mut watching = state.watching.lock().unwrap();
    // Unless another was watched since.
    watching.take_if(|watching| watching.channel.id() == channel);
}

/// What a channel belongs to.
#[derive(Serialize)]
pub struct Owner {
    /// The fixture's id.
    fixture: String,
    channel: String,
    attribute: Option<String>,
    /// Which of the fixture's channels it is, from 1.
    position: usize,
    /// How many channels the fixture has.
    footprint: usize,
}

/// Which fixture uses a channel, counted from 0.
#[tauri::command]
pub fn channel_owner(state: tauri::State<State>, universe: u32, channel: usize) -> Option<Owner> {
    let open = state.open.lock().unwrap();
    let show = open.as_ref()?.session.show();
    let (fixture, index) = show.owner(UniverseId::new(universe).ok()?, channel)?;
    let channel = fixture.channels.get(index)?;
    Some(Owner {
        fixture: fixture.id.to_string(),
        channel: channel.name.clone(),
        attribute: channel.attribute.map(|path| path.to_string()),
        position: index + 1,
        footprint: fixture.channels.len(),
    })
}
