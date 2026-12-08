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
    let mut model = Model::load(&dir.path().join(file))?;
    // It is tested on its own.
    model.outline = Outline::default();
    Ok(model)
}

fn expected() -> Model {
    Model {
        positions: vec![[10.0, 0.0, 0.0], [12.0, 0.0, 0.0], [10.0, 2.0, 0.0]],
        indices: vec![0, 1, 2],
        parts: vec![ModelPart {
            indices: 3,
            joint: Joint::Base,
            surface: Surface::plain([1.0, 0.0, 0.0, 1.0]),
        }],
        ..Model::default()
    }
}

#[test]
fn gltf_can_be_binary_or_text() {
    let binary = glb(&triangle(NODES, ""), &data());
    assert_eq!(load("a.glb", &[("a.glb", &binary)]), Ok(expected()));

    let json = triangle(NODES, r#""uri": "the%20data.bin","#);
    let files = [("a.gltf", json.as_bytes()), ("the data.bin", &data())];
    let mut model = load("a.gltf", &files).unwrap();
    let file = model.files.pop().unwrap();
    assert_eq!(file.file_name().unwrap(), "the data.bin");
    assert_eq!(model, expected());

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
    let parts: Vec<_> = model
        .parts
        .iter()
        .map(|p| (p.indices, p.surface.color))
        .collect();
    assert_eq!(parts, [(6, [1.0, 0.0, 0.0, 0.5]), (3, GREY)]);

    // It can do without them.
    let model = load("a.obj", &[("a.obj", obj_bytes.as_bytes())]).unwrap();
    assert_eq!(
        model.parts,
        [ModelPart {
            indices: 9,
            joint: Joint::Base,
            surface: Surface::plain(GREY)
        }]
    );
}

/// An image of a single colour.
fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([10, 20, 30]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// A triangle with an image on it.
fn textured(image: &str, more: &str) -> String {
    let json = triangle(r#"[{ "mesh": 0 }]"#, "");
    let json = json.replace(r#""POSITION": 0"#, r#""POSITION": 0, "TEXCOORD_0": 2"#);
    let json = json.replace(
        r#""type": "SCALAR" }"#,
        r#""type": "SCALAR" }, { "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2" }"#,
    );
    let json = json.replace(
        r#""byteLength": 6 }"#,
        r#""byteLength": 6 }, { "buffer": 0, "byteOffset": 44, "byteLength": 24 }, { "buffer": 0, "byteOffset": 68, "byteLength": 4 }"#,
    );
    let json = json.replace(r#""byteLength": 42"#, r#""byteLength": 72"#);
    json.replace(
        r#""pbrMetallicRoughness": {"#,
        &format!(r#"{more} "pbrMetallicRoughness": {{ "baseColorTexture": {{ "index": 0 }},"#),
    )
    .replace(
        r#""scene": 0,"#,
        &format!(r#""scene": 0, "textures": [{{ "source": 0 }}], "images": [{image}],"#),
    )
}

fn textured_data() -> Vec<u8> {
    let uvs = [0.0f32, 0.25, 1.0, 0.25, 0.0, f32::NAN];
    let mut data = data();
    data.extend([0; 2]);
    data.extend(uvs.iter().flat_map(|n| n.to_le_bytes()));
    data.extend(b"nope");
    data
}

#[test]
fn gltf_can_have_images() {
    let file = |json: &str| glb(json, &textured_data());
    let json = textured(r#"{ "uri": "a%20b.png" }"#, r#""alphaMode": "MASK","#);
    let bytes = file(&json);
    let model = load("a.glb", &[("a.glb", &bytes), ("a b.png", &png(3, 2))]).unwrap();
    assert_eq!(model.warnings, [""; 0]);
    assert_eq!(model.files[0].file_name().unwrap(), "a b.png");
    assert_eq!(model.uvs, [[0.0, 0.25], [1.0, 0.25], [0.0, 0.0]]);
    let expected = Surface {
        color: [1.0, 0.0, 0.0, 1.0],
        image: Some(0),
        cutoff: 0.5,
    };
    assert_eq!(model.parts[0].surface, expected);
    let image = &model.images[0];
    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(image.pixels[..8], [10, 20, 30, 255, 10, 20, 30, 255]);

    // As text, and too large.
    let uri = BASE64.encode(png(4096, 1024));
    let json = textured(
        &format!(r#"{{ "uri": "data:image/png;base64,{uri}" }}"#),
        "",
    );
    let model = load("a.glb", &[("a.glb", &file(&json))]).unwrap();
    let image = &model.images[0];
    assert_eq!((image.width, image.height), (1024, 256));
    assert_eq!(model.parts[0].surface.cutoff, 0.0);

    // Moved, and only part of it.
    let moved = r#"{ "index": 0, "extensions": { "KHR_texture_transform": { "offset": [0.5, 0], "scale": [2, 4] } } }"#;
    let json = json.replace(
        r#""baseColorTexture": { "index": 0 }"#,
        &format!(r#""baseColorTexture": {moved}"#),
    );
    let model = load("a.glb", &[("a.glb", &file(&json))]).unwrap();
    assert_eq!(model.uvs[..2], [[0.5, 1.0], [2.5, 1.0]]);
}

#[test]
fn images_that_cannot_be_read_are_left_out() {
    // It says that it is enormous.
    let mut bomb = png(1, 1);
    bomb[16..24].copy_from_slice(&[0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff]);
    let cut = &png(100, 100)[..60];
    let cases: [(&str, &[u8], &str); 6] = [
        (
            r#"{ "uri": "lost.png" }"#,
            &[],
            "the image lost.png cannot be shown: there is no file lost.png",
        ),
        (
            r#"{ "uri": "../a.png" }"#,
            &[],
            "which is not in its folder",
        ),
        (
            r#"{ "uri": "a.png" }"#,
            b"GIF89a",
            "it is neither PNG nor JPEG",
        ),
        (
            r#"{ "uri": "a.png" }"#,
            &bomb,
            "the image a.png cannot be shown",
        ),
        (
            r#"{ "uri": "a.png" }"#,
            cut,
            "the image a.png cannot be shown",
        ),
        (
            r#"{ "bufferView": 3, "mimeType": "image/png", "name": "Wall" }"#,
            &[],
            "the image Wall cannot be shown: it is neither PNG nor JPEG",
        ),
    ];
    for (image, file, expected) in cases {
        let bytes = glb(&textured(image, ""), &textured_data());
        let mut files: Vec<(&str, &[u8])> = vec![("a.glb", &bytes)];
        if !file.is_empty() {
            files.push(("a.png", file));
        }
        let model = load("a.glb", &files).unwrap();
        assert!(model.warnings[0].contains(expected), "{:?}", model.warnings);
        assert_eq!(model.warnings.len(), 1);
        assert_eq!(model.parts[0].surface, Surface::plain(GREY));
        assert_eq!((model.images.len(), model.uvs.len()), (0, 0));
    }
}

#[test]
fn obj_files_can_have_images() {
    let obj = "mtllib a.mtl
v 0 0 0
v 1 0 0
v 1 1 0
vt 0 0
vt 1 0
vt 1 0.75
usemtl plain
f 1 2 3
usemtl wall
f 1/1 2/2 3/3
f 3/1 2/2 1/3
";
    let load = |map: &str| {
        let mtl = format!("newmtl plain\nKd 1 0 0\nnewmtl wall\nmap_Kd {map}\n");
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("maps")).unwrap();
        fs::write(folder.path().join("maps/my wall.png"), png(2, 2)).unwrap();
        fs::write(folder.path().join("wall.png"), png(4, 4)).unwrap();
        fs::write(folder.path().join("a.mtl"), mtl).unwrap();
        fs::write(folder.path().join("a.obj"), obj).unwrap();
        Model::load(&folder.path().join("a.obj")).unwrap()
    };
    let model = load("maps\\my wall.png");
    assert_eq!(model.warnings, [""; 0]);
    let parts: Vec<_> = model
        .parts
        .iter()
        .map(|p| (p.indices, p.surface.image))
        .collect();
    assert_eq!(parts, [(3, None), (6, Some(0))]);
    assert_eq!(model.parts[1].surface.color, [1.0; 4]);
    assert_eq!(model.uvs.len(), model.positions.len());
    let corner = |i: usize| {
        let index = model.indices[i] as usize;
        (model.positions[index], model.uvs[index])
    };
    assert_eq!(corner(5), ([1.0, 1.0, 0.0], [1.0, 0.25]));
    assert_eq!(corner(8), ([0.0, 0.0, 0.0], [1.0, 0.25]));
    assert_eq!(model.images[0].width, 2);
    assert_eq!(model.files.len(), 2);

    for map in [
        "-s 2 2 1 -clamp on wall.png",
        "C:\\Users\\me\\wall.png",
        "/home/me/wall.png",
    ] {
        let model = load(map);
        assert_eq!(model.warnings, [""; 0], "{map}");
        assert_eq!(model.images[0].width, 4);
    }
    let model = load("lost.png");
    assert_eq!(model.warnings.len(), 1);
    assert_eq!(
        model.parts[1].surface,
        Surface::plain(model.parts[1].surface.color)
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
        r#""scene": 0, "extensionsRequired": ["KHR_texture_basisu"],"#,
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
            "it needs KHR_texture_basisu, which is not supported",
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
    let surface = Surface::plain(GREY);
    let result = model.add(Joint::Base, corner(), &[], std::iter::repeat(0), surface);
    let error = result.unwrap_err();
    assert!(error.contains("more than 2 million triangles"), "{error}");
}

/// Models that were compressed with the tools that people use: glTF Transform,
/// gltfpack and the libraries of Draco and Meshopt. Each is a wavy cloth of 12
/// by 12 squares, at 1, 2, 3.
const COMPRESSED: [(&str, &[u8]); 6] = [
    ("draco.glb", include_bytes!("compressed/draco.glb")),
    (
        "draco-sequential.glb",
        include_bytes!("compressed/draco-sequential.glb"),
    ),
    ("gltfpack.glb", include_bytes!("compressed/gltfpack.glb")),
    ("meshopt.glb", include_bytes!("compressed/meshopt.glb")),
    (
        "meshopt-filtered.gltf",
        include_bytes!("compressed/meshopt-filtered.gltf"),
    ),
    ("quantized.glb", include_bytes!("compressed/quantized.glb")),
];

#[test]
fn gltf_can_be_compressed() {
    for (file, bytes) in COMPRESSED {
        let model = load(file, &[(file, bytes)]).unwrap_or_else(|error| panic!("{file}: {error}"));
        assert_eq!(model.warnings, [""; 0], "{file}");
        let cloth: Vec<_> = model
            .positions
            .iter()
            .map(|[x, y, z]| [x - 1.0, y - 2.0, z - 3.0])
            .collect();
        assert_eq!(model.uvs.len(), cloth.len(), "{file}");
        for ([x, y, z], [u, v]) in cloth.iter().zip(&model.uvs) {
            let height = (x * 6.0).sin() * (z * 4.0).cos() / 4.0;
            assert!((y - height).abs() < 0.002, "{file}: {x} {y} {z}");
            assert!((u - x).abs() < 0.002 && (v - z).abs() < 0.002, "{file}");
        }
        let (triangles, _) = model.indices.as_chunks::<3>();
        assert_eq!(triangles.len(), 12 * 12 * 2, "{file}");
        let area = |triangle: &[u32; 3]| {
            let [a, b, c] = triangle.map(|corner| cloth[corner as usize]);
            ((c[0] - a[0]) * (b[2] - a[2]) - (b[0] - a[0]) * (c[2] - a[2])) / 2.0
        };
        // They all face up, and there are no gaps.
        for area in triangles.iter().map(area) {
            assert!((area - 1.0 / 288.0).abs() < 0.0002, "{file}: {area}");
        }
    }
}

#[test]
fn damage_to_compressed_models_is_survived() {
    for (file, good) in COMPRESSED {
        for at in (0..good.len()).step_by(3) {
            let mut bad = good.to_vec();
            bad[at] ^= 1 << (at % 8);
            let _ = load(file, &[(file, &bad)]);
            bad[at] = 255;
            let _ = load(file, &[(file, &bad)]);
        }
        for length in (0..good.len()).step_by(31) {
            let _ = load(file, &[(file, &good[..length])]);
        }
    }
}

#[test]
fn compressed_models_cannot_claim_to_be_huge() {
    let (file, good) = COMPRESSED[4];
    let good = String::from_utf8(good.to_vec()).unwrap();
    for count in ["5999999", "6000001", "99999999999", "18446744073709551615"] {
        let bad = good.replace(
            r#""count":169,"mode""#,
            &format!(r#""count":{count},"mode""#),
        );
        assert_ne!(bad, good);
        let error = load(file, &[(file, bad.as_bytes())]).unwrap_err();
        let expected = ["it is too large", "it is damaged: its data cannot be"];
        assert!(expected.iter().any(|e| error.starts_with(e)), "{error}");
    }
}

/// Many squares next to each other, in two triangles each.
fn field(across: u32) -> Model {
    let place = |i: u32| i as f32 / across as f32;
    let side = across + 1;
    let corners = (0..side).flat_map(|z| (0..side).map(move |x| [place(x), 0.0, place(z)]));
    let indices = (0..across).flat_map(|z| {
        (0..across).flat_map(move |x| {
            let i = z * side + x;
            [i, i + side, i + 1, i + 1, i + side, i + side + 1]
        })
    });
    let mut model = Model::default();
    model
        .add(Joint::Base, corners, &[], indices, Surface::plain(GREY))
        .unwrap();
    model
}

fn area(model: &Model) -> f32 {
    let (triangles, _) = model.outline.indices.as_chunks::<3>();
    let area = |triangle: &[u32; 3]| {
        let [a, b, c] = triangle.map(|i| model.positions[i as usize]);
        ((c[0] - a[0]) * (b[2] - a[2]) - (b[0] - a[0]) * (c[2] - a[2])) / 2.0
    };
    triangles.iter().map(area).sum()
}

#[test]
fn shadows_are_those_of_simple_models() {
    let mut model = field(8);
    model.outline = outline::outline(&model, 128);
    assert_eq!(model.outline.slack, 0.0);
    let mut sorted = model.outline.indices.clone();
    let mut all = model.indices.clone();
    sorted.sort_unstable();
    all.sort_unstable();
    assert_eq!(sorted, all);

    let mut model = field(100);
    model.outline = outline::outline(&model, 1000);
    assert!(model.outline.indices.len() <= 3000);
    assert!(model.outline.slack > 0.0 && model.outline.slack < 0.2);
    // There are no holes.
    assert!((area(&model) - 1.0).abs() < 0.1, "{}", area(&model));
    // Those that follow each other are mostly near each other.
    let (groups, _) = model.outline.indices.as_chunks::<96>();
    let width = |group: &[u32; 96]| {
        let x = group.map(|i| model.positions[i as usize][0]);
        x.iter().fold(0.0, |a: f32, b| a.max(*b)) - x.iter().fold(1.0, |a: f32, b| a.min(*b))
    };
    let average = groups.iter().map(width).sum::<f32>() / groups.len() as f32;
    assert!(average < 0.6, "{average}");
}

#[test]
fn what_can_be_seen_through_casts_no_shadows() {
    let mut model = field(2);
    for surface in [
        Surface {
            color: [1.0, 1.0, 1.0, 0.5],
            ..Surface::plain(GREY)
        },
        Surface {
            cutoff: 0.5,
            ..Surface::plain(GREY)
        },
    ] {
        model.parts[0].surface = surface;
        assert_eq!(outline::outline(&model, 128), Outline::default());
    }
}

#[test]
fn strange_models_can_have_shadows() {
    for size in [0.0, 1e-38, f32::MAX] {
        let mut model = field(10);
        for place in model.positions.iter_mut().flatten() {
            *place = (*place - 0.5) * 2.0 * size;
        }
        assert!(outline::outline(&model, 20).indices.len() <= 60);
    }
}

#[test]
fn the_models_of_fixtures_say_what_turns() {
    let mut body = Body::default();
    let triangle = |x: f32| {
        let mut model = Model::default();
        let corners = [[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x, 1.0, 0.0]];
        model.add_plain(corners.into_iter(), 0..3);
        model
    };
    for (joint, x) in Joint::ALL.into_iter().zip([1.0, 2.0, 3.0]) {
        body.add(joint, &triangle(x), |position| position).unwrap();
    }
    body.lens = Some((Joint::Head, [1.0, 2.0, 3.0], 0.25));
    let model = load("a.glb", &[("a.glb", &body.write().unwrap())]).unwrap();
    let parts: Vec<_> = model.parts.iter().map(|p| (p.joint, p.indices)).collect();
    assert_eq!(parts, Joint::ALL.map(|joint| (joint, 3)));
    let first = |i: usize| model.positions[model.indices[i * 3] as usize][0];
    assert_eq!([0, 1, 2].map(first), [1.0, 2.0, 3.0]);
    let lens = Lens {
        joint: Joint::Head,
        position: [1.0, 2.0, 3.0],
        width: 0.25,
    };
    assert_eq!(model.lens, Some(lens));
}

#[test]
fn the_models_of_fixtures_are_simple() {
    let mut model = Model::default();
    for part in 0..2 {
        let corner = |i: u32| [(i % 200) as f32, (i / 200) as f32, part as f32];
        let corners = (0..60_000).map(corner);
        let triangles = (0..59_000).flat_map(|i| [i, i + 1, i + 200]);
        let surface = Surface {
            image: Some(0),
            ..Surface::plain([1.0; 4])
        };
        let joint = Joint::ALL[part];
        model.add(joint, corners, &[], triangles, surface).unwrap();
    }
    let simple = model.for_fixture();
    let count = simple.indices.len() / 3;
    assert!((100..=3000).contains(&count), "{count}");
    assert!(simple.positions.len() <= count * 3);
    assert_eq!(simple.parts.len(), 2);
    assert!(
        simple
            .parts
            .iter()
            .all(|p| p.surface == Surface::plain(GREY))
    );
    assert!(simple.images.is_empty() && simple.uvs.is_empty());
    let total: u32 = simple.parts.iter().map(|part| part.indices).sum();
    assert_eq!(total as usize, simple.indices.len());
    assert!(
        simple
            .indices
            .iter()
            .all(|i| (*i as usize) < simple.positions.len())
    );
}
