//! Shows the UI the fixtures and groups, and what the fixtures are doing.

use iridian_core::{Fixture, Location, ShowGraph, show::part_name};
use iridian_fixtures::{Attribute, AttributeValue, AttributeValues, Color, Strobe};
use serde::Serialize;

use crate::{programmer::AttributeView, state::State};

/// What does not change until the code does.
#[derive(Clone, Default, Serialize)]
pub struct RigView {
    fixtures: Vec<FixtureView>,
    groups: Vec<GroupView>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FixtureView {
    id: String,
    name: String,
    kind: String,
    mode: String,
    universe: u32,
    address: u16,
    /// The last channel.
    end: u16,
    position: [f64; 3],
    tags: Vec<String>,
    /// Itself, followed by its cells.
    parts: Vec<PartView>,
    location: Option<Location>,
}

#[derive(Clone, Serialize)]
struct PartView {
    /// As written by people, such as `bar.cells[0]`.
    name: String,
    attributes: Vec<AttributeView>,
}

#[derive(Clone, Serialize)]
struct GroupView {
    name: String,
    /// The ids of fixtures and cells.
    members: Vec<MemberView>,
    location: Option<Location>,
}

#[derive(Clone, Serialize)]
struct MemberView {
    /// As written by people, such as `bar.cells[0]`.
    name: String,
    /// The id of the fixture.
    fixture: String,
}

impl From<&ShowGraph> for RigView {
    fn from(show: &ShowGraph) -> Self {
        let fixtures = show.fixtures.iter().map(|fixture| FixtureView {
            id: fixture.id.clone(),
            name: fixture.name.clone(),
            kind: fixture.definition.name.clone(),
            mode: fixture.mode.clone(),
            universe: fixture.universe.get(),
            address: fixture.address,
            end: fixture.end(),
            position: fixture.position,
            tags: fixture.tags.clone(),
            parts: part_views(fixture),
            location: fixture.declared_at.clone(),
        });
        let groups = show.groups.iter().map(|group| GroupView {
            name: group.name.clone(),
            members: group.members.iter().map(|id| member(show, id)).collect(),
            location: group.declared_at.clone(),
        });
        Self {
            fixtures: fixtures.collect(),
            groups: groups.collect(),
        }
    }
}

fn part_views(fixture: &Fixture) -> Vec<PartView> {
    let parts = fixture.parts.iter().map(|part| {
        let attributes = Attribute::ALL.into_iter().filter(|attribute| {
            // A fixture has those of its cells as well.
            let mut parts = match part.cell {
                Some(_) => std::slice::from_ref(part),
                None => &fixture.parts,
            }
            .iter();
            parts.any(|part| part.initial.get(*attribute).is_some())
        });
        PartView {
            name: part_name(&fixture.id, part.cell),
            attributes: attributes
                .map(|attribute| AttributeView::new(fixture, attribute))
                .collect(),
        }
    });
    parts.collect()
}

fn member(show: &ShowGraph, id: &str) -> MemberView {
    // A fixture's id may look like that of a cell.
    let is_fixture = show.fixtures.iter().any(|fixture| fixture.id == id);
    let cell = id.rfind(".cells[").filter(|_| !is_fixture);
    MemberView {
        name: id.into(),
        fixture: id[..cell.unwrap_or(id.len())].into(),
    }
}

/// What a fixture has been told to do.
#[derive(Default, PartialEq, Debug, Serialize)]
pub struct FixtureValues {
    /// The colours of its cells, or just its own, as in CSS.
    colors: Vec<String>,
    /// From 0 to 1. The least and the most, if its cells differ.
    dimmer: Option<[f32; 2]>,
    /// Other attributes, with their values as text.
    others: Vec<(&'static str, String)>,
}

/// The values of all fixtures, in their order.
#[tauri::command]
pub fn fixture_values(state: tauri::State<State>) -> Vec<FixtureValues> {
    let open = state.open.lock().unwrap();
    let Some(open) = &*open else { return vec![] };
    let (show, sent) = open.session.sent();
    let values = &sent.attributes;
    let fixtures = show.fixtures.iter();
    fixtures
        .map(|f| fixture_view(f, &values[f.first_part..][..f.parts.len()]))
        .collect()
}

/// `values` are those of each part.
fn fixture_view(fixture: &Fixture, values: &[AttributeValues]) -> FixtureValues {
    let mut view = FixtureValues::default();
    // The cells come after the fixture's own, which wins.
    let own = &values[0];
    let of = |attribute| {
        let cells = values[1..].iter().filter_map(move |v| v.get(attribute));
        match own.get(attribute) {
            Some(value) => vec![value],
            None => cells.collect(),
        }
    };
    for value in of(Attribute::Color) {
        if let AttributeValue::Color(color) = value {
            view.colors.push(css(&color));
        }
    }
    for value in of(Attribute::Dimmer) {
        if let AttributeValue::Scalar(level) = value {
            let [low, high] = view.dimmer.unwrap_or([level, level]);
            view.dimmer = Some([low.min(level), high.max(level)]);
        }
    }
    for (attribute, value) in own.iter() {
        if let Some(text) = text(fixture, attribute, value) {
            view.others.push((attribute.name(), text));
        }
    }
    view
}

/// For those that have no column of their own.
fn text(fixture: &Fixture, attribute: Attribute, value: AttributeValue) -> Option<String> {
    let name = |index: u16| {
        let mut channels = fixture.channels.iter();
        let channel = channels.find(|c| c.attribute.is_some_and(|a| a.attribute() == attribute))?;
        channel
            .names()
            .get(usize::from(index))
            .map(|s| s.to_string())
    };
    Some(match (attribute, value) {
        (Attribute::Dimmer | Attribute::Color, _) => return None,
        (Attribute::Zoom, AttributeValue::Scalar(value)) => format!("{value:.0}°"),
        (_, AttributeValue::Scalar(value)) => format!("{:.0}%", value * 100.0),
        (_, AttributeValue::Angle(value)) => format!("{value:.0}°"),
        (_, AttributeValue::Strobe(Strobe::Open)) => "open".into(),
        (_, AttributeValue::Strobe(Strobe::Closed)) => "closed".into(),
        (_, AttributeValue::Strobe(Strobe::Hertz(hertz))) => format!("{hertz:.1} Hz"),
        (_, AttributeValue::Slot(slot)) => name(slot.index).unwrap_or(slot.index.to_string()),
        (_, AttributeValue::Action(index)) => name(index?)?,
        (_, AttributeValue::Color(_)) => return None,
    })
}

fn css(color: &Color) -> String {
    let [r, g, b] = color
        .rgb
        .map(|light| (to_screen(light) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The sRGB value for an amount of light.
pub fn to_screen(light: f32) -> f32 {
    let light = light.clamp(0.0, 1.0);
    match light <= 0.003_130_8 {
        true => light * 12.92,
        false => 1.055 * light.powf(1.0 / 2.4) - 0.055,
    }
}

#[cfg(test)]
pub mod tests {
    use std::{fs, sync::Arc, time::Duration};

    use iridian_show::{Log, Session};

    use super::*;

    /// Opens a project that sends nothing.
    pub fn open(code: &str) -> (tempfile::TempDir, Session) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("iridian.json"), r#"{ "name": "Test" }"#).unwrap();
        fs::write(dir.path().join("src/main.ts"), code).unwrap();
        let log = Arc::new(Log::new());
        let session = Session::open(dir.path(), log.clone()).unwrap();
        for _ in 0..500 {
            if !session.show().fixtures.is_empty() {
                return (dir, session);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("it did not load: {:?}", log.since(0));
    }

    #[test]
    fn fixtures_and_groups_are_listed_with_their_values() {
        let (_dir, session) = open(
            "import { fixture, group } from '@iridian-dmx/sdk'
import { ledBar, MovingSpot, RgbwPar } from '@iridian-dmx/fixtures-generic'
const par = fixture(RgbwPar, { id: 'par', patch: '1.1', mode: '5ch', tags: ['front'] })
const spot = fixture(MovingSpot, { id: 'spot', patch: '2.11', position: [1, 5, 0] })
const bar = fixture(ledBar(2), { id: 'bar', patch: '1.101', mode: 'rgb' })
group('all', [par, spot])
group('pixels', [bar.cells[1]])
par.dimmer.set(() => 0.5)
par.color.set('#ff8000')
spot.pan.set(-45)
spot.gobo.set('Stars')
bar.cells[0].color.set('red')
bar.cells[1].color.set('blue')
bar.cells[0].dimmer.set(0.25)
bar.cells[1].dimmer.set(1)",
        );
        let rig = serde_json::to_value(RigView::from(&*session.show())).unwrap();
        assert_eq!(rig["fixtures"][0]["id"], "par");
        assert_eq!(rig["fixtures"][0]["tags"][0], "front");
        assert_eq!(rig["fixtures"][1]["universe"], 2);
        assert_eq!(rig["fixtures"][1]["address"], 11);
        assert_eq!(rig["fixtures"][1]["end"], 20);
        assert_eq!(rig["fixtures"][1]["location"]["file"], "src/main.ts");
        assert_eq!(rig["fixtures"][1]["location"]["line"], 4);
        assert_eq!(rig["groups"][0]["name"], "all");
        assert_eq!(rig["groups"][0]["members"][1]["fixture"], "spot");
        assert_eq!(rig["groups"][0]["location"]["line"], 6);
        assert_eq!(rig["groups"][1]["members"][0]["fixture"], "bar");

        // A function's value takes a moment.
        let mut views = vec![];
        for _ in 0..500 {
            let (show, sent) = session.sent();
            let values = &sent.attributes;
            let fixtures = show.fixtures.iter();
            let view = |f: &Fixture| fixture_view(f, &values[f.first_part..][..f.parts.len()]);
            views = fixtures.map(view).collect();
            if views[0].dimmer == Some([0.5, 0.5]) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(views[0].dimmer, Some([0.5, 0.5]));
        assert_eq!(views[0].colors, ["#ff8000"]);
        let expected = [("pan", "-45°".into()), ("gobo", "Stars".into())];
        assert_eq!(views[1].others, expected);
        assert_eq!(views[2].colors, ["#ff0000", "#0000ff"]);
        assert_eq!(views[2].dimmer, Some([0.25, 1.0]));
    }
}
