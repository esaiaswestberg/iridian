//! Sends 3D models to the visualizer.

use iridian_import::model::{Model, Surface};
use iridian_show::{ModelInfo, ModelState};
use serde::Serialize;
use tauri::ipc::Response;

use crate::state::State;

/// A model that is on the stage.
#[derive(Clone, PartialEq, Serialize)]
pub struct ModelView {
    /// Its path, as in the code.
    file: String,
    /// What to ask for it with. It is another one once the file has changed. Nothing if it has not been loaded.
    number: Option<u64>,
    /// Why it cannot be shown.
    error: Option<String>,
}

impl From<ModelInfo> for ModelView {
    fn from(ModelInfo { file, state }: ModelInfo) -> Self {
        let (number, error) = match state {
            ModelState::Loading => (None, None),
            ModelState::Loaded(number) => (Some(number), None),
            ModelState::Failed(error) => (None, Some(error)),
        };
        Self {
            file,
            number,
            error,
        }
    }
}

#[tauri::command(async)]
pub fn model(state: tauri::State<State>, number: u64) -> Result<Response, String> {
    let model = {
        let open = state.open.lock().unwrap();
        open.as_ref().and_then(|open| open.session.model(number))
    };
    let model = model.ok_or("it is not on the stage any more")?;
    Ok(Response::new(pack(&model)))
}

/// All in four bytes each: how many corners, indices, parts and images there are; of each part, how many indices
/// it has, its colour, the position of its image or -1, and its cutoff; of each image, its width and height; the
/// corners; if there are images, where the corners are in them; the indices; and the pixels of the images. The UI
/// has to know, too: see `models.ts` there.
fn pack(model: &Model) -> Vec<u8> {
    let Model {
        positions,
        uvs,
        indices,
        parts,
        images,
        outline,
        ..
    } = model;
    let numbers = 6 + parts.len() * 7 + images.len() * 2;
    let geometry = positions.len() * 3 + uvs.len() * 2 + indices.len() + outline.indices.len();
    let pixels: usize = images.iter().map(|image| image.pixels.len()).sum();
    let mut bytes = Vec::with_capacity((numbers + geometry) * 4 + pixels);
    let counts = [
        positions.len(),
        indices.len(),
        parts.len(),
        images.len(),
        outline.indices.len(),
    ];
    for count in counts {
        bytes.extend((count as u32).to_le_bytes());
    }
    bytes.extend(outline.slack.to_le_bytes());
    for part in parts {
        bytes.extend(part.indices.to_le_bytes());
        let Surface {
            color,
            image,
            cutoff,
        } = part.surface;
        bytes.extend(color.iter().flat_map(|n| n.to_le_bytes()));
        bytes.extend(image.map_or(-1, |image| image as i32).to_le_bytes());
        bytes.extend(cutoff.to_le_bytes());
    }
    for image in images {
        bytes.extend(image.width.to_le_bytes());
        bytes.extend(image.height.to_le_bytes());
    }
    bytes.extend(positions.iter().flatten().flat_map(|n| n.to_le_bytes()));
    if !images.is_empty() {
        bytes.extend(uvs.iter().flatten().flat_map(|n| n.to_le_bytes()));
    }
    for indices in [indices, &outline.indices] {
        bytes.extend(indices.iter().flat_map(|n| n.to_le_bytes()));
    }
    for image in images {
        bytes.extend_from_slice(&image.pixels);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use iridian_import::model::{Image, ModelPart, Outline};

    use super::*;

    #[test]
    fn models_are_packed() {
        let model = Model {
            positions: vec![[1.0, 2.0, 3.0]],
            uvs: vec![[0.1, 0.2]],
            indices: vec![0, 0, 0],
            parts: vec![ModelPart {
                indices: 3,
                surface: Surface {
                    color: [0.25, 0.5, 0.75, 1.0],
                    image: Some(0),
                    cutoff: 0.3,
                },
            }],
            images: vec![Image {
                width: 1,
                height: 1,
                pixels: vec![1, 2, 3, 4],
            }],
            outline: Outline {
                indices: vec![7],
                slack: 0.6,
            },
            ..Model::default()
        };
        let bytes = pack(&model);
        let (words, rest) = bytes.as_chunks::<4>();
        assert!(rest.is_empty());
        let counts =
            [0, 1, 2, 3, 4, 6, 11, 13, 14, 20, 21, 22, 23].map(|i| u32::from_le_bytes(words[i]));
        assert_eq!(counts, [1, 3, 1, 1, 1, 3, 0, 1, 1, 0, 0, 0, 7]);
        let numbers =
            [5, 7, 8, 9, 10, 12, 15, 16, 17, 18, 19].map(|i| f32::from_le_bytes(words[i]));
        assert_eq!(
            numbers,
            [0.6, 0.25, 0.5, 0.75, 1.0, 0.3, 1.0, 2.0, 3.0, 0.1, 0.2]
        );
        assert_eq!(words[24..], [[1, 2, 3, 4]]);
    }
}
