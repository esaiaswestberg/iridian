use std::fs;

use super::*;
use crate::{model::Model, zip::zip};

const HEAD: &str = include_str!("head.xml");

/// A chunk of a 3DS file.
fn chunk(id: u16, content: &[u8]) -> Vec<u8> {
    let length = content.len() as u32 + 6;
    [&id.to_le_bytes()[..], &length.to_le_bytes(), content].concat()
}

/// A box in millimetres, half of which is red.
fn three_ds() -> Vec<u8> {
    let corners = (0..8).flat_map(|corner| {
        [0, 1, 2].map(|i| {
            if corner >> i & 1 == 1 {
                100.0f32
            } else {
                -100.0
            }
        })
    });
    let corners: Vec<u8> = corners.flat_map(f32::to_le_bytes).collect();
    let corners = [&8u16.to_le_bytes()[..], &corners].concat();
    let sides: [[u16; 3]; 4] = [[0, 2, 3], [4, 5, 7], [0, 1, 5], [2, 6, 7]];
    let faces = sides.iter().flat_map(|[a, b, c]| [*a, *b, *c, 7]);
    let faces: Vec<u8> = faces.flat_map(u16::to_le_bytes).collect();
    let red = [b"Paint\0", &[2, 0, 1, 0, 2, 0][..]].concat();
    let faces = [&4u16.to_le_bytes()[..], &faces, &chunk(0x4130, &red)].concat();
    let mesh = [chunk(0x4110, &corners), chunk(0x4120, &faces)].concat();
    let object = [b"Box\0", &chunk(0x4100, &mesh)[..]].concat();
    let color = chunk(0xa020, &chunk(0x0011, &[255, 0, 0]));
    let material = [chunk(0xa000, b"Paint\0"), color].concat();
    let editor = [chunk(0xafff, &material), chunk(0x4000, &object)].concat();
    chunk(0x4d4d, &chunk(0x3d3d, &editor))
}

fn head() -> Vec<u8> {
    zip(&[
        ("description.xml", HEAD.as_bytes()),
        ("models/3ds/head.3DS", &three_ds()),
    ])
}

#[test]
fn a_moving_head_is_converted() {
    let import = convert(&head()).unwrap();
    assert_eq!(import.path(), "fixtures/gdtf/acme/moving-spot-300.ts");
    insta::assert_snapshot!(import.code().unwrap());
}

#[test]
fn models_start_from_where_the_axes_cross() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.glb");
    fs::write(&path, convert(&head()).unwrap().model.unwrap()).unwrap();
    let model = Model::load(&path).unwrap();
    let least = |i: usize| {
        model
            .positions
            .iter()
            .map(|p| p[i])
            .fold(f32::MAX, f32::min)
    };
    let greatest = |i: usize| {
        model
            .positions
            .iter()
            .map(|p| p[i])
            .fold(f32::MIN, f32::max)
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} instead of {b}");
    // It is clamped 30 cm above its axes. The lowest parts are boxes instead of the models that are missing.
    near(greatest(1), 0.3);
    near(least(1), -0.23);
    // The yoke is the widest part.
    near(least(0), -0.2);
    near(greatest(0), 0.2);
    let colors: Vec<_> = model.parts.iter().map(|p| p.surface.color).collect();
    assert!(colors.contains(&[1.0, 0.0, 0.0, 1.0]), "{colors:?}");

    let bytes = fs::read(&path).unwrap();
    let json = String::from_utf8_lossy(&bytes);
    for name in ["base", "yoke", "head", "lens"] {
        assert!(json.contains(&format!(r#""name":"{name}""#)), "{name}");
    }
}

#[test]
fn detailed_models_are_simplified() {
    let mut body = crate::model::Body::default();
    let mut model = Model::default();
    let across = 200;
    let positions = (0..across * across).map(|i| [(i % across) as f32, (i / across) as f32, 0.0]);
    let squares = (0..across * (across - 1)).filter(|i| i % across != across - 1);
    let indices = squares.flat_map(|i| [i, i + 1, i + across]);
    model.add_plain(positions, indices);
    body.add(crate::model::Joint::Base, &model, |p| p).unwrap();
    let file = body.write().unwrap();
    assert!(file.len() < 150_000, "{}", file.len());
}

#[test]
fn bad_files_are_refused() {
    let error = |files: &[(&str, &[u8])]| convert(&zip(files)).unwrap_err().to_string();
    assert!(error(&[]).contains("no description.xml"));
    assert!(error(&[("description.xml", b"<GDTF/>")]).contains("no fixture"));
    let entity = br#"<!DOCTYPE x [<!ENTITY a "b">]><GDTF/>"#;
    assert!(error(&[("description.xml", entity)]).contains("not allowed"));
    assert!(error(&[("description.xml", b"<GDTF><FixtureType/></GDTF>")]).contains("modes"));
    // Parts that contain themselves.
    let xml = br#"<GDTF><FixtureType Name="x" Manufacturer="y"><Geometries>
        <Geometry Name="A">
            <GeometryReference Name="1" Geometry="A"/><GeometryReference Name="2" Geometry="A"/>
        </Geometry></Geometries>
        <DMXModes><DMXMode Name="m" Geometry="A"><DMXChannels><DMXChannel Offset="1" Geometry="A">
        <LogicalChannel Attribute="Dimmer"/></DMXChannel></DMXChannels></DMXMode></DMXModes>
        </FixtureType></GDTF>"#;
    convert(&zip(&[("description.xml", xml)])).unwrap();
}

#[test]
fn any_damage_to_models_is_survived() {
    let bytes = three_ds();
    assert!(Model::decode(&bytes, "3ds").is_ok());
    for at in 0..bytes.len() {
        let _ = Model::decode(&bytes[..at], "3ds");
        for value in [0, 1, 0x7f, 0xff] {
            let mut bytes = bytes.clone();
            bytes[at] = value;
            let _ = Model::decode(&bytes, "3ds");
        }
    }
}
