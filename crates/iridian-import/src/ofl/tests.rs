use iridian_fixtures::{AttributePath, CellLayout, RangeValue};

use super::*;

const ORIGIN: Origin = Origin {
    manufacturer: "Acme",
    keys: Some(("acme", "spot")),
};

fn import(json: &str) -> Import {
    convert(json, Some(ORIGIN)).unwrap()
}

/// With one mode that has all the channels.
fn with(channels: &str, more: &str) -> Import {
    let value: Value = serde_json::from_str(&format!("{{ {channels} }}")).unwrap();
    let mut keys = Vec::new();
    for (key, channel) in value.as_object().unwrap() {
        keys.push(key.clone());
        if let Some(Value::Array(aliases)) = channel.get("fineChannelAliases") {
            keys.extend(
                aliases
                    .iter()
                    .map(|alias| alias.as_str().unwrap().to_owned()),
            );
        }
    }
    let keys = serde_json::to_string(&keys).unwrap();
    import(&format!(
        r#"{{ "name": "Spot", "availableChannels": {{ {channels} }},
            "modes": [{{ "name": "m", "channels": {keys} }}] {more} }}"#
    ))
}

fn channels(import: &Import) -> &[ChannelSpec] {
    &import.definition.modes["m"]
}

#[test]
fn a_moving_head_is_converted() {
    let head = import(include_str!("head.json"));
    assert_eq!(head.path(), "fixtures/ofl/acme/moving-spot-100.ts");
    insta::assert_snapshot!(head.code().unwrap());
}

#[test]
fn a_bar_with_pixels_is_converted() {
    let bar = import(include_str!("bar.json"));
    insta::assert_snapshot!(bar.code().unwrap());
}

#[test]
fn sixteen_bits_become_eight() {
    let spot = with(
        r#""Pan": { "fineChannelAliases": ["Pan fine", "Pan finer"], "defaultValue": 8388608,
            "capability": { "type": "Pan", "angleStart": "540deg", "angleEnd": "0deg" } },
        "Iris": { "fineChannelAliases": ["Iris fine"], "capabilities": [
            { "dmxRange": [0, 33791], "type": "Iris", "openPercentStart": "open", "openPercentEnd": "4%" },
            { "dmxRange": [33792, 65535], "type": "Iris", "openPercent": "4%" }
        ] }"#,
        "",
    );
    let [pan, pan_fine, pan_finer, iris, _] = channels(&spot) else {
        panic!("{spot:?}")
    };
    assert_eq!(pan.fine.as_ref(), Some(&pan_fine.name));
    assert_eq!((pan.default, pan_finer.attribute), (None, None));
    assert_eq!(iris.attribute, Some(AttributePath::Iris));
    let ranges: Vec<_> = iris
        .ranges
        .iter()
        .map(|r| (r.range, r.value.clone()))
        .collect();
    assert_eq!(ranges[0], ([0, 131], Some(RangeValue::Span([1.0, 0.04]))));
    assert_eq!(ranges[1], ([132, 255], Some(RangeValue::Number(0.04))));
    let notes = spot.notes.join("\n");
    assert!(notes.contains("Pan: turns the other way"), "{notes}");
    assert!(notes.contains("only 16 bits"), "{notes}");
}

#[test]
fn what_channels_do_can_depend_on_others() {
    let spot = with(
        r#""Programs": { "defaultValue": 0, "capabilities": [
            { "dmxRange": [0, 99], "type": "NoFunction", "switchChannels": { "Two": "Zoom", "Three": "A" } },
            { "dmxRange": [100, 255], "type": "Effect", "effectName": "Chase", "switchChannels": { "Two": "Speed", "Three": "A" } }
        ] },
        "Zoom": { "capability": { "type": "Zoom", "angleStart": "10deg", "angleEnd": "40deg" } },
        "A": { "capability": { "type": "Intensity" } },
        "Speed": { "capability": { "type": "EffectSpeed", "speedStart": "slow", "speedEnd": "fast" } }"#,
        "",
    );
    assert_eq!(spot.definition.modes["m"].len(), 4);
    let json = r#"{ "name": "x", "availableChannels": { "T": { "capabilities": [
            { "dmxRange": [0, 99], "type": "NoFunction", "switchChannels": { "S": "Z" } },
            { "dmxRange": [100, 255], "type": "Effect", "effectName": "Chase", "switchChannels": { "S": "P" } } ] },
        "Z": { "capability": { "type": "Zoom", "angleStart": "10deg", "angleEnd": "40deg" } },
        "P": { "capability": { "type": "EffectSpeed" } } },
        "modes": [{ "name": "m", "channels": ["T", "S"] }] }"#;
    let switching = import(json);
    let [trigger, switched] = channels(&switching) else {
        panic!("{switching:?}")
    };
    assert_eq!(trigger.attribute, None);
    assert_eq!(switched.name, "S");
    assert_eq!(switched.attribute, Some(AttributePath::Zoom));
    assert!(switching.notes[0].contains("as long as T is not changed"));
    // It goes in circles.
    let circle = json.replace(r#""S": "Z""#, r#""S": "S""#);
    assert_eq!(channels(&import(&circle))[1].attribute, None);
}

#[test]
fn colours_come_from_presets_only_if_there_is_nothing_better() {
    let presets = r##""Macros": { "capabilities": [
        { "dmxRange": [0, 9], "type": "NoFunction" },
        { "dmxRange": [10, 19], "type": "ColorPreset", "comment": "Red", "colors": ["#ff0000"] },
        { "dmxRange": [20, 29], "type": "ColorPreset", "comment": "Lime", "colors": ["#0f0"] },
        { "dmxRange": [30, 39], "type": "ColorPreset", "comment": "Both", "colors": ["#ff0000", "#00ff00"] },
        { "dmxRange": [40, 255], "type": "ColorPreset", "comment": "Blue", "colors": ["#0000ff"] }
    ] }"##;
    let wheel = with(presets, "");
    let channel = &channels(&wheel)[0];
    assert_eq!(channel.wheel.as_deref(), Some("Macros"));
    assert_eq!(wheel.definition.wheels["Macros"].len(), 4);
    assert!(wheel.notes[0].contains("Both"), "{:?}", wheel.notes);

    let red = r#""Red": { "capability": { "type": "ColorIntensity", "color": "Red" } }"#;
    let mixed = with(&format!("{red}, {presets}"), "");
    let channel = &channels(&mixed)[1];
    assert_eq!((channel.attribute, &channel.wheel), (None, &None));
    assert_eq!(channel.ranges.len(), 4);
    assert!(mixed.definition.wheels.is_empty());
}

#[test]
fn only_wheels_with_gobos_are_gobos() {
    let json = r#"{ "name": "Spot", "wheels": {
            "Colors": { "slots": [{ "type": "Open" }, { "type": "Color", "name": "Congo" }] },
            "Animation": { "slots": [{ "type": "Open" }, { "type": "AnimationGoboStart" }, { "type": "AnimationGoboEnd" }] },
            "Gobos": { "slots": [{ "type": "Open" }, { "type": "Gobo", "name": "Dots" }] } },
        "availableChannels": { "Colors": CHANNEL, "Animation": CHANNEL, "Gobos": CHANNEL },
        "modes": [{ "name": "m", "channels": ["Colors", "Animation", "Gobos"] }] }"#;
    let channel = r#"{ "capabilities": [
        { "dmxRange": [0, 99], "type": "WheelSlot", "slotNumber": 1 },
        { "dmxRange": [100, 255], "type": "WheelSlot", "slotNumber": 2 } ] }"#;
    let spot = import(&json.replace("CHANNEL", channel));
    let attributes: Vec<_> = channels(&spot).iter().map(|c| c.attribute).collect();
    // The file doesn't say what Congo looks like.
    assert_eq!(attributes, [None, None, Some(AttributePath::Gobo)]);
}

#[test]
fn groups_of_pixels_are_cells_too() {
    let json = r#"{ "name": "Bar",
        "physical": { "dimensions": [400, 50, 50] },
        "matrix": { "pixelCount": [4, 1, 1], "pixelGroups": { "L": ["1", "2"], "R": { "x": [">=3"] }, "Master": "all" } },
        "templateChannels": { "Dim $pixelKey": { "capability": { "type": "Intensity" } } },
        "modes": [
            { "name": "m", "channels": ["Dim Master", "Dim R", "Dim L"] },
            { "name": "4", "channels": [{ "insert": "matrixChannels", "repeatFor": "eachPixelABC", "channelOrder": "perPixel", "templateChannels": ["Dim $pixelKey", null] }] }
        ] }"#;
    let bar = import(json);
    let cells: Vec<_> = channels(&bar).iter().map(|channel| channel.cell).collect();
    assert_eq!(cells, [None, Some(4), Some(5)]);
    let Some(CellLayout::Positions { positions }) = &bar.definition.cells else {
        panic!("{:?}", bar.definition.cells)
    };
    assert_eq!(positions[0], [-0.15, 0.0, 0.0]);
    assert_eq!(positions[4..], [[0.1, 0.0, 0.0], [-0.1, 0.0, 0.0]]);
    let pixels = &bar.definition.modes["4"];
    assert_eq!(pixels.len(), 8);
    assert_eq!((pixels[2].cell, &*pixels[3].name), (Some(1), "Unused 4"));
}

#[test]
fn bad_files_are_refused() {
    let mode = r#""modes": [{ "name": "m", "channels": ["A"] }]"#;
    for json in [
        String::new(),
        "[]".into(),
        "{}".into(),
        r#"{ "name": "x" }"#.into(),
        r#"{ "name": "x", "modes": [{ "name": "m", "channels": [] }] }"#.into(),
        format!(r#"{{ "name": 1, {mode} }}"#),
        format!(
            r#"{{ "name": "x", "matrix": {{ "pixelCount": [1000000, 1000000, 1] }}, {mode} }}"#
        ),
        format!(
            r#"{{ "name": "x", "availableChannels": {}1{}, {mode} }}"#,
            "[".repeat(1000),
            "]".repeat(1000)
        ),
        r#"{ "name": "x", "redirectTo": "acme/y" }"#.into(),
    ] {
        let error = convert(&json, None).unwrap_err().to_string();
        assert!(!error.is_empty() && error.len() < 300, "{error}");
    }
    // This is not much of a fixture, but it has a channel.
    let import = convert(&format!(r#"{{ "name": "x", {mode} }}"#), None).unwrap();
    assert_eq!(import.path(), "fixtures/ofl/unknown/x.ts");
    assert_eq!(import.notes[0], "A: what it does, as that is missing");
}

#[test]
fn modes_that_are_too_large_are_left_out() {
    let json = r#"{ "name": "Wall", "matrix": { "pixelCount": [32, 32, 1] },
        "templateChannels": { "$pixelKey": { "capability": { "type": "Intensity" } } },
        "availableChannels": { "A": { "capability": { "type": "Intensity" } } },
        "modes": [
            { "name": "m", "channels": ["A"] },
            { "name": "all", "channels": [{ "insert": "matrixChannels", "repeatFor": "eachPixelXYZ", "channelOrder": "perPixel", "templateChannels": ["$pixelKey", "$pixelKey"] }] }
        ] }"#;
    let wall = import(json);
    assert_eq!(wall.definition.modes.len(), 1);
    let note = "The mode 'all', as it has more than 512 channels";
    assert!(wall.notes.iter().any(|other| other == note));
}
