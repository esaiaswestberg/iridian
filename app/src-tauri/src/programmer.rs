//! Sets fixtures by hand.

use std::{collections::BTreeMap, fmt::Write};

use iridian_core::{
    Fixture, ShowGraph,
    playback::{PlaybackCommand, Programmed, ProgrammerEdit, ProgrammerPlace},
    show::part_name,
};
use iridian_fixtures::{Attribute, AttributeKind, AttributeValue, BeamAngle, Color, Slot, Strobe};
use serde::{Deserialize, Serialize};

use crate::{fixtures::to_screen, state::State};

/// An attribute of a fixture, and what it can be set to.
#[derive(Clone, Serialize)]
pub struct AttributeView {
    name: Attribute,
    /// `number`, `color`, `strobe` or `options`.
    kind: &'static str,
    /// The lowest and the highest number.
    range: [f64; 2],
    /// The names of what can be chosen.
    options: Vec<String>,
}

impl AttributeView {
    pub fn new(fixture: &Fixture, attribute: Attribute) -> Self {
        let physical = &fixture.definition.physical;
        // As in crates/iridian-fixtures/src/mapper/mod.rs.
        let angle = |range: Option<f64>, usual| {
            let range = range.unwrap_or(usual);
            [-range / 2.0, range / 2.0]
        };
        Self {
            name: attribute,
            kind: match attribute.kind() {
                AttributeKind::Scalar | AttributeKind::Angle => "number",
                AttributeKind::Color => "color",
                AttributeKind::Strobe => "strobe",
                AttributeKind::Slot | AttributeKind::Action => "options",
            },
            range: match attribute {
                Attribute::Pan => angle(physical.pan_range, 540.0),
                Attribute::Tilt => angle(physical.tilt_range, 270.0),
                Attribute::Zoom => match physical.beam_angle {
                    Some(BeamAngle::Zoom(range)) => range,
                    _ => [0.0, 90.0],
                },
                Attribute::PrismRotation => [-1.0, 1.0],
                Attribute::Strobe => [0.0, 25.0],
                _ => [0.0, 1.0],
            },
            options: names(fixture, attribute),
        }
    }
}

/// The names of what an attribute can be set to. Values refer to them by their position.
fn names(fixture: &Fixture, attribute: Attribute) -> Vec<String> {
    let mut channels = fixture.channels.iter();
    let channel = channels.find(|c| c.attribute.is_some_and(|a| a.attribute() == attribute));
    let names = channel.map(|channel| channel.names()).unwrap_or_default();
    names.into_iter().map(Into::into).collect()
}

/// The value of an attribute, for the UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ValueView {
    Number(f64),
    /// A name, or `open` or `closed`.
    Text(String),
    /// In amounts of light, from 0 to 1.
    Color {
        red: f32,
        green: f32,
        blue: f32,
    },
}

impl ValueView {
    /// Nothing if there is nothing to show.
    fn of(fixture: &Fixture, attribute: Attribute, value: AttributeValue) -> Option<Self> {
        let name = |index: u16| {
            let names = names(fixture, attribute);
            names.get(usize::from(index)).cloned().map(Self::Text)
        };
        match value {
            AttributeValue::Scalar(value) | AttributeValue::Angle(value) => {
                Some(Self::Number(value.into()))
            }
            AttributeValue::Strobe(Strobe::Hertz(value)) => Some(Self::Number(value.into())),
            AttributeValue::Strobe(Strobe::Open) => Some(Self::Text("open".into())),
            AttributeValue::Strobe(Strobe::Closed) => Some(Self::Text("closed".into())),
            AttributeValue::Slot(slot) => name(slot.index),
            AttributeValue::Action(index) => name(index?),
            AttributeValue::Color(Color {
                rgb: [red, green, blue],
                ..
            }) => Some(Self::Color { red, green, blue }),
        }
    }

    /// What it stands for. Nothing if a fixture has nothing like it.
    fn value(&self, fixture: &Fixture, attribute: Attribute) -> Option<AttributeValue> {
        let [min, max] = AttributeView::new(fixture, attribute).range;
        let number = |value: f64| value.clamp(min, max) as f32;
        let index = |name: &String| {
            let names = names(fixture, attribute);
            let position = names.iter().position(|other| other == name);
            position.map(|i| i as u16)
        };
        Some(match (attribute.kind(), self) {
            (AttributeKind::Scalar, Self::Number(n)) => AttributeValue::Scalar(number(*n)),
            (AttributeKind::Angle, Self::Number(n)) => AttributeValue::Angle(number(*n)),
            (AttributeKind::Strobe, Self::Number(n)) => {
                AttributeValue::Strobe(Strobe::Hertz(number(*n)))
            }
            (AttributeKind::Strobe, Self::Text(text)) => {
                AttributeValue::Strobe(match text.as_str() {
                    "open" => Strobe::Open,
                    "closed" => Strobe::Closed,
                    _ => return None,
                })
            }
            (AttributeKind::Slot, Self::Text(name)) => AttributeValue::Slot(Slot {
                index: index(name)?,
                shake: None,
            }),
            (AttributeKind::Action, Self::Text(name)) => AttributeValue::Action(Some(index(name)?)),
            (AttributeKind::Color, Self::Color { red, green, blue }) => {
                AttributeValue::Color(Color::new([*red, *green, *blue]))
            }
            _ => return None,
        })
    }

    /// As it is written in code.
    fn code(&self, attribute: Attribute) -> String {
        // Hundredths of a degree, or thousandths.
        let digits = match attribute {
            Attribute::Pan | Attribute::Tilt | Attribute::Zoom | Attribute::Strobe => 2,
            _ => 3,
        };
        let round = |value: f64, digits: i32| {
            let factor = 10f64.powi(digits);
            // Zero has no sign.
            (value * factor).round() / factor + 0.0
        };
        match self {
            Self::Number(value) => round(*value, digits).to_string(),
            Self::Text(text) => quote(text),
            Self::Color { red, green, blue } => {
                let [r, g, b] = [red, green, blue].map(|part| round(to_screen(*part).into(), 4));
                format!("rgb({r}, {g}, {b})")
            }
        }
    }
}

/// A text as it is written in code.
fn quote(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        match c {
            '\'' | '\\' => quoted.extend(['\\', c]),
            '\n' => quoted.push_str("\\n"),
            c => quoted.push(c),
        }
    }
    quoted + "'"
}

/// What is set by hand, for the UI.
#[derive(Clone, PartialEq, Serialize)]
pub struct ProgrammedView {
    /// The name of the fixture or cell.
    part: String,
    attribute: Attribute,
    value: ValueView,
}

/// What is set by hand in a show.
pub fn view(show: &ShowGraph, programmed: &Programmed) -> Vec<ProgrammedView> {
    let views = programmed.iter().filter_map(|(place, value)| {
        let fixture = show.fixtures.iter().find(|f| f.id == place.fixture)?;
        Some(ProgrammedView {
            part: part_name(&place.fixture, place.cell),
            attribute: place.attribute,
            value: ValueView::of(fixture, place.attribute, *value)?,
        })
    });
    views.collect()
}

/// Finds a fixture or a cell by its name.
fn find<'a>(show: &'a ShowGraph, name: &str) -> Option<(&'a Fixture, Option<usize>)> {
    show.fixtures.iter().find_map(|fixture| {
        let mut parts = fixture.parts.iter();
        let part = parts.find(|part| part_name(&fixture.id, part.cell) == name)?;
        Some((fixture, part.cell))
    })
}

/// Which parts of a fixture an attribute is set on, as in the SDK: a fixture's own, and those of its cells.
fn places(
    fixture: &Fixture,
    cell: Option<usize>,
    attribute: Attribute,
) -> impl Iterator<Item = ProgrammerPlace> {
    let has = move |part: &&iridian_core::graph::Part| part.initial.get(attribute).is_some();
    let own = fixture.parts[0].initial.get(attribute).is_some();
    // The fixture's own dimmer is enough.
    let only_own = own && attribute == Attribute::Dimmer;
    let parts = fixture
        .parts
        .iter()
        .filter(has)
        .filter(move |part| part.cell == cell || (cell.is_none() && !only_own));
    parts.map(move |part| ProgrammerPlace {
        fixture: fixture.id.clone(),
        cell: part.cell,
        attribute,
    })
}

/// Sets an attribute of some fixtures and cells, or takes that back.
fn edits(
    show: &ShowGraph,
    parts: &[String],
    attribute: Attribute,
    value: Option<&ValueView>,
) -> Vec<ProgrammerEdit> {
    let mut edits = Vec::new();
    for (fixture, cell) in parts.iter().filter_map(|name| find(show, name)) {
        let value = match value {
            None => None,
            Some(value) => match value.value(fixture, attribute) {
                None => continue,
                value => value,
            },
        };
        let places = places(fixture, cell, attribute);
        edits.extend(places.map(|place| ProgrammerEdit { place, value }));
    }
    edits
}

/// Sets an attribute of some fixtures and cells by hand. Without a value, that is taken back.
#[tauri::command]
pub fn program(
    state: tauri::State<State>,
    parts: Vec<String>,
    attribute: Attribute,
    value: Option<ValueView>,
) {
    if let Some(open) = &*state.open.lock().unwrap() {
        let edits = edits(&open.session.show(), &parts, attribute, value.as_ref());
        open.session.play(PlaybackCommand::Program(edits));
    }
}

/// Takes back everything that is set by hand.
#[tauri::command]
pub fn clear_programmer(state: tauri::State<State>) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.play(PlaybackCommand::ClearProgrammer);
    }
}

/// What a fixture or cell is sent.
#[tauri::command]
pub fn part_values(state: tauri::State<State>, part: String) -> BTreeMap<&'static str, ValueView> {
    let open = state.open.lock().unwrap();
    let Some(open) = &*open else {
        return BTreeMap::new();
    };
    let (show, values) = open.session.values();
    let Some((fixture, cell)) = find(&show, &part) else {
        return BTreeMap::new();
    };
    let values = &values[fixture.first_part..][..fixture.parts.len()];
    let values: Vec<_> = fixture.parts.iter().zip(values).collect();
    let found = Attribute::ALL.into_iter().filter_map(|attribute| {
        let mut values = values
            .iter()
            .filter(|(part, _)| cell.is_none() || part.cell == cell);
        let value = values
            .find_map(|(part, values)| values.get(attribute).or(part.initial.get(attribute)))?;
        Some((attribute.name(), ValueView::of(fixture, attribute, value)?))
    });
    found.collect()
}

/// Code that sets what is set by hand on some fixtures and cells, or on all if none are given.
#[tauri::command]
pub fn programmer_code(state: tauri::State<State>, parts: Vec<String>) -> String {
    let open = state.open.lock().unwrap();
    let Some(open) = &*open else {
        return String::new();
    };
    let programmed = open.session.playback().playback.programmer.clone();
    code(&open.session.show(), &programmed, &parts)
}

fn code(show: &ShowGraph, programmed: &Programmed, parts: &[String]) -> String {
    let is_selected = |place: &ProgrammerPlace| {
        parts.is_empty()
            || parts.contains(&place.fixture)
            || parts.contains(&part_name(&place.fixture, place.cell))
    };
    // Those that are set to the same, in the order of the show.
    let mut lines: Vec<(Attribute, bool, String, Vec<String>)> = Vec::new();
    for fixture in &show.fixtures {
        for attribute in Attribute::ALL {
            let mut done = Vec::new();
            for part in &fixture.parts {
                let place = ProgrammerPlace {
                    fixture: fixture.id.clone(),
                    cell: part.cell,
                    attribute,
                };
                if done.contains(&place) || !is_selected(&place) {
                    continue;
                }
                let Some(value) = programmed.get(&place) else {
                    continue;
                };
                let Some(text) = ValueView::of(fixture, attribute, *value) else {
                    continue;
                };
                // All of a fixture at once, if that does the same.
                let all: Vec<_> = places(fixture, None, attribute).collect();
                let whole = all.contains(&place)
                    && all
                        .iter()
                        .all(|place| is_selected(place) && programmed.get(place) == Some(value));
                let name = match whole {
                    true => {
                        done.extend(all);
                        fixture.id.clone()
                    }
                    false => part_name(&fixture.id, part.cell),
                };
                let (cells, text) = (!whole && part.cell.is_some(), text.code(attribute));
                let same = lines
                    .iter_mut()
                    .find(|(a, c, t, _)| (*a, *c, t) == (attribute, cells, &text));
                match same {
                    Some((.., names)) => names.push(name),
                    None => lines.push((attribute, cells, text, vec![name])),
                }
            }
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    lines.sort_by_key(|(attribute, ..)| *attribute);
    let uses_rgb = lines.iter().any(|(.., text, _)| text.starts_with("rgb("));
    let rgb = if uses_rgb { "rgb, " } else { "" };
    let mut code = format!("import {{ {rgb}select }} from '@iridian/sdk'\n\n");
    for (attribute, cells, text, names) in lines {
        let ids: Vec<_> = names.iter().map(|name| quote(name)).collect();
        let ids = match &ids[..] {
            [id] => id.clone(),
            ids => format!("[{}]", ids.join(", ")),
        };
        let cells = if cells { ", cells: true" } else { "" };
        let _ = writeln!(
            code,
            "select({{ id: {ids}, has: '{attribute}'{cells} }}).{attribute}.set({text})"
        );
    }
    code
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::fixtures::tests::open;

    const CODE: &str = "import { fixture } from '@iridian/sdk'
import { ledBar, MovingSpot, RgbwPar } from '@iridian/fixtures-generic'
for (const n of [1, 2]) fixture(RgbwPar, { id: `par${n}`, patch: `1.${n * 10}`, mode: '5ch' })
fixture(MovingSpot, { id: 'spot', patch: '2.11' })
fixture(ledBar(2), { id: 'bar', patch: '1.101', mode: 'rgb' })";

    fn parts(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn what_is_set_by_hand_can_be_exported() {
        let (_dir, session) = open(CODE);
        let show = session.show();
        let mut programmed = Programmed::new();
        let mut set = |names: &[&str], attribute, value| {
            for edit in edits(&show, &parts(names), attribute, Some(&value)) {
                programmed.insert(edit.place, edit.value.unwrap());
            }
        };
        set(
            &["par1", "par2", "spot"],
            Attribute::Dimmer,
            ValueView::Number(0.5),
        );
        let orange = ValueView::Color {
            red: 1.0,
            green: 0.25,
            blue: 0.0,
        };
        set(&["par2", "bar"], Attribute::Color, orange);
        set(&["bar.cells[1]"], Attribute::Dimmer, ValueView::Number(1.5));
        set(&["spot", "par1"], Attribute::Pan, ValueView::Number(-12.34));
        set(&["spot"], Attribute::Gobo, ValueView::Text("Stars".into()));
        set(
            &["spot"],
            Attribute::Gobo,
            ValueView::Text("No such".into()),
        );
        set(&["spot"], Attribute::Strobe, ValueView::Text("open".into()));
        let exported = code(&show, &programmed, &[]);
        assert_eq!(
            exported,
            "import { rgb, select } from '@iridian/sdk'

select({ id: ['par1', 'par2', 'spot'], has: 'dimmer' }).dimmer.set(0.5)
select({ id: 'bar.cells[1]', has: 'dimmer', cells: true }).dimmer.set(1)
select({ id: ['par2', 'bar'], has: 'color' }).color.set(rgb(1, 0.5371, 0))
select({ id: 'spot', has: 'pan' }).pan.set(-12.34)
select({ id: 'spot', has: 'strobe' }).strobe.set('open')
select({ id: 'spot', has: 'gobo' }).gobo.set('Stars')
"
        );
        assert_eq!(
            code(&show, &programmed, &parts(&["par1"])),
            "import { select } from '@iridian/sdk'

select({ id: 'par1', has: 'dimmer' }).dimmer.set(0.5)
"
        );

        // The code does the same.
        session.play(PlaybackCommand::Program(
            programmed
                .into_iter()
                .map(|(place, value)| ProgrammerEdit {
                    place,
                    value: Some(value),
                })
                .collect(),
        ));
        let frame = |session: &iridian_show::Session| -> Vec<_> {
            std::thread::sleep(Duration::from_millis(200));
            let universes = session.frame().universes.clone();
            universes.iter().map(|u| u.slots.to_vec()).collect()
        };
        let by_hand = frame(&session);
        let (_dir, session) = open(&format!("{CODE}\n{}", exported));
        assert_eq!(frame(&session), by_hand);
        assert!(by_hand[0].contains(&128));
    }

    #[test]
    fn fixtures_can_be_set_by_hand() {
        let (_dir, session) = open(CODE);
        let show = session.show();
        let set = edits(
            &show,
            &parts(&["par1"]),
            Attribute::Dimmer,
            Some(&ValueView::Number(1.0)),
        );
        session.play(PlaybackCommand::Program(set));
        std::thread::sleep(Duration::from_millis(200));
        let shown = view(&show, &session.playback().playback.programmer);
        assert_eq!(shown.len(), 1);
        assert_eq!(
            (&*shown[0].part, &shown[0].value),
            ("par1", &ValueView::Number(1.0))
        );
        assert_eq!(session.frame().universes[0].slots[9], 255);
        session.play(PlaybackCommand::Program(edits(
            &show,
            &parts(&["par1"]),
            Attribute::Dimmer,
            None,
        )));
        std::thread::sleep(Duration::from_millis(200));
        assert!(session.playback().playback.programmer.is_empty());
        assert_eq!(session.frame().universes[0].slots[9], 0);
    }
}
