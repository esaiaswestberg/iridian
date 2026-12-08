//! Makes glTF that is compressed like any other.

use std::collections::HashMap;

use draco_core::{DecodeLimits, DecoderBuffer, Mesh, MeshDecoder};
use serde_json::{Value, json};

use super::{LARGEST_FILE, MOST_TRIANGLES, meshopt};

const DRACO: &str = "KHR_draco_mesh_compression";
const QUANTIZATION: &str = "KHR_mesh_quantization";
const MESHOPT: &str = "EXT_meshopt_compression";

const FLOAT: u64 = 5126;

/// Whether a file is compressed.
pub fn is_compressed(root: &Value) -> bool {
    let lists = ["extensionsRequired", "extensionsUsed"];
    let used = lists.iter().flat_map(|list| items(&root[*list]));
    used.filter_map(Value::as_str).any(is_known)
}

fn is_known(extension: &str) -> bool {
    [DRACO, MESHOPT, QUANTIZATION].contains(&extension)
}

/// Whether a buffer has nothing in it, as it is only for what cannot decompress.
pub fn is_fallback(buffer: &Value) -> bool {
    buffer["extensions"][MESHOPT]["fallback"] == true
}

/// Replaces what is compressed. What nobody looks at may get lost.
pub fn decompress(root: &mut Value, buffers: &mut Vec<Vec<u8>>) -> Result<(), String> {
    let mut decompressor = Decompressor {
        buffers,
        added: 0,
        converted: HashMap::new(),
    };
    decompressor.views(root)?;
    decompressor.meshes(root)?;
    // Fallbacks have become useless.
    for (buffer, data) in items_mut(&mut root["buffers"]).zip(&mut *buffers) {
        if is_fallback(buffer) {
            *data = vec![0; 4];
            buffer["byteLength"] = json!(4);
        }
    }
    // Draco leaves some without data, which have been replaced.
    for accessor in items_mut(&mut root["accessors"]) {
        if accessor.is_object()
            && accessor.get("bufferView").is_none()
            && accessor.get("sparse").is_none()
        {
            accessor["bufferView"] = json!(0);
            accessor["count"] = json!(1);
        }
    }
    for list in ["extensionsRequired", "extensionsUsed"] {
        if let Some(list) = root[list].as_array_mut() {
            list.retain(|name| !name.as_str().is_some_and(is_known));
        }
    }
    if let Some(root) = root.as_object_mut() {
        root.remove("animations");
        // These are null if they were not there.
        root.retain(|_, value| !value.is_null());
    }
    Ok(())
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

fn items_mut(list: &mut Value) -> impl Iterator<Item = &mut Value> {
    list.as_array_mut().into_iter().flatten()
}

fn number(value: &Value) -> usize {
    value.as_u64().unwrap_or(0) as usize
}

fn damaged(what: &str) -> String {
    format!("it is damaged: its {what} cannot be decompressed")
}

struct Decompressor<'a> {
    buffers: &'a mut Vec<Vec<u8>>,
    /// How many bytes there are that were not there before.
    added: u64,
    /// Accessors that have been replaced by others.
    converted: HashMap<u64, usize>,
}

impl Decompressor<'_> {
    /// Part of a buffer.
    fn bytes(&self, view: &Value) -> Result<&[u8], String> {
        let buffer = self.buffers.get(number(&view["buffer"]));
        let start = number(&view["byteOffset"]);
        let end = start.checked_add(number(&view["byteLength"]));
        let bytes = end.and_then(|end| buffer?.get(start..end));
        bytes.ok_or_else(|| "it is damaged: it has too little data".into())
    }

    /// Before there are more bytes.
    fn reserve(&mut self, count: usize, size: usize) -> Result<(), String> {
        let bytes = count.checked_mul(size).ok_or("it is too large")? as u64;
        self.added = self.added.saturating_add(bytes);
        if count > MOST_TRIANGLES * 3 || self.added > LARGEST_FILE {
            return Err("it is too large. Simplify it in a 3D program".into());
        }
        Ok(())
    }

    /// Adds a buffer. Returns its position.
    fn add_buffer(&mut self, root: &mut Value, mut data: Vec<u8>) -> usize {
        // It must not be empty.
        data.resize(data.len().max(4), 0);
        let description = json!({ "byteLength": data.len() });
        self.buffers.push(data);
        push(&mut root["buffers"], description)
    }

    /// Adds numbers. Returns the position of their accessor.
    fn add_accessor(
        &mut self,
        root: &mut Value,
        numbers: &[f32],
        kind: &str,
        size: usize,
    ) -> usize {
        let bytes = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        let mut accessor = json!({
            "componentType": FLOAT,
            "count": numbers.len() / size,
            "type": kind,
        });
        if size == 3 {
            // Positions must have them, but nobody looks.
            accessor["min"] = json!([0, 0, 0]);
            accessor["max"] = json!([0, 0, 0]);
        }
        self.add_view(root, bytes, accessor)
    }

    fn add_view(&mut self, root: &mut Value, bytes: Vec<u8>, mut accessor: Value) -> usize {
        let length = bytes.len().max(1);
        let buffer = self.add_buffer(root, bytes);
        let view = json!({ "buffer": buffer, "byteLength": length });
        accessor["bufferView"] = json!(push(&mut root["bufferViews"], view));
        push(&mut root["accessors"], accessor)
    }

    /// Those that Meshopt has compressed.
    fn views(&mut self, root: &mut Value) -> Result<(), String> {
        let count = items(&root["bufferViews"]).count();
        for i in 0..count {
            let view = &root["bufferViews"][i];
            let extension = &view["extensions"][MESHOPT];
            if !extension.is_object() {
                continue;
            }
            let count = number(&extension["count"]);
            let stride = number(&extension["byteStride"]);
            self.reserve(count, stride)?;
            let extension = extension.clone();
            let bytes = self.bytes(&extension)?;
            let decoded = match extension["mode"].as_str() {
                Some("ATTRIBUTES") => meshopt::vertices(count, stride, bytes),
                Some("TRIANGLES") => {
                    meshopt::triangles(count, bytes).and_then(|i| pack(&i, stride))
                }
                Some("INDICES") => meshopt::indices(count, bytes).and_then(|i| pack(&i, stride)),
                _ => None,
            };
            let mut decoded = decoded.ok_or_else(|| damaged("data"))?;
            // The others are for what is not looked at, such as normals.
            if extension["filter"] == "EXPONENTIAL" {
                meshopt::exponential(&mut decoded);
            }
            let length = decoded.len().max(1);
            let buffer = self.add_buffer(root, decoded);
            let view = &mut root["bufferViews"][i];
            view["buffer"] = json!(buffer);
            view["byteOffset"] = json!(0);
            view["byteLength"] = json!(length);
            view["extensions"] = json!({});
        }
        Ok(())
    }

    fn meshes(&mut self, root: &mut Value) -> Result<(), String> {
        // Those that have already been decompressed, by what they are made of.
        let mut draco: HashMap<String, Value> = HashMap::new();
        for mesh in 0..items(&root["meshes"]).count() {
            for i in 0..items(&root["meshes"][mesh]["primitives"]).count() {
                let mut primitive = root["meshes"][mesh]["primitives"][i].take();
                if !primitive.is_object() {
                    return Err("it is damaged".into());
                }
                let extension = primitive.get("extensions").map(|all| &all[DRACO]);
                let extension = extension.cloned().unwrap_or_default();
                if extension.is_object() {
                    let key = extension.to_string();
                    let known = match draco.get(&key) {
                        Some(known) => known.clone(),
                        None => self.draco(root, &extension)?,
                    };
                    primitive["attributes"] = known["attributes"].clone();
                    primitive["indices"] = known["indices"].clone();
                    primitive["mode"] = json!(4);
                    draco.insert(key, known);
                }
                self.dequantize(root, &mut primitive["attributes"])?;
                if let Some(primitive) = primitive.as_object_mut() {
                    primitive.remove("targets");
                    primitive.remove("extensions");
                    primitive.retain(|_, value| !value.is_null());
                }
                root["meshes"][mesh]["primitives"][i] = primitive;
            }
        }
        Ok(())
    }

    /// Returns the attributes and indices of a primitive.
    fn draco(&mut self, root: &mut Value, extension: &Value) -> Result<Value, String> {
        let view = &root["bufferViews"][number(&extension["bufferView"])];
        let bytes = self.bytes(view)?;
        let mut mesh = Mesh::new();
        let mut limits = DecodeLimits::default();
        limits.max_points = MOST_TRIANGLES as u64 * 3;
        limits.max_faces = MOST_TRIANGLES as u64;
        limits.max_decoded_bytes = LARGEST_FILE;
        let mut buffer = DecoderBuffer::new(bytes).with_limits(limits);
        let decoded = MeshDecoder::new().decode(&mut buffer, &mut mesh);
        decoded.map_err(|_| damaged("triangles"))?;

        let points = mesh.num_points();
        let mut attributes = json!({});
        for (name, id) in extension["attributes"].as_object().into_iter().flatten() {
            let (kind, size) = match name.as_str() {
                "POSITION" => ("VEC3", 3),
                name if name.starts_with("TEXCOORD_") => ("VEC2", 2),
                _ => continue,
            };
            let id = id.as_u64().and_then(|id| id.try_into().ok());
            let attribute = id.and_then(|id| mesh.attribute_by_unique_id(id));
            let attribute = attribute.ok_or_else(|| damaged("triangles"))?;
            self.reserve(points, size * 4)?;
            let numbers = attribute.read_f32s(points, size);
            attributes[name] = json!(self.add_accessor(root, &numbers, kind, size));
        }
        self.reserve(mesh.num_faces(), 12)?;
        let corners = mesh.faces().iter().flatten();
        let bytes: Vec<_> = corners.flat_map(|point| point.0.to_le_bytes()).collect();
        let accessor = json!({
            "componentType": 5125,
            "count": bytes.len() / 4,
            "type": "SCALAR",
        });
        let indices = self.add_view(root, bytes, accessor);
        Ok(json!({ "attributes": attributes, "indices": indices }))
    }

    /// Has attributes that are looked at be made of floating-point numbers.
    fn dequantize(&mut self, root: &mut Value, attributes: &mut Value) -> Result<(), String> {
        for (name, index) in attributes.as_object_mut().into_iter().flatten() {
            let size = match name.as_str() {
                "POSITION" => 3,
                name if name.starts_with("TEXCOORD_") => 2,
                _ => continue,
            };
            let Some(old) = index.as_u64() else { continue };
            let accessor = &root["accessors"][old as usize];
            if accessor["componentType"] == FLOAT || !accessor.is_object() {
                continue;
            }
            let new = match self.converted.get(&old) {
                Some(new) => *new,
                None => {
                    let accessor = accessor.clone();
                    let kind = if size == 3 { "VEC3" } else { "VEC2" };
                    let has_view = accessor["bufferView"].is_u64();
                    if accessor["type"] != kind || !has_view || accessor["sparse"].is_object() {
                        return Err(damaged("corners"));
                    }
                    self.reserve(number(&accessor["count"]), size * 4)?;
                    let numbers = self.read(root, &accessor, size)?;
                    let new = self.add_accessor(root, &numbers, kind, size);
                    self.converted.insert(old, new);
                    new
                }
            };
            *index = json!(new);
        }
        Ok(())
    }

    /// Reads whole numbers.
    fn read(&self, root: &Value, accessor: &Value, size: usize) -> Result<Vec<f32>, String> {
        let view = &root["bufferViews"][number(&accessor["bufferView"])];
        let bytes = self.bytes(view)?;
        let length = match accessor["componentType"].as_u64() {
            Some(5120 | 5121) => 1,
            Some(5122 | 5123) => 2,
            _ => return Err(damaged("corners")),
        };
        let stride = match number(&view["byteStride"]) {
            0 => length * size,
            stride => stride,
        };
        let kind = number(&accessor["componentType"]);
        let is_normalized = accessor["normalized"] == true;
        let start = number(&accessor["byteOffset"]);
        let mut numbers = Vec::new();
        for i in 0..number(&accessor["count"]) {
            for part in 0..size {
                let at = i.checked_mul(stride).and_then(|at| at.checked_add(start));
                let at = at.and_then(|at| at.checked_add(part * length));
                let bytes = at.and_then(|at| bytes.get(at..at + length));
                let bytes = bytes.ok_or("it is damaged: it has too little data")?;
                let (value, most) = match (kind, bytes) {
                    (5120, [a]) => (f32::from(*a as i8), 127.0),
                    (5121, [a]) => (f32::from(*a), 255.0),
                    (5122, [a, b]) => (f32::from(i16::from_le_bytes([*a, *b])), 32767.0),
                    (_, [a, b]) => (f32::from(u16::from_le_bytes([*a, *b])), 65535.0),
                    _ => unreachable!(),
                };
                numbers.push(match is_normalized {
                    true => (value / most).max(-1.0),
                    false => value,
                });
            }
        }
        Ok(numbers)
    }
}

/// Makes bytes of indices.
fn pack(indices: &[u32], stride: usize) -> Option<Vec<u8>> {
    match stride {
        4 => Some(indices.iter().flat_map(|i| i.to_le_bytes()).collect()),
        2 => {
            let indices = indices.iter();
            Some(indices.flat_map(|i| (*i as u16).to_le_bytes()).collect())
        }
        _ => None,
    }
}

/// Adds to a list, which need not be there. Returns where.
fn push(list: &mut Value, item: Value) -> usize {
    if !list.is_array() {
        *list = json!([]);
    }
    let list = list.as_array_mut().expect("it is one");
    list.push(item);
    list.len() - 1
}
