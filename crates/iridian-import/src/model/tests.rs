use std::{fs, path::PathBuf};

use super::*;

/// A triangle that is moved and scaled, in red. `nodes` can be replaced.
fn triangle(nodes: &str, buffer: &str) -> String {
    format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "scene": 0,
  "scenes": [{{ "nodes": [0] }}],
  "nodes": {nodes},
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1, "material": 0 }}] }}],
  "materials": [{{ "pbrMetallicRoughness": {{ "baseColorFactor": [1, 0, 0, 1] }} }}],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0] }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
  ],
  "bufferViews": [
    {{ "buffer": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
  ],
  "buffers": [{{ {buffer} "byteLength": 42 }}]
}}"#
    )
}

const NODES: &str = r#"[
    { "translation": [10, 0, 0], "children": [1] },
    { "scale": [2, 2, 2], "mesh": 0 }
]"#;

fn data() -> Vec<u8> {
    let positions = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let indices = [0u16, 1, 2];
    let positions = positions.iter().flat_map(|n| n.to_le_bytes());
    positions
        .chain(indices.iter().flat_map(|n| n.to_le_bytes()))
        .collect()
}

fn glb(json: &str, data: &[u8]) -> Vec<u8> {
    let chunk = |kind: &[u8], bytes: &[u8], fill: u8| {
        let mut bytes = bytes.to_vec();
        bytes.resize(bytes.len().next_multiple_of(4), fill);
        let length = (bytes.len() as u32).to_le_bytes();
        [&length[..], kind, &bytes].concat()
    };
    let chunks = [
        chunk(b"JSON", json.as_bytes(), b' '),
        chunk(b"BIN\0", data, 0),
    ]
    .concat();
    let length = (12 + chunks.len() as u32).to_le_bytes();
    [b"glTF", &2u32.to_le_bytes()[..], &length, &chunks].concat()
}

fn load(file: &str, files: &[(&str, &[u8])]) -> Result<Model, String> {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        fs::write(dir.path().join(name), bytes).unwrap();
    }
    Model::load(&dir.path().join(file))
}

fn expected() -> Model {
    Model {
        positions: vec![[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [10.0, 2.0, 0.0]],
        indices: vec![0, 1, 2],
        parts: vec![ModelPart {
            indices: 3,
            color: [1.0, 0.0, 0.0, 1.0],
        }],
    }
}

#[test]
fn gltf_can_be_binary_or_text() {
    let binary = glb(&triangle(NODES, ""), &data());
    assert_eq!(load("a.glb", &[("a.glb", &binary)]), Ok(expected()));

    let json = triangle(NODES, r#""uri": "the%20data.bin","#);
    let files = [("a.gltf", json.as_bytes()), ("the data.bin", &data())];
    assert_eq!(load("a.gltf", &files), Ok(expected()));

    let uri = BASE64.encode(data());
    let json = triangle(
        NODES,
        &format!(r#""uri": "data:application/octet-stream;base64,{uri}","#),
    );
    assert_eq!(
        load("a.GLTF", &[("a.GLTF", json.as_bytes())]),
        Ok(expected())
    );
}

use base64::{Engine, prelude::BASE64_STANDARD as BASE64};

#[test]
fn obj_files_have_the_colors_of_their_materials() {
    let obj = "mtllib a.mtl
v 0 0 0
v 1 0 0
v 1 1 0
v 0 1 0
usemtl red
f 1 2 3 4
usemtl unknown
f 1/1/1 2/1/1 4/1/1
";
    let obj_bytes = format!("vt 0 0\nvn 0 0 1\n{obj}");
    let mtl: &[u8] = b"newmtl red\nKd 1 0 0\nd 0.5\n";
    let model = load("a.obj", &[("a.obj", obj_bytes.as_bytes()), ("a.mtl", mtl)]).unwrap();
    assert_eq!(model.indices.len(), 9);
    let parts: Vec<_> = model.parts.iter().map(|p| (p.indices, p.color)).collect();
    assert_eq!(parts, [(6, [1.0, 0.0, 0.0, 0.5]), (3, GREY)]);

    // It can do without them.
    let model = load("a.obj", &[("a.obj", obj_bytes.as_bytes())]).unwrap();
    assert_eq!(
        model.parts,
        [ModelPart {
            indices: 9,
            color: GREY
        }]
    );
}

#[test]
fn bad_models_are_explained() {
    let good = triangle(NODES, "");
    let circle = triangle(r#"[{ "children": [1] }, { "children": [0] }]"#, "");
    let count = good.replace(
        r#""count": 3, "type": "VEC3""#,
        r#""count": 4000000000, "type": "VEC3""#,
    );
    let wrong = good.replace(r#""byteOffset": 36, "#, r#""byteOffset": 4000000, "#);
    let compressed = good.replace(
        r#""scene": 0,"#,
        r#""scene": 0, "extensionsRequired": ["KHR_draco_mesh_compression"],"#,
    );
    let elsewhere = triangle(NODES, r#""uri": "../../etc/passwd","#);
    let online = triangle(NODES, r#""uri": "https://example.com/a.bin","#);
    let lost = triangle(NODES, r#""uri": "lost.bin","#);
    let mut indices = data();
    indices[36] = 9;
    let mut nowhere = data();
    nowhere[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let cases: [(&str, Vec<u8>, &str); 15] = [
        ("a.fbx", vec![], "it is not a .glb, .gltf or .obj file"),
        ("a.glb", vec![], "it is not valid glTF"),
        ("a.gltf", b"{".to_vec(), "it is not valid glTF"),
        ("a.obj", b"hello".to_vec(), "there is nothing in it to see"),
        ("a.obj", b"v a b c".to_vec(), "it is not a valid OBJ file"),
        ("a.obj", b"f 1 2 3".to_vec(), "it is"),
        (
            "a.glb",
            glb(&circle, &data()),
            "too many parts within parts",
        ),
        ("a.glb", glb(&count, &data()), "it"),
        ("a.glb", glb(&wrong, &data()), "it"),
        ("a.glb", glb(&good, &data()[..20]), "it is incomplete"),
        (
            "a.glb",
            glb(&good, &indices),
            "it has triangles without corners",
        ),
        (
            "a.glb",
            glb(&good, &nowhere),
            "it has corners that are nowhere",
        ),
        (
            "a.glb",
            glb(&compressed, &data()),
            "it needs KHR_draco_mesh_compression, which is not supported",
        ),
        ("a.gltf", elsewhere.into(), "which is not in its folder"),
        ("a.gltf", online.into(), "which is not in its folder"),
    ];
    for (file, bytes, expected) in cases {
        let error = load(file, &[(file, &bytes)]).expect_err(expected);
        assert!(error.contains(expected), "{file}: {error}");
    }
    let error = load("a.gltf", &[("a.gltf", lost.as_bytes())]).unwrap_err();
    assert_eq!(error, "there is no file lost.bin");
    assert_eq!(load("a.glb", &[]).unwrap_err(), "there is no file a.glb");
    let dir = tempfile::tempdir().unwrap();
    let folder: PathBuf = dir.path().join("a.glb");
    fs::create_dir(&folder).unwrap();
    assert_eq!(Model::load(&folder).unwrap_err(), "a.glb is not a file");
}

#[test]
fn any_damage_is_survived() {
    let good = glb(&triangle(NODES, ""), &data());
    for at in 0..good.len() {
        for value in [0, b'9', 255] {
            let mut bad = good.clone();
            bad[at] = value;
            let _ = load("a.glb", &[("a.glb", &bad)]);
        }
        let _ = load("a.glb", &[("a.glb", &good[..at])]);
    }
}

#[test]
fn huge_models_are_refused() {
    let mut model = Model::default();
    let corner = || std::iter::repeat_n([0.0; 3], 3);
    let error = model.add(corner(), std::iter::repeat(0), GREY).unwrap_err();
    assert!(error.contains("more than 2 million triangles"), "{error}");
}
