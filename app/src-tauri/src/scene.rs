//! Describes the stage to the visualizer.

use iridian_core::{Fixture, ShowGraph, StageElement, show::part_name};
use iridian_fixtures::{Attribute, Shape};
use serde::Serialize;

use crate::{programmer::names, visual::lights};

/// What there is to see. It does not change until the code does.
#[derive(Clone, Default, Serialize)]
pub struct SceneView {
    /// Different for each version of the show. Nothing has 0.
    id: u64,
    /// In the order of the code.
    fixtures: Vec<SceneFixture>,
    /// What else is on the stage.
    stage: Vec<StageElement>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SceneFixture {
    id: String,
    name: String,
    universe: u32,
    address: u16,
    shape: Shape,
    /// Width, height and depth, in metres, if they are known.
    dimensions: Option<[f64; 3]>,
    /// The file with its 3D model, if it has one.
    model: Option<String>,
    /// In metres.
    position: [f64; 3],
    /// In degrees, around its own Y axis, then X, then Z.
    rotation: [f64; 3],
    /// What it turns around. Nothing if it does not.
    pan: Option<Axis>,
    /// Likewise. It turns along as the fixture pans.
    tilt: Option<Axis>,
    cells: Vec<SceneCell>,
    /// What makes light, in the order of frames: the positions of cells, or nothing for the fixture itself.
    lights: Vec<Option<usize>>,
    /// The names of its gobos and prisms.
    gobos: Vec<String>,
    prisms: Vec<String>,
}

/// What a part of a fixture turns around, through the fixture's position.
#[derive(Clone, Serialize)]
struct Axis {
    /// Its direction, before the fixture is rotated. Turning is counterclockwise if it points at you.
    direction: [f64; 3],
    /// How far it can turn from one end to the other, in degrees.
    range: f64,
}

#[derive(Clone, Serialize)]
struct SceneCell {
    /// As written by people, such as `bar.cells[0]`.
    name: String,
    /// In metres from the fixture's position, before the fixture is rotated.
    position: [f64; 3],
}

impl From<&ShowGraph> for SceneView {
    fn from(show: &ShowGraph) -> Self {
        Self {
            id: id(show),
            fixtures: show.fixtures.iter().map(SceneFixture::from).collect(),
            stage: show.stage.clone(),
        }
    }
}

/// Tells versions of a show apart.
pub fn id(show: &ShowGraph) -> u64 {
    show.id.number() + 1
}

impl From<&Fixture> for SceneFixture {
    fn from(fixture: &Fixture) -> Self {
        let physical = &fixture.definition.physical;
        let axis = |attribute, direction, range| {
            let turns = fixture.parts[0].initial.get(attribute).is_some();
            turns.then_some(Axis { direction, range })
        };
        let layout = fixture.definition.cells.as_ref();
        let positions = layout.map(|cells| cells.positions()).unwrap_or_default();
        let cells = fixture.parts.iter().filter_map(|part| part.cell);
        let cells = cells.map(|cell| SceneCell {
            name: part_name(&fixture.id, Some(cell)),
            position: positions.get(cell).copied().unwrap_or_default(),
        });
        Self {
            id: fixture.id.clone(),
            name: fixture.name.clone(),
            universe: fixture.universe.get(),
            address: fixture.address,
            shape: fixture.definition.shape,
            dimensions: physical.dimensions,
            model: physical.model.clone(),
            position: fixture.position,
            rotation: fixture.rotation,
            // See docs/adr/0020-pan-and-tilt.md.
            pan: axis(Attribute::Pan, [0.0, 1.0, 0.0], physical.pan_range()),
            tilt: axis(Attribute::Tilt, [1.0, 0.0, 0.0], physical.tilt_range()),
            cells: cells.collect(),
            lights: lights(fixture)
                .into_iter()
                .map(|part| part.checked_sub(1))
                .collect(),
            gobos: names(fixture, Attribute::Gobo),
            prisms: names(fixture, Attribute::Prism),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::fixtures::tests::open;

    fn scene(code: &str) -> Value {
        let (_dir, session) = open(&format!(
            "import * as sdk from '@iridian-dmx/sdk'
import {{ Hazer, ledBar, MovingSpot, MovingWash, RgbPar }} from '@iridian-dmx/fixtures-generic'
const {{ fixture }} = sdk
{code}"
        ));
        serde_json::to_value(SceneView::from(&*session.show())).unwrap()
    }

    #[test]
    fn the_scene_has_fixtures_where_the_code_says() {
        let scene = scene(
            "fixture(MovingWash, { id: 'wash', patch: '1.1', position: [1, 5, -2], rotation: [10, 20, 30] })
fixture(RgbPar, { id: 'par', name: 'Par', patch: '2.101', mode: '3ch' })",
        );
        assert!(scene["id"].as_u64() > Some(0));
        let wash = &scene["fixtures"][0];
        assert_eq!(wash["id"], "wash");
        assert_eq!(wash["shape"], "moving-head");
        assert_eq!(wash["position"], json!([1.0, 5.0, -2.0]));
        assert_eq!(wash["rotation"], json!([10.0, 20.0, 30.0]));
        let pan = json!({ "direction": [0.0, 1.0, 0.0], "range": 540.0 });
        let tilt = json!({ "direction": [1.0, 0.0, 0.0], "range": 270.0 });
        assert_eq!(wash["pan"], pan);
        assert_eq!(wash["tilt"], tilt);

        let par = &scene["fixtures"][1];
        assert_eq!(par["name"], "Par");
        assert_eq!(
            (&par["universe"], &par["address"]),
            (&json!(2), &json!(101))
        );
        assert_eq!(par["position"], json!([0.0, 0.0, 0.0]));
        assert_eq!(par["pan"], Value::Null);
        assert_eq!(par["lights"], json!([null]));
        assert_eq!(par["cells"], json!([]));
    }

    #[test]
    fn the_scene_has_what_is_on_the_stage() {
        let scene = scene(
            "import { screen, truss } from '@iridian-dmx/sdk/stage'
screen({ name: 'Wall', position: [0, 4, -7], size: [8, 4.5] })
truss({ from: [-6, 6, 1], to: [6, 6, 1], profile: 'triangle-30' })
fixture(Hazer, { id: 'hazer', patch: '1.1', mode: '1ch' })",
        );
        let expected = json!([
            {
                "type": "screen",
                "name": "Wall",
                "position": [0.0, 4.0, -7.0],
                "rotation": [0.0, 0.0, 0.0],
                "size": [8.0, 4.5],
            },
            {
                "type": "truss",
                "name": null,
                "from": [-6.0, 6.0, 1.0],
                "to": [6.0, 6.0, 1.0],
                "profile": "triangle-30",
            },
        ]);
        assert_eq!(scene["stage"], expected);
    }

    #[test]
    fn the_scene_has_cells_where_the_sdk_says() {
        let code = "const bar = fixture(ledBar(4), { id: 'bar', patch: '1.1', mode: 'rgb' })
const wall = sdk.defineFixture({
  name: 'Wall', manufacturer: 'Test', shape: 'blinder',
  cells: { columns: 2, rows: 2, spacing: 0.5 },
  modes: { all: [0, 1, 2, 3].map((cell) => ({ name: `D${cell}`, attribute: 'dimmer', cell })) },
})
const four = fixture(wall, { id: 'wall', patch: '2.1' })
// The names say where they are.
const name = ({ x, y, z }) => `${x},${y},${z}`
for (const f of [bar, four]) for (const c of f.cells) sdk.group(`${c.id}:${name(c.position)}`, [c])";
        let (_dir, session) = open(&format!(
            "import * as sdk from '@iridian-dmx/sdk'
import {{ ledBar }} from '@iridian-dmx/fixtures-generic'
const {{ fixture }} = sdk
{code}"
        ));
        let show = session.show();
        let scene = SceneView::from(&*show);
        let cells = scene.fixtures.iter().flat_map(|fixture| &fixture.cells);
        let names = cells.map(|SceneCell { name, position }| {
            // Zero has no sign.
            let [x, y, z] = position.map(|metres| metres + 0.0);
            format!("{name}:{x},{y},{z}")
        });
        let expected: Vec<_> = show.groups.iter().map(|group| group.name.clone()).collect();
        assert_eq!(expected.len(), 8);
        assert_eq!(names.collect::<Vec<_>>(), expected);
    }
}
