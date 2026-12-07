use serde_json::{Value, json};

use super::*;

/// A fixture with one mode.
struct Fixture {
    mapper: Mapper,
    channels: usize,
    values: AttributeValues,
}

impl Fixture {
    fn new(channels: Value) -> Self {
        Self::with(json!({}), channels)
    }

    /// Like `new`, with more in the definition.
    fn with(definition: Value, channels: Value) -> Self {
        Self::with_options(definition, channels, MapperOptions::default())
    }

    fn with_options(mut definition: Value, channels: Value, options: MapperOptions) -> Self {
        definition["name"] = "Test".into();
        definition["manufacturer"] = "Test".into();
        definition["shape"] = "other".into();
        definition["modes"] = json!({ "only": channels });
        let definition = FixtureDefinition::from_json(&definition.to_string()).unwrap();
        let channels = &definition.modes["only"];
        Self {
            mapper: Mapper::new(&definition, channels, options),
            channels: channels.len(),
            values: AttributeValues::default(),
        }
    }

    fn set(&mut self, attribute: Attribute, value: AttributeValue) -> &mut Self {
        self.values.set(attribute, value);
        self
    }

    fn dimmer(&mut self, value: f32) -> &mut Self {
        self.set(Attribute::Dimmer, AttributeValue::Scalar(value))
    }

    fn color(&mut self, rgb: [f32; 3]) -> &mut Self {
        self.set(Attribute::Color, AttributeValue::Color(Color::new(rgb)))
    }

    fn strobe(&mut self, strobe: Strobe) -> &mut Self {
        self.set(Attribute::Strobe, AttributeValue::Strobe(strobe))
    }

    fn slots(&self) -> Vec<u8> {
        let mut slots = vec![99; self.channels];
        self.mapper.map(&self.values, &mut slots);
        slots
    }
}

/// A channel for each attribute.
fn channels(attributes: &[&str]) -> Value {
    let channels = attributes.iter().enumerate();
    channels
        .map(|(i, attribute)| json!({ "name": format!("{i} {attribute}"), "attribute": attribute }))
        .collect()
}

fn shutter() -> Value {
    json!({ "name": "Shutter", "attribute": "strobe", "ranges": [
        { "range": [0, 9], "value": "closed" },
        { "range": [10, 19] },
        { "range": [20, 30], "value": "open" },
    ] })
}

#[test]
fn a_dimmer_has_8_or_16_bits() {
    let mut narrow = Fixture::new(channels(&["dimmer"]));
    let mut wide = Fixture::new(json!([
        { "name": "Dimmer", "attribute": "dimmer", "fine": "Fine" },
        { "name": "Other", "default": 7 },
        { "name": "Fine" },
    ]));
    assert_eq!(narrow.slots(), [0]);
    assert_eq!(wide.slots(), [0, 7, 0]);
    for (value, high, [coarse, fine]) in [
        (0.0, 0, [0, 0]),
        (0.001, 0, [0, 66]),
        (0.5, 128, [128, 0]),
        (1.0, 255, [255, 255]),
        (-1.0, 0, [0, 0]),
        (5.0, 255, [255, 255]),
    ] {
        assert_eq!(narrow.dimmer(value).slots(), [high], "{value}");
        assert_eq!(wide.dimmer(value).slots(), [coarse, 7, fine], "{value}");
    }
}

#[test]
fn the_default_is_used_until_something_is_set() {
    let mut fixture = Fixture::new(json!([
        { "name": "Dimmer", "attribute": "dimmer", "default": 50 },
        { "name": "Red", "attribute": "color.red", "default": 60 },
    ]));
    assert_eq!(fixture.slots(), [50, 60]);
    assert_eq!(fixture.dimmer(0.0).slots(), [0, 60]);
    assert_eq!(fixture.color([1.0, 0.0, 0.0]).slots(), [0, 255]);
}

#[test]
fn without_a_dimmer_the_emitters_are_dimmed() {
    let mut fixture = Fixture::new(channels(&["color.red", "color.green", "color.blue"]));
    // Dark until it is set, like any other.
    assert_eq!(fixture.slots(), [0, 0, 0]);
    assert_eq!(fixture.color([1.0, 0.5, 0.0]).slots(), [0, 0, 0]);
    assert_eq!(fixture.dimmer(1.0).slots(), [255, 128, 0]);
    assert_eq!(fixture.dimmer(0.5).slots(), [128, 64, 0]);

    let mut white = Fixture::new(channels(&["color.red", "color.green", "color.blue"]));
    assert_eq!(white.dimmer(1.0).slots(), [255, 255, 255]);

    // Not even by default.
    let default = Fixture::new(json!([{ "name": "Red", "attribute": "color.red", "default": 9 }]));
    assert_eq!(default.slots(), [0]);
}

#[test]
fn with_a_dimmer_the_emitters_are_not_dimmed() {
    let mut fixture = Fixture::new(channels(&["dimmer", "color.red"]));
    assert_eq!(fixture.slots(), [0, 255]);
    assert_eq!(fixture.dimmer(0.5).slots(), [128, 255]);
}

#[test]
fn without_either_the_shutter_is_opened_and_closed() {
    let mut fixture = Fixture::new(json!([shutter()]));
    assert_eq!(fixture.slots(), [4]);
    assert_eq!(fixture.dimmer(0.01).slots(), [25]);
    assert_eq!(fixture.strobe(Strobe::Closed).slots(), [4]);
    assert_eq!(fixture.strobe(Strobe::Open).slots(), [25]);
    assert_eq!(fixture.dimmer(0.0).slots(), [4]);
}

#[test]
fn a_shutter_is_open_if_something_else_dims() {
    let dimmer = json!({ "name": "Dimmer", "attribute": "dimmer" });
    let mut fixture = Fixture::new(json!([dimmer, shutter()]));
    assert_eq!(fixture.slots(), [0, 25]);
    assert_eq!(fixture.dimmer(1.0).slots(), [255, 25]);
    assert_eq!(fixture.strobe(Strobe::Closed).slots(), [255, 4]);

    // Without a range for it, it stays as it is.
    let mut fixture = Fixture::new(channels(&["dimmer", "strobe"]));
    assert_eq!(fixture.strobe(Strobe::Closed).slots(), [0, 0]);
}

/// The levels of emitters for a colour, as percentages.
#[track_caller]
fn assert_mix(fixture: &mut Fixture, rgb: [f32; 3], expected: &[u8]) {
    let slots = fixture.dimmer(1.0).color(rgb).slots();
    let percent = |slot: &u8| (f32::from(*slot) / 2.55).round() as u8;
    let found: Vec<_> = slots.iter().map(percent).collect();
    assert_eq!(found, expected, "{rgb:?}");
}

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const YELLOW: [f32; 3] = [1.0, 1.0, 0.0];
const PINK: [f32; 3] = [1.0, 0.4, 0.4];
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const GREY: [f32; 3] = [0.5, 0.5, 0.5];

#[test]
fn colours_are_mixed_from_the_emitters_there_are() {
    let rgb = ["color.red", "color.green", "color.blue"];
    let with = |more: &[&str]| Fixture::new(channels(&[&rgb[..], more].concat()));

    let mut f = with(&[]);
    assert_mix(&mut f, PINK, &[100, 40, 40]);
    assert_mix(&mut f, WHITE, &[100, 100, 100]);

    let mut f = with(&["color.white"]);
    assert_mix(&mut f, RED, &[100, 0, 0, 0]);
    assert_mix(&mut f, PINK, &[60, 0, 0, 40]);
    assert_mix(&mut f, WHITE, &[0, 0, 0, 100]);

    let mut f = with(&["color.amber"]);
    assert_mix(&mut f, RED, &[100, 0, 0, 0]);
    assert_mix(&mut f, YELLOW, &[0, 60, 0, 100]);
    assert_mix(&mut f, WHITE, &[0, 60, 100, 100]);

    let mut f = with(&["color.warmWhite"]);
    assert_mix(&mut f, WHITE, &[0, 52, 84, 100]);

    let mut f = with(&["color.lime"]);
    assert_mix(&mut f, YELLOW, &[40, 0, 0, 100]);

    // White comes before amber, and UV is not part of any colour.
    let mut f = with(&["color.white", "color.amber", "color.uv"]);
    assert_mix(&mut f, PINK, &[60, 0, 0, 40, 0, 0]);
    assert_mix(&mut f, YELLOW, &[0, 60, 0, 0, 100, 0]);
}

#[test]
fn emitters_can_be_set_explicitly() {
    let all = [
        "color.red",
        "color.green",
        "color.blue",
        "color.white",
        "color.uv",
    ];
    let mut fixture = Fixture::new(channels(&all));
    let mut color = Color::new(WHITE);
    color.emitters.set(EmitterKind::Uv, 1.0);
    color.emitters.set(EmitterKind::White, 0.0);
    fixture.set(Attribute::Color, AttributeValue::Color(color));
    assert_eq!(fixture.dimmer(1.0).slots(), [255, 255, 255, 0, 255]);
    assert_eq!(fixture.dimmer(0.5).slots(), [128, 128, 128, 0, 128]);
}

#[test]
fn white_can_be_added_or_left_out() {
    let all = channels(&["color.red", "color.green", "color.blue", "color.white"]);
    let with = |white| Fixture::with_options(json!({}), all.clone(), MapperOptions { white });
    let mut add = with(WhiteStrategy::Add);
    assert_mix(&mut add, PINK, &[100, 40, 40, 40]);
    let mut off = with(WhiteStrategy::Off);
    assert_mix(&mut off, PINK, &[100, 40, 40, 0]);
    // It makes no sense without other colours.
    let options = MapperOptions {
        white: WhiteStrategy::Off,
    };
    let mut white = Fixture::with_options(json!({}), channels(&["color.white"]), options);
    assert_mix(&mut white, GREY, &[50]);
}

#[test]
fn white_fixtures_show_how_bright_and_how_warm_a_colour_is() {
    let mut white = Fixture::new(channels(&["color.white"]));
    assert_mix(&mut white, GREY, &[50]);
    assert_mix(&mut white, RED, &[100]);

    let mut tunable = Fixture::new(channels(&["color.warmWhite", "color.coolWhite"]));
    let mut slots = |rgb| tunable.dimmer(1.0).color(rgb).slots();
    assert!(matches!(slots(WHITE)[..], [0..10, 255]));
    assert!(matches!(slots([1.0, 0.45, 0.15])[..], [255, 0..20]));
    assert!(matches!(slots([1.0, 0.7, 0.5])[..], [100..=255, 100..=255]));
}

/// Where a fixture's light is in the CIE 1931 diagram.
fn chromaticity(slots: &[u8], emitters: &[[f64; 2]]) -> [f64; 2] {
    let mut sum = [0.0; 2];
    let mut total = 0.0;
    for (slot, [x, y]) in slots.iter().zip(emitters) {
        let level = f64::from(*slot);
        sum = [sum[0] + level * x, sum[1] + level * y];
        total += level;
    }
    sum.map(|part| part / total)
}

#[test]
fn colours_are_exact_if_the_emitters_are_known() {
    let xy = [
        [0.69, 0.30],
        [0.17, 0.70],
        [0.14, 0.05],
        [0.31, 0.32],
        [0.57, 0.42],
    ];
    let names = ["red", "green", "blue", "white", "amber"];
    for count in [3, 4, 5] {
        let emitters: serde_json::Map<_, _> = names
            .iter()
            .zip(xy)
            .take(count)
            .map(|(name, xy)| (name.to_string(), json!({ "xy": xy })))
            .collect();
        let paths: Vec<_> = names[..count]
            .iter()
            .map(|n| format!("color.{n}"))
            .collect();
        let paths: Vec<_> = paths.iter().map(String::as_str).collect();
        let definition = json!({ "physical": { "emitters": emitters } });
        let mut fixture = Fixture::with(definition, channels(&paths));
        for (rgb, expected) in [
            // The corners of sRGB, and its white.
            (RED, [0.64, 0.33]),
            ([0.0, 0.0, 1.0], [0.15, 0.06]),
            (YELLOW, [0.419, 0.505]),
            (WHITE, [0.3127, 0.329]),
            (GREY, [0.3127, 0.329]),
        ] {
            let slots = fixture.dimmer(1.0).color(rgb).slots();
            let found = chromaticity(&slots, &xy);
            let close = found
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 0.015);
            assert!(close, "{rgb:?} on {count} is {slots:?} at {found:?}");
            // As bright as it can be.
            let most = if rgb == GREY { 128 } else { 255 };
            assert_eq!(slots.iter().max(), Some(&most), "{rgb:?}: {slots:?}");
        }
        assert_eq!(fixture.color([0.0; 3]).slots(), vec![0; count]);
    }
}

#[test]
fn a_stronger_emitter_is_used_less() {
    let with = |luminance| {
        let emitters = json!({
            "red": { "wavelength": 625, "luminance": 40 },
            "green": { "wavelength": 525, "luminance": luminance },
            "blue": { "wavelength": 460, "luminance": 15 },
        });
        let definition = json!({ "physical": { "emitters": emitters } });
        let rgb = channels(&["color.red", "color.green", "color.blue"]);
        Fixture::with(definition, rgb)
            .dimmer(1.0)
            .color(WHITE)
            .slots()
    };
    let ratio = |slots: Vec<u8>| f32::from(slots[1]) / f32::from(slots[0]);
    let (weak, strong) = (ratio(with(60)), ratio(with(120)));
    assert!((weak / strong - 2.0).abs() < 0.1, "{weak} {strong}");
}
