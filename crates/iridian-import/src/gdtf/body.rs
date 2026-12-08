//! The 3D model of a fixture.

use std::collections::HashMap;

use super::{Tree, Vector, Zip};
use crate::{
    draft::rounded,
    model::{Body, Model},
    xml::Element,
};

/// How large a model can be.
const MAX_MODEL: usize = 50_000_000;
/// What all parts can have together, before they are simplified.
const MAX_TRIANGLES: usize = 3_000_000;

pub struct Assembled {
    /// As binary glTF.
    pub file: Option<Vec<u8>>,
    /// Width, height and depth, in metres.
    pub size: Option<Vector>,
    /// What is missing.
    pub problems: Vec<String>,
}

/// Puts the parts of a fixture together, if it has models.
pub fn assemble(zip: &Zip, fixture: &Element, tree: &Tree) -> Result<Option<Assembled>, String> {
    let models = fixture.child("Models");
    let models = models.iter().flat_map(|models| models.all("Model"));
    let models: HashMap<_, _> = models
        .filter_map(|model| Some((model.attribute("Name")?, model)))
        .collect();
    let mut loaded: HashMap<&str, Option<Model>> = HashMap::new();
    let mut body = Body::default();
    let mut problems = Vec::new();
    let mut triangles = 0;
    // What only has its size is better shown as something generic.
    let mut has_files = false;
    for (i, place) in tree.places.iter().enumerate() {
        let Some((name, element)) = place.model.and_then(|name| models.get_key_value(name)) else {
            continue;
        };
        let model = loaded.entry(name).or_insert_with(|| {
            load(zip, element).unwrap_or_else(|problem| {
                problems.push(format!("{name}: {problem}"));
                shape(element)
            })
        });
        let Some(model) = model else { continue };
        has_files |= element
            .attribute("File")
            .is_some_and(|file| !file.is_empty());
        triangles += model.indices.len() / 3;
        if triangles > MAX_TRIANGLES {
            return Err("it has too many triangles".into());
        }
        body.add(tree.joint_of(i), model, |position| {
            let position = tree.locate(i, position.map(f64::from));
            position.map(|n| n as f32)
        })?;
    }
    let bounds = body.bounds();
    let size = bounds.map(|[least, greatest]| {
        [0, 1, 2].map(|i| rounded(f64::from(greatest[i] - least[i])).max(0.001))
    });
    body.lens = tree.lens().map(|(joint, position, width)| {
        let position = position.map(|n| n as f32);
        (joint, position, width as f32)
    });
    Ok(Some(Assembled {
        file: body.write().filter(|_| has_files),
        size,
        problems,
    }))
}

/// Reads a model in metres. Nothing if it is not in a file.
fn load(zip: &Zip, element: &Element) -> Result<Option<Model>, String> {
    let file = element.attribute("File").unwrap_or_default();
    if file.is_empty() {
        return Ok(shape(element));
    }
    let wanted = file.to_lowercase();
    let mut found = None;
    let folders = [
        ("models/gltf/", "glb"),
        ("models/gltf/", "gltf"),
        ("models/3ds/", "3ds"),
        ("models/gltf_low/", "glb"),
        ("models/3ds_low/", "3ds"),
    ];
    for (folder, extension) in folders {
        // What is there may be written differently.
        let path = format!("{folder}{wanted}.{extension}");
        let name = zip.names().find(|name| name.to_lowercase() == path);
        if let Some(name) = name {
            found = Some((name, extension));
            break;
        }
    }
    let (name, extension) = found.ok_or("it is missing")?;
    let mut model = Model::decode(&zip.read(name, MAX_MODEL)?, extension)?;
    if extension != "3ds" {
        // These have Y up.
        for position in &mut model.positions {
            let [x, y, z] = *position;
            *position = [x, -z, y];
        }
    }
    // It may have any size, but is as large as it says.
    let mut least = [f32::MAX; 3];
    let mut greatest = [f32::MIN; 3];
    for position in model.indices.iter().map(|i| model.positions[*i as usize]) {
        least = [0, 1, 2].map(|i| least[i].min(position[i]));
        greatest = [0, 1, 2].map(|i| greatest[i].max(position[i]));
    }
    let size = size_of(element);
    let scale = [0, 1, 2].map(|i| {
        let is = greatest[i] - least[i];
        match size[i] > 0.0 && is > 1e-9 {
            true => size[i] / is,
            false => 1.0,
        }
    });
    for position in &mut model.positions {
        *position = [0, 1, 2].map(|i| position[i] * scale[i]);
    }
    Ok(Some(model))
}

/// Along X, Y and Z.
fn size_of(element: &Element) -> [f32; 3] {
    ["Length", "Width", "Height"].map(|name| match element.number(name) {
        Some(number) if number > 0.0 && number < 100.0 => number as f32,
        _ => 0.0,
    })
}

/// What parts look like that only say what kind of thing they are.
fn shape(element: &Element) -> Option<Model> {
    let [x, y, z] = size_of(element);
    if x == 0.0 || y == 0.0 || z == 0.0 {
        return None;
    }
    let kind = element.attribute("PrimitiveType").unwrap_or_default();
    let mut model = Model::default();
    match kind {
        "Pigtail" => return None,
        "Cylinder" => cylinder(&mut model, [x, y, z]),
        // Parts hang from what they turn on.
        _ if kind.starts_with("Base") => block(&mut model, [x, y, z], [0.0, 0.0, -z / 2.0]),
        "Yoke" => {
            let arm = x * 0.12;
            for side in [-1.0, 1.0] {
                let middle = [side * (x - arm) / 2.0, 0.0, -z / 2.0];
                block(&mut model, [arm, y, z], middle);
            }
            block(&mut model, [x, y, z * 0.15], [0.0, 0.0, -z * 0.075]);
        }
        _ => block(&mut model, [x, y, z], [0.0; 3]),
    }
    Some(model)
}

fn block(model: &mut Model, size: [f32; 3], middle: [f32; 3]) {
    let corners = (0..8u32).map(|corner| {
        [0, 1, 2].map(|i| {
            let side = if corner >> i & 1 == 1 { 0.5 } else { -0.5 };
            middle[i] + size[i] * side
        })
    });
    let sides = [
        [0, 2, 3, 0, 3, 1],
        [4, 5, 7, 4, 7, 6],
        [0, 1, 5, 0, 5, 4],
        [2, 6, 7, 2, 7, 3],
        [0, 4, 6, 0, 6, 2],
        [1, 3, 7, 1, 7, 5],
    ];
    model.add_plain(corners, sides.into_iter().flatten());
}

fn cylinder(model: &mut Model, [x, y, z]: [f32; 3]) {
    const SIDES: u32 = 16;
    let ring = move |height: f32| {
        (0..SIDES).map(move |i| {
            let (sin, cos) = (i as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
            [cos * x / 2.0, sin * y / 2.0, height * z / 2.0]
        })
    };
    let ends = [[0.0, 0.0, -z / 2.0], [0.0, 0.0, z / 2.0]];
    let corners = ring(-1.0).chain(ring(1.0)).chain(ends);
    let sides = (0..SIDES).flat_map(|i| {
        let (a, b) = (i, (i + 1) % SIDES);
        let (c, d) = (a + SIDES, b + SIDES);
        let (bottom, top) = (2 * SIDES, 2 * SIDES + 1);
        [a, b, d, a, d, c, bottom, b, a, top, c, d]
    });
    model.add_plain(corners, sides);
}
