//! glTF, as text or binary.

use std::path::{Component, Path, PathBuf};

use base64::{Engine, prelude::BASE64_STANDARD};
use gltf::{
    Glb, Gltf, Material, Node, Primitive, buffer, image, material::AlphaMode, mesh::Mode,
    scene::Transform,
};
use serde_json::Value;

use super::{GREY, Joint, Lens, MOST_TRIANGLES, Model, Surface, compression, images::Images, read};

/// Nodes within nodes. More are probably a circle.
const DEEPEST: usize = 64;
const MOST_NODES: usize = 100_000;

/// By column, like those of nodes.
type Matrix = [[f32; 4]; 4];

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub fn load(path: &Path) -> Result<Model, String> {
    let folder = path.parent().unwrap_or(Path::new(""));
    decode_file(&read(path)?, Some(folder))
}

/// Other files that it needs are in the folder. Without one, it must not need any.
pub fn decode_file(bytes: &[u8], folder: Option<&Path>) -> Result<Model, String> {
    let mut model = Model::default();
    let root = serde_json::from_slice::<Value>(json_of(bytes));
    if let Ok(mut root) = root
        && compression::is_compressed(&root)
    {
        let buffers = root["buffers"].as_array().into_iter().flatten();
        let buffers = buffers.map(|buffer| match buffer["uri"].as_str() {
            _ if compression::is_fallback(buffer) => Ok(Vec::new()),
            Some(uri) => read_uri(folder, uri, &mut model.files),
            None => Glb::from_slice(bytes)
                .ok()
                .and_then(|glb| Some(glb.bin?.into_owned()))
                .ok_or_else(|| "it is incomplete".into()),
        });
        let mut buffers = buffers.collect::<Result<_, String>>()?;
        compression::decompress(&mut root, &mut buffers)?;
        let gltf = parse(&root.to_string().into_bytes())?;
        return assemble(&gltf, folder, buffers, model);
    }
    let gltf = parse(bytes)?;
    let buffers = gltf.buffers().map(|buffer| match buffer.source() {
        buffer::Source::Bin => gltf.blob.clone().ok_or_else(|| "it is incomplete".into()),
        buffer::Source::Uri(uri) => read_uri(folder, uri, &mut model.files),
    });
    let buffers = buffers.collect::<Result<_, String>>()?;
    assemble(&gltf, folder, buffers, model)
}

fn parse(bytes: &[u8]) -> Result<Gltf, String> {
    Gltf::from_slice(bytes).map_err(|error| match error {
        // Nothing else is said about these.
        gltf::Error::Validation(errors)
            if errors
                .iter()
                .any(|(path, _)| path.as_str().contains("extensionsRequired")) =>
        {
            let json = gltf::json::Root::from_slice(json_of(bytes));
            let names = json.map(|json| json.extensions_required.join(", "));
            let names = names.unwrap_or_default();
            format!("it needs {names}, which is not supported. Export it without compression")
        }
        error => format!("it is not valid glTF: {error}"),
    })
}

fn assemble(
    gltf: &Gltf,
    folder: Option<&Path>,
    buffers: Vec<Vec<u8>>,
    model: Model,
) -> Result<Model, String> {
    let mut reader = Reader {
        folder,
        buffers,
        model,
        images: Images::default(),
        nodes: 0,
    };
    for (buffer, data) in gltf.buffers().zip(&reader.buffers) {
        if data.len() < buffer.length() {
            return Err("it is incomplete".into());
        }
    }
    let scene = gltf.default_scene().or_else(|| gltf.scenes().next());
    for node in scene.iter().flat_map(|scene| scene.nodes()) {
        reader.node(&node, &IDENTITY, Joint::Base, 0)?;
    }
    Ok(reader.model)
}

/// The text of a file, even if it is binary.
fn json_of(bytes: &[u8]) -> &[u8] {
    if !bytes.starts_with(b"glTF") {
        return bytes;
    }
    let length = bytes.get(12..16).and_then(|b| b.try_into().ok());
    let length = u32::from_le_bytes(length.unwrap_or_default()) as usize;
    bytes.get(20..20 + length).unwrap_or_default()
}

/// Reads something that is not in the file, or is there as text. Adds to the files that were used.
fn read_uri(folder: Option<&Path>, uri: &str, files: &mut Vec<PathBuf>) -> Result<Vec<u8>, String> {
    if let Some(data) = uri.strip_prefix("data:") {
        let data = data.split_once(";base64,").map(|(_, data)| data);
        let data = data.and_then(|data| BASE64_STANDARD.decode(data).ok());
        return data.ok_or_else(|| "it has data that cannot be read".into());
    }
    let file = decode(uri);
    let file = Path::new(&file);
    // Nor from the internet.
    let inside = |component| matches!(component, Component::Normal(_) | Component::CurDir);
    let folder = folder.filter(|_| !uri.contains(':') && file.components().all(inside));
    let folder = folder.ok_or_else(|| format!("it needs {uri}, which is not in its folder"))?;
    let path = folder.join(file);
    files.push(path.clone());
    read(&path)
}

/// Replaces codes such as `%20`.
fn decode(uri: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = uri.as_bytes();
    while let [first, after @ ..] = rest {
        let code = after.get(..2).and_then(|code| str::from_utf8(code).ok());
        let code = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        match (first, code) {
            (b'%', Some(byte)) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

struct Reader<'a> {
    folder: Option<&'a Path>,
    buffers: Vec<Vec<u8>>,
    model: Model,
    images: Images,
    nodes: usize,
}

impl Reader<'_> {
    fn node(
        &mut self,
        node: &Node,
        parent: &Matrix,
        joint: Joint,
        depth: usize,
    ) -> Result<(), String> {
        self.nodes += 1;
        if depth > DEEPEST || self.nodes > MOST_NODES {
            return Err("it has too many parts within parts".into());
        }
        let matrix = match node.transform() {
            Transform::Matrix { matrix } => multiply(parent, &matrix),
            transform => multiply(parent, &transform.matrix()),
        };
        // That of a fixture says with their names what turns.
        let name = node.name().unwrap_or_default();
        let joint = Joint::named(name).unwrap_or(joint);
        if name.eq_ignore_ascii_case("lens") && self.model.lens.is_none() {
            let [x, y, z, _] = matrix[3];
            let [a, b, c, _] = matrix[0];
            let (position, width) = ([x, y, z], (a * a + b * b + c * c).sqrt());
            let finite = position.iter().all(|n| n.is_finite()) && width.is_finite();
            self.model.lens = finite.then_some(Lens {
                joint,
                position,
                width,
            });
        }
        for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
            self.primitive(&primitive, &matrix, joint)?;
        }
        for child in node.children() {
            self.node(&child, &matrix, joint, depth + 1)?;
        }
        Ok(())
    }

    fn primitive(
        &mut self,
        primitive: &Primitive,
        matrix: &Matrix,
        joint: Joint,
    ) -> Result<(), String> {
        let mode = primitive.mode();
        if !matches!(
            mode,
            Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
        ) {
            return Ok(());
        }
        let accessors = primitive.attributes().map(|(_, accessor)| accessor);
        let most = accessors.chain(primitive.indices());
        // Before any of it is read.
        if most
            .map(|a| a.count())
            .any(|count| count > MOST_TRIANGLES * 3)
        {
            return Err(format!(
                "it has more than {} million triangles. Simplify it in a 3D program",
                MOST_TRIANGLES / 1_000_000
            ));
        }
        let views = primitive.attributes().map(|(_, accessor)| accessor);
        for view in views.chain(primitive.indices()).filter_map(|a| a.view()) {
            let end = view.offset().checked_add(view.length());
            if end.is_none_or(|end| end > self.buffers[view.buffer().index()].len()) {
                return Err("it is damaged: it has too little data".into());
            }
        }
        let reader = primitive.reader(|buffer| Some(&self.buffers[buffer.index()]));
        let Some(positions) = reader.read_positions() else {
            return Ok(());
        };
        let positions: Vec<_> = positions.map(|point| transform(matrix, point)).collect();
        let indices: Vec<u32> = match reader.read_indices() {
            Some(indices) => indices.into_u32().collect(),
            None => (0..positions.len() as u32).collect(),
        };
        let indices: Vec<u32> = match mode {
            Mode::Triangles => indices,
            Mode::TriangleStrip => indices.windows(3).flatten().copied().collect(),
            _ => {
                let first = indices.first().copied().unwrap_or_default();
                let edges = indices.get(1..).unwrap_or_default().windows(2);
                edges.flat_map(|edge| [first, edge[0], edge[1]]).collect()
            }
        };
        let material = primitive.material();
        let texture = material.pbr_metallic_roughness().base_color_texture();
        let transform = texture.as_ref().and_then(|t| t.texture_transform());
        let set = transform.as_ref().and_then(|t| t.tex_coord());
        let set = set.or(texture.map(|t| t.tex_coord()));
        let uvs = set.and_then(|set| reader.read_tex_coords(set));
        let uvs = uvs.into_iter().flat_map(|uvs| uvs.into_f32());
        let uvs: Vec<_> = match transform {
            Some(transform) => uvs.map(|uv| transform_uv(&transform, uv)).collect(),
            None => uvs.collect(),
        };
        let surface = self.surface(&material, !uvs.is_empty());
        self.model.add(
            joint,
            positions.into_iter(),
            &uvs,
            indices.into_iter(),
            surface,
        )
    }

    fn surface(&mut self, material: &Material, has_uvs: bool) -> Surface {
        let look = material.pbr_metallic_roughness();
        let color = look.base_color_factor();
        if material.index().is_none() {
            return Surface::plain(GREY);
        }
        let Some(texture) = look.base_color_texture() else {
            return Surface::plain(color);
        };
        let source = texture.texture().source();
        let image = match has_uvs {
            true => self.image(&source),
            false => None,
        };
        // What the image would look like is not known.
        let Some(image) = image else {
            return Surface::plain(GREY);
        };
        Surface {
            color,
            image: Some(image),
            cutoff: match material.alpha_mode() {
                AlphaMode::Opaque => 0.0,
                AlphaMode::Mask => material.alpha_cutoff().unwrap_or(0.5),
                AlphaMode::Blend => 0.5,
            },
        }
    }

    fn image(&mut self, image: &gltf::Image) -> Option<u32> {
        let number = image.index().to_string();
        let name = match image.source() {
            image::Source::Uri { uri, .. } if !uri.starts_with("data:") => decode(uri),
            _ => image.name().unwrap_or(&number).to_owned(),
        };
        let mut files = Vec::new();
        let (folder, buffers) = (self.folder, &self.buffers);
        let result = self
            .images
            .add(&mut self.model, &number, &name, || match image.source() {
                image::Source::Uri { uri, .. } => read_uri(folder, uri, &mut files),
                image::Source::View { view, .. } => {
                    let end = view.offset().checked_add(view.length());
                    let buffer = &buffers[view.buffer().index()];
                    let bytes = end.and_then(|end| buffer.get(view.offset()..end));
                    Ok(bytes.ok_or("it is damaged")?.to_vec())
                }
            });
        self.model.files.extend(files);
        result
    }
}

fn transform_uv(transform: &gltf::texture::TextureTransform, [u, v]: [f32; 2]) -> [f32; 2] {
    let [scale_u, scale_v] = transform.scale();
    let [u, v] = [u * scale_u, v * scale_v];
    let (sin, cos) = transform.rotation().sin_cos();
    let [offset_u, offset_v] = transform.offset();
    [offset_u + cos * u + sin * v, offset_v - sin * u + cos * v]
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    b.map(|column| std::array::from_fn(|row| (0..4).map(|i| a[i][row] * column[i]).sum()))
}

fn transform(matrix: &Matrix, [x, y, z]: [f32; 3]) -> [f32; 3] {
    let at =
        |row: usize| matrix[0][row] * x + matrix[1][row] * y + matrix[2][row] * z + matrix[3][row];
    [at(0), at(1), at(2)]
}
