//! Writes the models of fixtures, as binary glTF.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{
    MOST_IN_FIXTURE, Model, Surface,
    outline::{Area, simplify},
};

/// What a part of a fixture turns along with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Joint {
    /// Nothing.
    #[default]
    Base,
    /// Its pan.
    Yoke,
    /// Its pan and tilt.
    Head,
}

impl Joint {
    pub const ALL: [Self; 3] = [Self::Base, Self::Yoke, Self::Head];

    /// The name of the part of a model that turns along with it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Yoke => "yoke",
            Self::Head => "head",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let named = |joint: &Self| name.eq_ignore_ascii_case(joint.name());
        Self::ALL.into_iter().find(named)
    }
}

/// The model of a fixture.
#[derive(Default)]
pub struct Body {
    parts: [Model; 3],
    /// Where light comes out, and how wide it is there.
    pub lens: Option<(Joint, [f32; 3], f32)>,
}

impl Body {
    /// Adds something to a part of it. `place` says where its corners are in the fixture.
    pub fn add(
        &mut self,
        joint: Joint,
        model: &Model,
        place: impl Fn([f32; 3]) -> [f32; 3],
    ) -> Result<(), String> {
        let mut indices = model.indices.as_slice();
        for part in &model.parts {
            let part_indices;
            (part_indices, indices) = indices.split_at(part.indices as usize);
            let [r, g, b, _] = part.surface.color;
            // Images would be too much for what fixtures usually look like.
            let surface = Surface::plain([r, g, b, 1.0]);
            let mut used = HashMap::new();
            let mut positions = Vec::new();
            let own = part_indices.iter().map(|index| {
                *used.entry(*index).or_insert_with(|| {
                    positions.push(place(model.positions[*index as usize]));
                    positions.len() as u32 - 1
                })
            });
            let own: Vec<u32> = own.collect();
            let target = &mut self.parts[joint as usize];
            target.add(joint, positions.into_iter(), &[], own.into_iter(), surface)?;
        }
        Ok(())
    }

    /// The corners of the smallest box that all of it is in.
    pub fn bounds(&self) -> Option<[[f32; 3]; 2]> {
        let positions = || self.parts.iter().flat_map(|part| &part.positions);
        positions().next()?;
        let least = positions().fold([f32::MAX; 3], |a, b| [0, 1, 2].map(|i| a[i].min(b[i])));
        let greatest = positions().fold([f32::MIN; 3], |a, b| [0, 1, 2].map(|i| a[i].max(b[i])));
        Some([least, greatest])
    }

    /// As a file. Nothing if there is nothing to see.
    pub fn write(&self) -> Option<Vec<u8>> {
        let mut file = File::default();
        let total: usize = self.parts.iter().map(|part| part.indices.len() / 3).sum();
        let share = (MOST_IN_FIXTURE as f64 / total.max(1) as f64).min(1.0);
        for joint in Joint::ALL {
            file.part(joint.name(), &self.parts[joint as usize], share);
        }
        if file.nodes.is_empty() {
            return None;
        }
        if let Some((joint, [x, y, z], width)) = self.lens {
            let name = joint.name();
            let parent = file.nodes.iter().position(|node| node["name"] == name);
            let lens = json!({
                "name": "lens",
                "translation": [x, y, z],
                "scale": [width, 1, width],
            });
            let lens = file.add("nodes", lens);
            let parent = parent.unwrap_or_else(|| {
                let node = file.add("nodes", json!({ "name": name }));
                file.top.push(node);
                node
            });
            file.nodes[parent]["children"] = json!([lens]);
        }
        Some(file.finish())
    }
}

#[derive(Default)]
struct File {
    data: Vec<u8>,
    nodes: Vec<Value>,
    top: Vec<usize>,
    meshes: Vec<Value>,
    materials: Vec<Value>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl File {
    /// Adds something, and says which one it is.
    fn add(&mut self, list: &str, value: Value) -> usize {
        let list = match list {
            "nodes" => &mut self.nodes,
            "materials" => &mut self.materials,
            "views" => &mut self.views,
            _ => &mut self.accessors,
        };
        // Materials are shared.
        if let Some(same) = list.iter().position(|other| *other == value) {
            return same;
        }
        list.push(value);
        list.len() - 1
    }

    fn part(&mut self, name: &str, model: &Model, share: f64) {
        let (all, _) = model.indices.as_chunks::<3>();
        let area = Area::of(&model.positions, all);
        let mut rest = all;
        let mut primitives = Vec::new();
        for part in &model.parts {
            let part_triangles;
            (part_triangles, rest) = rest.split_at(part.indices as usize / 3);
            let mut triangles = part_triangles.to_vec();
            let most = (triangles.len() as f64 * share).ceil() as usize;
            simplify(&model.positions, &mut triangles, &area, most);
            if triangles.is_empty() {
                continue;
            }
            primitives.push(self.primitive(&model.positions, &triangles, part.surface.color));
        }
        if primitives.is_empty() {
            return;
        }
        self.meshes.push(json!({ "primitives": primitives }));
        let node = json!({ "name": name, "mesh": self.meshes.len() - 1 });
        let node = self.add("nodes", node);
        self.top.push(node);
    }

    fn primitive(&mut self, all: &[[f32; 3]], triangles: &[[u32; 3]], color: [f32; 4]) -> Value {
        let mut used = HashMap::new();
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let indices = triangles.as_flattened().iter().map(|index| {
            *used.entry(*index).or_insert_with(|| {
                positions.push(all[*index as usize]);
                positions.len() as u32 - 1
            })
        });
        let indices: Vec<u32> = indices.collect();
        let least = positions
            .iter()
            .fold([f32::MAX; 3], |a, b| [0, 1, 2].map(|i| a[i].min(b[i])));
        let greatest = positions
            .iter()
            .fold([f32::MIN; 3], |a, b| [0, 1, 2].map(|i| a[i].max(b[i])));
        let bytes = positions.iter().flatten().flat_map(|n| n.to_le_bytes());
        let view = self.view(bytes.collect());
        let position = self.add(
            "accessors",
            json!({
                "bufferView": view, "componentType": 5126, "type": "VEC3",
                "count": positions.len(), "min": least, "max": greatest,
            }),
        );
        let bytes = indices.iter().flat_map(|n| n.to_le_bytes());
        let view = self.view(bytes.collect());
        let indices = self.add(
            "accessors",
            json!({
                "bufferView": view, "componentType": 5125, "type": "SCALAR", "count": indices.len(),
            }),
        );
        let rounded = color.map(|n| (f64::from(n) * 1000.0).round() / 1000.0);
        let look = json!({ "baseColorFactor": rounded, "metallicFactor": 0 });
        let material = self.add(
            "materials",
            json!({ "pbrMetallicRoughness": look, "doubleSided": true }),
        );
        json!({ "attributes": { "POSITION": position }, "indices": indices, "material": material })
    }

    fn view(&mut self, bytes: Vec<u8>) -> usize {
        let view = json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        self.data.extend(bytes);
        self.add("views", view)
    }

    fn finish(self) -> Vec<u8> {
        let json = json!({
            "asset": { "version": "2.0", "generator": "Iridian" },
            "scene": 0,
            "scenes": [{ "nodes": self.top }],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "materials": self.materials,
            "accessors": self.accessors,
            "bufferViews": self.views,
            "buffers": [{ "byteLength": self.data.len() }],
        });
        let mut json = json.to_string().into_bytes();
        json.resize(json.len().next_multiple_of(4), b' ');
        // Its data always is a multiple of 4.
        let length = 12 + 8 + json.len() + 8 + self.data.len();
        let mut file = b"glTF".to_vec();
        for number in [2, length as u32, json.len() as u32] {
            file.extend(number.to_le_bytes());
        }
        file.extend(b"JSON");
        file.extend(json);
        file.extend((self.data.len() as u32).to_le_bytes());
        file.extend(b"BIN\0");
        file.extend(self.data);
        file
    }
}
