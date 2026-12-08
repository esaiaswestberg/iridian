//! Reads 3D models: glTF and OBJ.
//!
//! These come from anywhere, so nothing in them is trusted.

mod compression;
mod gltf;
mod images;
mod meshopt;
mod obj;
mod outline;
mod three_ds;
mod write;

use std::{
    collections::HashMap,
    fs,
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

pub use images::Image;
pub use outline::Outline;
pub use write::{Body, Joint};

use outline::{Area, simplify};

/// Larger files are not read, in bytes.
const LARGEST_FILE: u64 = 256 << 20;

/// What can still be drawn along with everything else.
const MOST_TRIANGLES: usize = 2_000_000;

/// How many triangles the model of a fixture may have, as there can be hundreds of them.
const MOST_IN_FIXTURE: usize = 3000;

/// The colour of what has none.
const GREY: [f32; 4] = [0.35, 0.35, 0.35, 1.0];

/// What a model looks like. Which way is up is up to whoever made it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// Corners of triangles.
    pub positions: Vec<[f32; 3]>,
    /// Where each of them is in images, from the top left. Empty if there are no images.
    pub uvs: Vec<[f32; 2]>,
    /// Three positions for each triangle.
    pub indices: Vec<u32>,
    /// Each follows the one before.
    pub parts: Vec<ModelPart>,
    pub images: Vec<Image>,
    /// What casts shadows.
    pub outline: Outline,
    /// Where light comes out, if it is that of a fixture.
    pub lens: Option<Lens>,
    /// The files that it was made of, besides its own, also those that are missing.
    pub files: Vec<PathBuf>,
    /// What is not as it should be. These are messages for people.
    pub warnings: Vec<String>,
}

/// Where light comes out of a fixture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub joint: Joint,
    /// Its middle.
    pub position: [f32; 3],
    pub width: f32,
}

/// Triangles that look the same, and turn together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPart {
    /// How many of the indices it has.
    pub indices: u32,
    /// What it turns along with, if it is that of a fixture.
    pub joint: Joint,
    pub surface: Surface,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Red, green and blue in amounts of light, and how opaque it is. From 0 to 1.
    pub color: [f32; 4],
    /// What is on it, by its position in the images. The colour filters that.
    pub image: Option<u32>,
    /// There are holes where the image is less opaque than this.
    pub cutoff: f32,
}

impl Surface {
    const fn plain(color: [f32; 4]) -> Self {
        Self {
            color,
            image: None,
            cutoff: 0.0,
        }
    }
}

impl Model {
    /// Reads a `.gltf`, `.glb` or `.obj` file. Errors are messages for people.
    pub fn load(path: &Path) -> Result<Self, String> {
        let load = || {
            let extension = path.extension().and_then(|extension| extension.to_str());
            let model = match extension.unwrap_or_default().to_lowercase().as_str() {
                "gltf" | "glb" => gltf::load(path),
                "obj" => obj::load(path),
                _ => Err("it is not a .glb, .gltf or .obj file".into()),
            }?;
            let mut model: Self = model;
            if !model.uvs.is_empty() {
                model.uvs.resize(model.positions.len(), [0.0; 2]);
            }
            model.outline = outline::outline(&model, outline::MOST_TRIANGLES);
            match model.indices.is_empty() {
                true => Err("there is nothing in it to see".into()),
                false => Ok(model),
            }
        };
        // The libraries that are used are not prepared for everything.
        catch_unwind(AssertUnwindSafe(load)).unwrap_or_else(|_| Err("it is damaged".into()))
    }

    /// Reads what would be in a file, if it does not need others.
    pub fn decode(bytes: &[u8], extension: &str) -> Result<Self, String> {
        let decode = || match extension {
            "gltf" | "glb" => gltf::decode_file(bytes, None),
            "3ds" => three_ds::decode(bytes),
            _ => Err("this kind of file is not supported".into()),
        };
        catch_unwind(AssertUnwindSafe(decode)).unwrap_or_else(|_| Err("it is damaged".into()))
    }

    /// As a fixture may look: simpler, and without images.
    pub fn for_fixture(mut self) -> Self {
        self.images.clear();
        self.uvs.clear();
        self.outline = Outline::default();
        let (all, _) = self.indices.as_chunks::<3>();
        let area = Area::of(&self.positions, all);
        let share = (MOST_IN_FIXTURE as f64 / all.len().max(1) as f64).min(1.0);
        let mut rest = all;
        let mut indices = Vec::new();
        for part in &mut self.parts {
            let own;
            (own, rest) = rest.split_at(part.indices as usize / 3);
            let mut triangles = own.to_vec();
            let most = (own.len() as f64 * share).ceil() as usize;
            simplify(&self.positions, &mut triangles, &area, most);
            part.indices = triangles.len() as u32 * 3;
            part.surface = match part.surface.image {
                Some(_) => Surface::plain(GREY),
                None => Surface::plain(part.surface.color),
            };
            indices.extend(triangles.into_flattened());
        }
        self.indices = indices;
        self.parts.retain(|part| part.indices > 0);
        // Corners that nothing needs any more would still be sent.
        let mut used = HashMap::new();
        let mut positions = Vec::new();
        for index in &mut self.indices {
            *index = *used.entry(*index).or_insert_with(|| {
                positions.push(self.positions[*index as usize]);
                positions.len() as u32 - 1
            });
        }
        self.positions = positions;
        self
    }

    /// Adds triangles that are grey.
    pub(crate) fn add_plain(
        &mut self,
        positions: impl Iterator<Item = [f32; 3]>,
        indices: impl Iterator<Item = u32>,
    ) {
        let added = self.add(Joint::Base, positions, &[], indices, Surface::plain(GREY));
        added.expect("it is simple");
    }

    /// Adds triangles. `uvs` can be empty.
    fn add(
        &mut self,
        joint: Joint,
        positions: impl Iterator<Item = [f32; 3]>,
        uvs: &[[f32; 2]],
        indices: impl Iterator<Item = u32>,
        surface: Surface,
    ) -> Result<(), String> {
        let first = self.positions.len();
        self.positions
            .extend(positions.take(MOST_TRIANGLES * 3 + 1));
        let start = self.indices.len();
        let room = MOST_TRIANGLES * 3 - start;
        let count = self.positions.len() - first;
        for index in indices.take(room + 1) {
            if index as usize >= count {
                return Err("it is damaged: it has triangles without corners".into());
            }
            self.indices.push(first as u32 + index);
        }
        if self.indices.len() > MOST_TRIANGLES * 3 || self.positions.len() > MOST_TRIANGLES * 3 {
            return Err(format!(
                "it has more than {} million triangles. Simplify it in a 3D program",
                MOST_TRIANGLES / 1_000_000
            ));
        }
        // Triangles that are not complete do not count.
        self.indices
            .truncate(start + (self.indices.len() - start) / 3 * 3);
        if !self.positions[first..]
            .iter()
            .flatten()
            .all(|m| m.is_finite())
        {
            return Err("it is damaged: it has corners that are nowhere".into());
        }
        if surface.image.is_some() {
            self.uvs.resize(first, [0.0; 2]);
            let uvs = uvs.iter().take(count);
            let finite = |uv: &[f32; 2]| uv.map(|n| if n.is_finite() { n } else { 0.0 });
            self.uvs.extend(uvs.map(finite));
        }
        let indices = (self.indices.len() - start) as u32;
        match self.parts.last_mut() {
            Some(last) if last.surface == surface && last.joint == joint => {
                last.indices += indices;
            }
            _ => self.parts.push(ModelPart {
                indices,
                joint,
                surface,
            }),
        }
        Ok(())
    }
}

/// Reads a file, unless it is too large.
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let name = || path.file_name().unwrap_or_default().to_string_lossy();
    let problem = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound => format!("there is no file {}", name()),
        _ => format!("{} cannot be read: {error}", name()),
    };
    // Opening some other things would wait forever.
    if !fs::metadata(path).map_err(problem)?.is_file() {
        return Err(format!("{} is not a file", name()));
    }
    let mut bytes = Vec::new();
    let file = fs::File::open(path).map_err(problem)?;
    let mut file = file.take(LARGEST_FILE + 1);
    file.read_to_end(&mut bytes).map_err(problem)?;
    match bytes.len() as u64 > LARGEST_FILE {
        true => Err(format!(
            "{} is larger than {} MB",
            name(),
            LARGEST_FILE >> 20
        )),
        false => Ok(bytes),
    }
}

#[cfg(test)]
mod tests;
