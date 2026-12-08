//! Wavefront OBJ.

use std::{io::Cursor, path::Path};

use super::{GREY, Model, read};

pub fn load(path: &Path) -> Result<Model, String> {
    let bytes = read(path)?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let options = tobj::LoadOptions {
        triangulate: true,
        ignore_points: true,
        ignore_lines: true,
        ..Default::default()
    };
    let (objects, materials) = tobj::load_obj_buf(&mut Cursor::new(bytes), &options, |file| {
        let name = file.file_name().ok_or(tobj::LoadError::OpenFileFailed)?;
        let bytes = read(&folder.join(name)).map_err(|_| tobj::LoadError::OpenFileFailed)?;
        tobj::load_mtl_buf(&mut Cursor::new(bytes))
    })
    .map_err(|error| format!("it is not a valid OBJ file: {error}"))?;
    // Without them, everything is grey.
    let materials = materials.unwrap_or_default();
    let mut model = Model::default();
    for object in objects {
        let mesh = object.mesh;
        let material = mesh.material_id.and_then(|id| materials.get(id));
        let color = material.map_or(GREY, |material| {
            let [r, g, b] = material.diffuse.unwrap_or([GREY[0]; 3]).map(linear);
            [r, g, b, material.dissolve.unwrap_or(1.0).clamp(0.0, 1.0)]
        });
        let (positions, _) = mesh.positions.as_chunks::<3>();
        model.add(positions.iter().copied(), mesh.indices.into_iter(), color)?;
    }
    Ok(model)
}

/// The amount of light of a colour on a screen.
fn linear(value: f32) -> f32 {
    value.clamp(0.0, 1.0).powf(2.2)
}
