//! Shows the visualizer what the lights are doing.

use std::{collections::BTreeMap, time::Duration};

use iridian_core::{Fixture, ShowGraph, UniverseId};
use iridian_fixtures::{AttributeValues, BeamAngle, Look, Shape};
use iridian_show::Sent;
use tauri::{
    AppHandle, Manager,
    ipc::{Channel, InvokeResponseBody},
};

use crate::{scene, state::State};

/// How often frames are sent, at most: about as often as the screen changes.
const INTERVAL: Duration = Duration::from_millis(16);
/// How many frames are sent before the UI has shown one. A view that is slow or hidden gets no more, as
/// they would pile up.
const MOST_UNSEEN: u64 = 2;

// The layout of a frame. This matches app/src/stage/frame.ts.

/// The id of the scene, how much haze there is, and nothing yet.
const HEADER: usize = 4;
/// Of each light: intensity, red, green, blue, pan, tilt, beam angle, gobo, prism, prism rotation, strobe
/// and nothing yet.
const FLOATS: usize = 12;

/// The connection to the UI.
pub struct Watcher {
    channel: Channel<InvokeResponseBody>,
    /// How many frames there have been.
    sent: u64,
    /// How many of them the UI has shown.
    shown: u64,
    last: Vec<f32>,
}

impl Watcher {
    fn new(channel: Channel<InvokeResponseBody>) -> Self {
        Self {
            channel,
            sent: 0,
            shown: 0,
            last: Vec::new(),
        }
    }

    fn is_ready(&self) -> bool {
        self.sent - self.shown < MOST_UNSEEN
    }

    /// Sends a frame, if it is not the same as the last.
    fn send(&mut self, frame: Vec<f32>) {
        if frame == self.last {
            return;
        }
        let bytes = frame.iter().flat_map(|number| number.to_le_bytes());
        let _ = self.channel.send(InvokeResponseBody::Raw(bytes.collect()));
        self.sent += 1;
        self.last = frame;
    }
}

/// Keeps the UI up to date for as long as the app runs.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            update(&app.state::<State>());
            std::thread::sleep(INTERVAL);
        }
    });
}

fn update(state: &State) {
    let mut watcher = state.visual.lock().unwrap();
    let Some(watcher) = &mut *watcher else { return };
    if !watcher.is_ready() {
        return;
    }
    let (show, sent) = {
        let open = state.open.lock().unwrap();
        let Some(open) = &*open else { return };
        open.session.sent()
    };
    watcher.send(pack(&show, &sent));
}

/// The parts of a fixture that make light, by their positions. At least one, as everything has a place
/// in a frame.
pub fn lights(fixture: &Fixture) -> Vec<usize> {
    let cells = 1..fixture.parts.len();
    let mut lights: Vec<_> = cells
        .filter(|i| fixture.parts[*i].mapper.is_light())
        .collect();
    let color = |part: usize| fixture.parts[part].mapper.has_color();
    // Otherwise, what it has is for its cells.
    if lights.is_empty() || (color(0) && lights.iter().all(|part| color(*part))) {
        lights.insert(0, 0);
    }
    lights
}

/// Describes what all lights are doing.
pub fn pack(show: &ShowGraph, sent: &Sent) -> Vec<f32> {
    // Exact for longer than anybody will keep saving files.
    let mut frame = vec![scene::id(show) as f32, 0.0, 0.0, 0.0];
    debug_assert_eq!(frame.len(), HEADER);
    let on = if sent.blackout { 0.0 } else { 1.0 };
    let raw = sent
        .raw
        .iter()
        .map(|(universe, index, value)| ((*universe, *index), *value));
    let raw: BTreeMap<_, _> = raw.collect();
    let mut haze = 0.0;
    for fixture in &show.fixtures {
        let values = &sent.attributes[fixture.first_part..][..fixture.parts.len()];
        let channels = Channels::of(fixture, values, &raw, sent.blackout);
        let look = |part: usize| {
            let (mapper, values) = (&fixture.parts[part].mapper, &values[part]);
            match &channels {
                Some(c) => mapper.look_of_channels(values, &c.slots, |index| c.raw[index]),
                None => mapper.look(values),
            }
        };
        let own = look(0);
        haze += own.fog * on;
        for part in lights(fixture) {
            let light = light(fixture, part, &own, look(part));
            debug_assert_eq!(light.len(), FLOATS);
            let start = frame.len();
            frame.extend(light);
            frame[start] *= on;
        }
    }
    frame[1] = f32::min(haze, 1.0);
    frame
}

/// The channels of a fixture.
struct Channels {
    slots: Vec<u8>,
    /// Whether each is not what its attributes say.
    raw: Vec<bool>,
}

impl Channels {
    /// Nothing if all of them are what its attributes say.
    fn of(
        fixture: &Fixture,
        values: &[AttributeValues],
        raw: &BTreeMap<(UniverseId, usize), u8>,
        blackout: bool,
    ) -> Option<Self> {
        let count = fixture.channels.len();
        if blackout {
            return Some(Self {
                slots: vec![0; count],
                raw: vec![true; count],
            });
        }
        let first = usize::from(fixture.address) - 1;
        let place = |index: usize| (fixture.universe, index);
        let mut raw = raw.range(place(first)..place(first + count)).peekable();
        raw.peek()?;
        let mut channels = Self {
            slots: vec![0; count],
            raw: vec![false; count],
        };
        for (part, values) in fixture.parts.iter().zip(values) {
            part.mapper.map(values, &mut channels.slots);
        }
        for ((_, index), value) in raw {
            channels.slots[index - first] = *value;
            channels.raw[index - first] = true;
        }
        Some(channels)
    }
}

/// What a light is doing. `own` is what the whole fixture does.
fn light(fixture: &Fixture, part: usize, own: &Look, look: Look) -> [f32; FLOATS] {
    let mapper = &fixture.parts[part].mapper;
    let is_cell = part > 0;
    let intensity = match (mapper.is_light(), is_cell) {
        (false, _) => 0.0,
        (true, false) => own.intensity,
        (true, true) => own.intensity * look.intensity,
    };
    // Cells can be without one of their own.
    let [r, g, b] = if mapper.has_color() {
        look.rgb
    } else {
        own.rgb
    };
    let slot = |slot: Option<usize>| slot.map_or(0.0, |index| index as f32 + 1.0);
    [
        intensity,
        r,
        g,
        b,
        own.pan,
        own.tilt,
        look.zoom
            .or(own.zoom)
            .unwrap_or_else(|| beam_angle(fixture)),
        slot(own.gobo),
        slot(own.prism),
        own.prism_rotation,
        own.strobe.max(look.strobe),
        0.0,
    ]
}

/// How wide the beam of a fixture is that does not zoom, in degrees.
fn beam_angle(fixture: &Fixture) -> f32 {
    match fixture.definition.physical.beam_angle {
        Some(BeamAngle::Fixed(angle) | BeamAngle::Zoom([angle, _])) => angle as f32,
        None => match fixture.definition.shape {
            Shape::MovingHead | Shape::Scanner => 15.0,
            Shape::Bar => 30.0,
            Shape::Strobe | Shape::Blinder => 90.0,
            _ => 25.0,
        },
    }
}

/// Sends what all lights are doing to the UI whenever that changes. Replaces any earlier connection.
#[tauri::command]
pub fn watch_lights(state: tauri::State<State>, channel: Channel<InvokeResponseBody>) {
    *state.visual.lock().unwrap() = Some(Watcher::new(channel));
}

#[tauri::command]
pub fn unwatch_lights(state: tauri::State<State>, channel: u32) {
    let mut watcher = state.visual.lock().unwrap();
    // Unless there is another since.
    watcher.take_if(|watcher| watcher.channel.id() == channel);
}

/// Says how many frames the UI has shown, so that it gets more.
#[tauri::command]
pub fn lights_shown(state: tauri::State<State>, channel: u32, count: u64) {
    if let Some(watcher) = &mut *state.visual.lock().unwrap()
        && watcher.channel.id() == channel
    {
        watcher.shown = count.min(watcher.sent);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use iridian_show::Session;

    use super::*;
    use crate::fixtures::tests::open;

    /// Waits until the lights are doing something.
    #[track_caller]
    fn wait(session: &Session, what: &str, is_right: impl Fn(&[f32], &[&[f32]]) -> bool) {
        let mut frame = Vec::new();
        for _ in 0..500 {
            let (show, sent) = session.sent();
            frame = pack(&show, &sent);
            assert_eq!(frame[0], scene::id(&show) as f32);
            let lights = frame[HEADER..].as_chunks::<FLOATS>().0.iter();
            let lights: Vec<&[f32]> = lights.map(|light| &light[..]).collect();
            if is_right(&frame[..HEADER], &lights) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{what}: {frame:?}");
    }

    #[test]
    fn frames_say_what_lights_do() {
        let (_dir, session) = open(
            "import { color, fixture, output } from '@iridian-dmx/sdk'
import { Hazer, ledBar, MovingSpot, MovingWash, RgbPar } from '@iridian-dmx/fixtures-generic'
const wash = fixture(MovingWash, { id: 'wash', patch: '1.1' })
const bar = fixture(ledBar(2), { id: 'bar', patch: '1.101', mode: 'rgb' })
const spot = fixture(MovingSpot, { id: 'spot', patch: '1.201' })
const hazer = fixture(Hazer, { id: 'hazer', patch: '1.301', mode: '1ch' })
const par = fixture(RgbPar, { id: 'par', patch: '1.401', mode: '4ch', invertPan: true })
wash.dimmer.set(0.5)
wash.color.set('blue')
wash.pan.set(90)
wash.tilt.set(() => -45)
wash.zoom.set(30)
wash.strobe.set(10.5)
bar.cells[0].dimmer.set(1)
bar.cells[0].color.set('red')
bar.cells[1].dimmer.set(0.25)
spot.dimmer.set(1)
spot.gobo.set('Stars')
hazer.fog.set(0.75)
output.grandMaster = 0.5",
        );
        wait(&session, "the values", |header, lights| {
            let [wash, red, white, spot, hazer, par] = lights else {
                panic!("{lights:?}");
            };
            let strobe = (wash[10] - 10.5).abs() < 0.01;
            header[1] == 0.75
                && wash[..8] == [0.25, 0.0, 0.0, 1.0, 90.0, -45.0, 30.0, 0.0]
                && strobe
                && red[..4] == [0.5, 1.0, 0.0, 0.0]
                && white[..4] == [0.125, 1.0, 1.0, 1.0]
                && spot[0] == 0.5
                && spot[6..9] == [15.0, 3.0, 0.0]
                && hazer[0] == 0.0
                && par[0] == 0.0
                && par[6] == 25.0
        });
        session.set_blackout(true);
        wait(&session, "a blackout", |header, lights| {
            // It sends 0 to pan and tilt, too.
            let wash = [lights[0][4], lights[0][5]];
            header[1] == 0.0
                && lights.iter().all(|light| light[0] == 0.0)
                && wash == [-270.0, -135.0]
        });
        session.set_blackout(false);
        wait(&session, "no blackout", |_, lights| {
            lights[0][4..6] == [90.0, -45.0]
        });
    }

    #[test]
    fn raw_channels_show() {
        let (_dir, session) = open(
            "import { fixture, universe } from '@iridian-dmx/sdk'
import { ledBar, RgbPar } from '@iridian-dmx/fixtures-generic'
const par = fixture(RgbPar, { id: 'par', patch: '1.1', mode: '4ch' })
const bar = fixture(ledBar(2), { id: 'bar', patch: '1.11', mode: 'rgb' })
const other = fixture(RgbPar, { id: 'other', patch: '2.1', mode: '4ch' })
for (const f of [par, other]) { f.dimmer.set(0.2); f.color.set('red') }
par.raw(1).set(() => 255)
universe(1).channel(15).set(255)
universe(2).channel(5).set(255)",
        );
        wait(&session, "the values", |_, lights| {
            let [par, dark, blue, other] = lights else {
                panic!("{lights:?}");
            };
            par[..4] == [1.0, 1.0, 0.0, 0.0]
                && dark[0] == 0.0
                && blue[..4] == [1.0, 0.0, 1.0, 0.0]
                && other[..4] == [0.2, 1.0, 0.0, 0.0]
        });
    }

    #[test]
    fn cells_share_what_their_fixture_has() {
        let (_dir, session) = open(
            "import { defineFixture, fixture } from '@iridian-dmx/sdk'
const dimmers = [0, 1].map((cell) => ({ name: `D${cell}`, attribute: 'dimmer', cell }))
const Blinder = defineFixture({ name: 'B', manufacturer: 'T', shape: 'blinder', cells: { columns: 2, spacing: 1 },
  modes: { a: [{ name: 'D', attribute: 'dimmer' }, { name: 'C', attribute: 'color.cyan' }, { name: 'M', attribute: 'color.magenta' }, { name: 'Y', attribute: 'color.yellow' }, ...dimmers] } } as any)
const blinder = fixture(Blinder, { id: 'b', patch: '1.1' }) as any
blinder.dimmer.set(0.5)
blinder.color.set('red')
blinder.cells[0].dimmer.set(1)
blinder.cells[1].dimmer.set(0.5)",
        );
        wait(&session, "the values", |_, lights| {
            lights.len() == 2
                && lights[0][..4] == [0.5, 1.0, 0.0, 0.0]
                && lights[1][..4] == [0.25, 1.0, 0.0, 0.0]
        });
    }

    #[test]
    fn a_view_that_does_not_keep_up_gets_no_more() {
        let received = Arc::new(Mutex::new(Vec::new()));
        let channel = Channel::new({
            let received = received.clone();
            move |body| {
                received.lock().unwrap().push(body);
                Ok(())
            }
        });
        let mut watcher = Watcher::new(channel);
        for i in 0..10 {
            if watcher.is_ready() {
                watcher.send(vec![i as f32]);
            }
        }
        assert_eq!(received.lock().unwrap().len(), 2);
        watcher.shown = 1;
        assert!(watcher.is_ready());
        // It knows that already.
        watcher.send(vec![1.0]);
        assert_eq!(received.lock().unwrap().len(), 2);
        watcher.send(vec![9.0]);
        assert!(!watcher.is_ready());
        let InvokeResponseBody::Raw(bytes) = &received.lock().unwrap()[2] else {
            panic!("it is not binary");
        };
        assert_eq!(*bytes, 9f32.to_le_bytes());
    }
}
