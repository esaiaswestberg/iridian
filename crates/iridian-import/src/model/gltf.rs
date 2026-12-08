//! glTF, as text or binary.

use std::path::{Component, Path};

use base64::{Engine, prelude::BASE64_STANDARD};
use gltf::{Gltf, Node, Primitive, buffer, mesh::Mode, scene::Transform};

use super::{GREY, MOST_TRIANGLES, Model, read};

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
    let bytes = read(path)?;
    let gltf = Gltf::from_slice(&bytes).map_err(|error| match error {
        // Nothing else is said about these.
        gltf::Error::Validation(errors)
            if errors
                .iter()
                .any(|(path, _)| path.as_str().contains("extensionsRequired")) =>
        {
            let json = gltf::json::Root::from_slice(json_of(&bytes));
            let names = json.map(|json| json.extensions_required.join(", "));
            let names = names.unwrap_or_default();
            format!("it needs {names}, which is not supported. Export it without compression")
        }
        error => format!("it is not valid glTF: {error}"),
    })?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let buffers = gltf.buffers().map(|buffer| match buffer.source() {
        buffer::Source::Bin => gltf.blob.clone().ok_or_else(|| "it is incomplete".into()),
        buffer::Source::Uri(uri) => read_uri(folder, uri),
    });
    let mut reader = Reader {
        buffers: buffers.collect::<Result<Vec<_>, String>>()?,
        model: Model::default(),
        nodes: 0,
    };
    for (buffer, data) in gltf.buffers().zip(&reader.buffers) {
        if data.len() < buffer.length() {
            return Err("it is incomplete".into());
        }
    }
    let scene = gltf.default_scene().or_else(|| gltf.scenes().next());
    for node in scene.iter().flat_map(|scene| scene.nodes()) {
        reader.node(&node, &IDENTITY, 0)?;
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

/// Reads a buffer that is not in the file, or is there as text.
fn read_uri(folder: &Path, uri: &str) -> Result<Vec<u8>, String> {
    if let Some(data) = uri.strip_prefix("data:") {
        let data = data.split_once(";base64,").map(|(_, data)| data);
        let data = data.and_then(|data| BASE64_STANDARD.decode(data).ok());
        return data.ok_or_else(|| "it has data that cannot be read".into());
    }
    let file = decode(uri);
    let file = Path::new(&file);
    // Nor from the internet.
    let inside = |component| matches!(component, Component::Normal(_) | Component::CurDir);
    if uri.contains(':') || !file.components().all(inside) {
        return Err(format!("it needs {uri}, which is not in its folder"));
    }
    read(&folder.join(file))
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

struct Reader {
    buffers: Vec<Vec<u8>>,
    model: Model,
    nodes: usize,
}

impl Reader {
    fn node(&mut self, node: &Node, parent: &Matrix, depth: usize) -> Result<(), String> {
        self.nodes += 1;
        if depth > DEEPEST || self.nodes > MOST_NODES {
            return Err("it has too many parts within parts".into());
        }
        let matrix = match node.transform() {
            Transform::Matrix { matrix } => multiply(parent, &matrix),
            transform => multiply(parent, &transform.matrix()),
        };
        for primitive in node.mesh().iter().flat_map(|mesh| mesh.primitives()) {
            self.primitive(&primitive, &matrix)?;
        }
        for child in node.children() {
            self.node(&child, &matrix, depth + 1)?;
        }
        Ok(())
    }

    fn primitive(&mut self, primitive: &Primitive, matrix: &Matrix) -> Result<(), String> {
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
        let look = material.pbr_metallic_roughness();
        let color = match material.index() {
            Some(_) if look.base_color_texture().is_none() => look.base_color_factor(),
            _ => GREY,
        };
        self.model
            .add(positions.into_iter(), indices.into_iter(), color)
    }
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    b.map(|column| std::array::from_fn(|row| (0..4).map(|i| a[i][row] * column[i]).sum()))
}

fn transform(matrix: &Matrix, [x, y, z]: [f32; 3]) -> [f32; 3] {
    let at =
        |row: usize| matrix[0][row] * x + matrix[1][row] * y + matrix[2][row] * z + matrix[3][row];
    [at(0), at(1), at(2)]
}
