//! Wavefront OBJ.

use std::{
    cell::RefCell,
    io::Cursor,
    path::{Component, Path, PathBuf},
};

use super::{GREY, Joint, MOST_TRIANGLES, Model, Surface, images::Images, read};

pub fn load(path: &Path) -> Result<Model, String> {
    let bytes = read(path)?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let options = tobj::LoadOptions {
        triangulate: true,
        ignore_points: true,
        ignore_lines: true,
        ..Default::default()
    };
    let files = RefCell::new(Vec::new());
    let (objects, materials) = tobj::load_obj_buf(&mut Cursor::new(bytes), &options, |file| {
        let name = file.file_name().ok_or(tobj::LoadError::OpenFileFailed)?;
        let path = folder.join(name);
        files.borrow_mut().push(path.clone());
        let bytes = read(&path).map_err(|_| tobj::LoadError::OpenFileFailed)?;
        tobj::load_mtl_buf(&mut Cursor::new(bytes))
    })
    .map_err(|error| format!("it is not a valid OBJ file: {error}"))?;
    // Without them, everything is grey.
    let materials = materials.unwrap_or_default();
    let mut model = Model {
        files: files.into_inner(),
        ..Model::default()
    };
    let mut images = Images::default();
    for object in objects {
        let mesh = object.mesh;
        let material = mesh.material_id.and_then(|id| materials.get(id));
        let texture = material.and_then(|material| material.diffuse_texture.as_deref());
        let has_uvs = mesh.texcoord_indices.len() == mesh.indices.len();
        let image = texture.filter(|_| has_uvs).and_then(|texture| {
            let path = folder.join(file_of(texture));
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !model.files.contains(&path) {
                model.files.push(path.clone());
            }
            images.add(&mut model, texture, &name, || read(&path))
        });
        let mut surface = Surface::plain(material.map_or(GREY, |material| {
            let usual = if image.is_some() { 1.0 } else { GREY[0] };
            let [r, g, b] = material.diffuse.unwrap_or([usual; 3]).map(linear);
            [r, g, b, material.dissolve.unwrap_or(1.0).clamp(0.0, 1.0)]
        }));
        let (positions, _) = mesh.positions.as_chunks::<3>();
        if image.is_none() {
            let positions = positions.iter().copied();
            model.add(
                Joint::Base,
                positions,
                &[],
                mesh.indices.into_iter(),
                surface,
            )?;
            continue;
        }
        surface.image = image;
        // Corners can be in several places of it.
        let (known, _) = mesh.texcoords.as_chunks::<2>();
        let mut uvs = Vec::new();
        let mut corners = Vec::new();
        let indices = mesh.indices.iter().zip(&mesh.texcoord_indices);
        for (position, uv) in indices.take(MOST_TRIANGLES * 3 + 1) {
            let position = positions.get(*position as usize);
            corners.push(*position.ok_or("it is damaged: it has triangles without corners")?);
            let [u, v] = known.get(*uv as usize).copied().unwrap_or_default();
            uvs.push([u, 1.0 - v]);
        }
        let count = corners.len() as u32;
        model.add(Joint::Base, corners.into_iter(), &uvs, 0..count, surface)?;
    }
    Ok(model)
}

/// The path of an image, in the folder of the model. There can be options before it.
fn file_of(texture: &str) -> PathBuf {
    let mut rest = texture.trim();
    while rest.starts_with('-') {
        let mut words = rest.split_whitespace().skip(1).peekable();
        let is_value = |word: &&str| {
            word.parse::<f32>().is_ok()
                || matches!(*word, "on" | "off" | "r" | "g" | "b" | "m" | "l" | "z")
        };
        while words.next_if(is_value).is_some() {}
        let Some(next) = words.next() else { break };
        // Paths can have spaces in them.
        let start = next.as_ptr() as usize - rest.as_ptr() as usize;
        rest = &rest[start..];
    }
    let path = PathBuf::from(rest.replace('\\', "/"));
    let inside = |component| matches!(component, Component::Normal(_) | Component::CurDir);
    match path.components().all(inside) && !rest.contains(':') {
        true => path,
        // It is where it was made that it is there.
        false => path.file_name().map(PathBuf::from).unwrap_or_default(),
    }
}

/// The amount of light of a colour on a screen.
fn linear(value: f32) -> f32 {
    value.clamp(0.0, 1.0).powf(2.2)
}
