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
            mapper: Mapper::new(&definition, channels, options, None),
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
    let with = |white| {
        Fixture::with_options(
            json!({}),
            all.clone(),
            MapperOptions {
                white,
                ..Default::default()
            },
        )
    };
    let mut add = with(WhiteStrategy::Add);
    assert_mix(&mut add, PINK, &[100, 40, 40, 40]);
    let mut off = with(WhiteStrategy::Off);
    assert_mix(&mut off, PINK, &[100, 40, 40, 0]);
    // It makes no sense without other colours.
    let options = MapperOptions {
        white: WhiteStrategy::Off,
        ..Default::default()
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

#[test]
fn cmy_takes_away_what_is_not_in_the_colour() {
    let mut fixture = Fixture::new(channels(&[
        "dimmer",
        "color.cyan",
        "color.magenta",
        "color.yellow",
    ]));
    assert_eq!(fixture.slots(), [0, 0, 0, 0]);
    assert_eq!(fixture.color(WHITE).slots(), [0, 0, 0, 0]);
    assert_eq!(fixture.color(RED).slots(), [0, 0, 255, 255]);
    assert_eq!(fixture.color([1.0, 0.5, 0.0]).slots(), [0, 0, 128, 255]);
}

fn wheel(more: Value) -> Fixture {
    let wheels = json!({ "colors": [
        { "name": "Open" },
        { "name": "Red", "color": "#ff0000" },
        { "name": "Deep blue", "color": "#0000c0" },
        { "name": "Yellow", "color": "#ffff00" },
        { "name": "Pink", "color": "#ff80c0" },
        { "name": "Missing", "color": "#00ff00" },
        { "name": "Rainbow" },
    ] });
    let mut channels = vec![
        json!({ "name": "Wheel", "attribute": "color.wheel", "wheel": "colors",
            "ranges": [
                { "range": [0, 9], "value": "Open" },
                { "range": [10, 19], "value": "Red" },
                { "range": [20, 29], "value": "Deep blue" },
                { "range": [30, 39], "value": "Yellow" },
                { "range": [40, 49], "value": "Pink" },
                { "range": [50, 255], "value": "Rainbow" },
            ]
        }),
    ];
    channels.extend(more.as_array().unwrap().clone());
    Fixture::with(json!({ "wheels": wheels }), channels.into())
}

#[test]
fn the_wheel_turns_to_the_closest_colour() {
    let mut fixture = wheel(json!([]));
    assert_eq!(fixture.slots(), [4]);
    for (color, expected) in [
        (WHITE, 4),
        ([0.9, 0.95, 1.0], 4),
        (GREY, 4),
        ([0.0; 3], 4),
        (RED, 14),
        // Dark red is still red.
        ([0.1, 0.0, 0.0], 14),
        ([1.0, 0.1, 0.0], 14),
        ([0.0, 0.0, 1.0], 24),
        ([0.1, 0.0, 1.0], 24),
        ([0.8, 1.0, 0.0], 34),
        ([1.0, 0.3, 0.5], 44),
    ] {
        assert_eq!(fixture.color(color).slots(), [expected], "{color:?}");
    }
}

#[test]
fn the_wheel_stays_open_if_colours_can_be_mixed() {
    for mix in [
        ["color.red", "color.green"],
        ["color.cyan", "color.magenta"],
    ] {
        let mut fixture = wheel(channels(&mix));
        assert_eq!(fixture.dimmer(1.0).color(RED).slots()[0], 4);
    }
    let mut fixture = wheel(channels(&["color.white"]));
    assert_eq!(fixture.dimmer(1.0).color(RED).slots(), [14, 255]);
}

#[test]
fn white_light_is_made_warmer_or_cooler() {
    let mut fixture = Fixture::new(channels(&["color.cto", "color.ctb"]));
    assert_eq!(fixture.slots(), [0, 0]);
    let mut at = |kelvin| fixture.color(Color::kelvin(kelvin).rgb).slots();
    assert!(matches!(at(6500.0)[..], [0..4, 0..4]), "{:?}", at(6500.0));
    assert!(matches!(at(3200.0)[..], [250..=255, 0]));
    assert!(matches!(at(2000.0)[..], [255, 0]));
    // Halfway in mired.
    assert!(matches!(at(4289.0)[..], [120..136, 0]), "{:?}", at(4289.0));
    assert!(matches!(at(15000.0)[..], [0, 255]));
    assert_eq!(fixture.color(RED).slots(), [0, 0]);

    let mut fixture = Fixture::new(
        json!([{ "name": "CTO", "attribute": "color.cto", "ranges": [
        { "range": [0, 9], "value": 7000 },
        { "range": [10, 99], "value": [7000, 4000] },
        { "range": [100, 255], "value": 2800 },
    ] }]),
    );
    let mut at = |kelvin| fixture.color(Color::kelvin(kelvin).rgb).slots()[0];
    assert_eq!(at(9000.0), 0);
    assert!(matches!(at(4000.0), 96..=99));
    assert_eq!(at(2800.0), 100);
}

#[test]
fn warm_light_does_not_need_the_wheel() {
    let mut fixture = wheel(channels(&["color.cto"]));
    let warm = fixture.color(Color::kelvin(3200.0).rgb).slots();
    assert!(matches!(warm[..], [4, 250..=255]), "{warm:?}");
    assert_eq!(fixture.color(RED).slots(), [14, 0]);
}

fn head(physical: Value, options: MapperOptions) -> Fixture {
    let channels = json!([
        { "name": "Pan", "attribute": "pan", "fine": "Pan fine" },
        { "name": "Pan fine" },
        { "name": "Tilt", "attribute": "tilt" },
    ]);
    Fixture::with_options(json!({ "physical": physical }), channels, options)
}

#[test]
fn heads_turn_by_degrees_from_the_middle() {
    let mut fixture = head(
        json!({ "panRange": 540, "tiltRange": 180 }),
        MapperOptions::default(),
    );
    assert_eq!(fixture.slots(), [128, 0, 128]);
    let mut at = |pan, tilt| {
        fixture.set(Attribute::Pan, AttributeValue::Angle(pan));
        fixture
            .set(Attribute::Tilt, AttributeValue::Angle(tilt))
            .slots()
    };
    assert_eq!(at(0.0, 0.0), [128, 0, 128]);
    assert_eq!(at(-270.0, -90.0), [0, 0, 0]);
    assert_eq!(at(270.0, 90.0), [255, 255, 255]);
    // 45/540 of 65535, from the middle.
    assert_eq!(
        at(45.0, 45.0)[..],
        [&38229u16.to_be_bytes()[..], &[191]].concat()
    );
    assert_eq!(at(9999.0, -9999.0), [255, 255, 0]);
}

#[test]
fn heads_can_be_inverted() {
    let options = MapperOptions {
        invert_pan: true,
        ..Default::default()
    };
    // The usual range.
    let mut fixture = head(json!({}), options);
    fixture.set(Attribute::Pan, AttributeValue::Angle(270.0));
    fixture.set(Attribute::Tilt, AttributeValue::Angle(135.0));
    assert_eq!(fixture.slots(), [0, 0, 255]);
    let options = MapperOptions {
        invert_tilt: true,
        ..Default::default()
    };
    let mut fixture = head(json!({}), options);
    fixture.set(Attribute::Pan, AttributeValue::Angle(270.0));
    fixture.set(Attribute::Tilt, AttributeValue::Angle(135.0));
    assert_eq!(fixture.slots(), [255, 255, 0]);
}

#[test]
fn heads_can_rest_elsewhere() {
    let fixture = Fixture::new(json!([{ "name": "Pan", "attribute": "pan", "default": 10 }]));
    assert_eq!(fixture.slots(), [10]);
}

#[test]
fn strobes_flash_as_fast_as_they_are_told_to() {
    let mut fixture = Fixture::new(
        json!([{ "name": "Strobe", "attribute": "strobe", "ranges": [
        { "range": [0, 9], "value": "closed" },
        { "range": [10, 110], "value": [1, 11] },
        { "range": [120, 220], "value": [30, 20] },
        { "range": [250, 255], "value": "open" },
    ] }, { "name": "Dimmer", "attribute": "dimmer" }]),
    );
    let mut at = |strobe| fixture.strobe(strobe).slots()[0];
    assert_eq!(at(Strobe::Hertz(1.0)), 10);
    assert_eq!(at(Strobe::Hertz(6.0)), 60);
    assert_eq!(at(Strobe::Hertz(0.1)), 10);
    // The closest there is.
    assert_eq!(at(Strobe::Hertz(14.0)), 110);
    assert_eq!(at(Strobe::Hertz(25.0)), 170);
    assert_eq!(at(Strobe::Hertz(99.0)), 120);
    assert_eq!(at(Strobe::Hertz(0.0)), 252);
    assert_eq!(at(Strobe::Open), 252);
    assert_eq!(at(Strobe::Closed), 4);

    // A channel that is not described.
    let mut fixture = Fixture::new(channels(&["strobe", "dimmer"]));
    let mut at = |strobe| fixture.strobe(strobe).slots()[0];
    assert_eq!(at(Strobe::Open), 0);
    assert_eq!(at(Strobe::Hertz(1.0)), 1);
    assert_eq!(at(Strobe::Hertz(20.0)), 255);

    // One that cannot flash.
    let mut fixture = Fixture::new(json!([shutter()]));
    assert_eq!(fixture.dimmer(1.0).strobe(Strobe::Hertz(9.0)).slots(), [25]);
}

#[test]
fn gobos_are_chosen_and_shaken() {
    let mut fixture = Fixture::new(json!([
        { "name": "Gobo", "attribute": "gobo", "ranges": [
            { "range": [0, 9], "value": "Open" },
            { "range": [10, 19], "value": "Dots" },
            { "range": [20, 29], "value": "Stars" },
            { "range": [100, 200], "value": "Dots", "shake": [0, 1] },
        ] },
        { "name": "Prism", "attribute": "prism", "default": 3, "ranges": [
            { "range": [0, 9], "value": "None" },
            { "range": [10, 255], "value": "3-facet" },
        ] },
    ]));
    assert_eq!(fixture.slots(), [4, 3]);
    let mut at = |index, shake| {
        let value = AttributeValue::Slot(Slot { index, shake });
        fixture.set(Attribute::Gobo, value).slots()[0]
    };
    assert_eq!(at(1, None), 14);
    assert_eq!(at(2, None), 24);
    assert_eq!(at(1, Some(0.5)), 150);
    // Not all of them can.
    assert_eq!(at(2, Some(0.5)), 24);
    let prism = AttributeValue::Slot(Slot {
        index: 1,
        shake: None,
    });
    assert_eq!(fixture.set(Attribute::Prism, prism).slots()[1], 132);
}

#[test]
fn numbers_are_found_in_ranges() {
    let definition = json!({ "physical": { "beamAngle": [10, 50] } });
    let mut fixture = Fixture::with(
        definition,
        json!([
            { "name": "Zoom", "attribute": "zoom", "fine": "Zoom fine" },
            { "name": "Zoom fine" },
            { "name": "Iris", "attribute": "iris", "ranges": [
                { "range": [0, 99], "value": [1, 0] },
                { "range": [100, 255] },
            ] },
            { "name": "Spin", "attribute": "prismRotation", "ranges": [
                { "range": [0, 100], "value": [-1, -0.1] },
                { "range": [101, 110], "value": 0 },
                { "range": [111, 211], "value": [0.1, 1] },
            ] },
            { "name": "Dimmer", "attribute": "dimmer", "ranges": [
                { "range": [0, 7] },
                { "range": [8, 208], "value": [0, 1] },
            ] },
            { "name": "Fog", "attribute": "fog" },
        ]),
    );
    assert_eq!(fixture.slots(), [0, 0, 0, 0, 0, 0]);
    for (attribute, value, channel, expected) in [
        (Attribute::Zoom, 10.0, 0, 0),
        (Attribute::Zoom, 30.0, 0, 128),
        (Attribute::Zoom, 50.0, 1, 255),
        (Attribute::Iris, 1.0, 2, 0),
        (Attribute::Iris, 0.0, 2, 99),
        (Attribute::PrismRotation, -1.0, 3, 0),
        (Attribute::PrismRotation, 0.0, 3, 101),
        (Attribute::PrismRotation, 0.55, 3, 161),
        (Attribute::PrismRotation, 1.0, 3, 211),
        (Attribute::Dimmer, 0.0, 4, 8),
        (Attribute::Dimmer, 0.5, 4, 108),
        (Attribute::Fog, 1.0, 5, 255),
    ] {
        fixture.set(attribute, AttributeValue::Scalar(value));
        assert_eq!(fixture.slots()[channel], expected, "{attribute} {value}");
    }
}

#[test]
fn controls_do_what_they_are_told_to() {
    let mut fixture = Fixture::new(json!([
        { "name": "Control", "attribute": "control", "default": 7, "ranges": [
            { "range": [100, 109], "value": "reset", "hold": 5 },
            { "range": [200, 209], "value": "lamp off" },
        ] },
    ]));
    assert_eq!(fixture.slots(), [7]);
    let mut at = |action| {
        let value = AttributeValue::Action(action);
        fixture.set(Attribute::Control, value).slots()
    };
    assert_eq!(at(Some(0)), [104]);
    assert_eq!(at(Some(1)), [204]);
    assert_eq!(at(Some(2)), [7]);
    assert_eq!(at(None), [7]);
    assert_eq!(fixture.mapper.hold("reset"), Some(5.0));
    assert_eq!(fixture.mapper.hold("lamp off"), None);
}

#[test]
fn cells_have_channels_of_their_own() {
    let definition = |master: Value| {
        let mut channels = vec![
            json!({ "name": "R1", "attribute": "color.red", "cell": 0 }),
            json!({ "name": "R2", "attribute": "color.red", "cell": 1 }),
        ];
        channels.extend(master.as_array().unwrap().clone());
        let definition = json!({
            "name": "Bar", "manufacturer": "Test", "shape": "bar",
            "cells": { "columns": 2, "spacing": 0.1 },
            "modes": { "only": channels },
        });
        FixtureDefinition::from_json(&definition.to_string()).unwrap()
    };
    let slots = |master: Value, levels: [Option<f32>; 3]| {
        let definition = definition(master);
        let channels = &definition.modes["only"];
        let mut slots = vec![99; channels.len()];
        for (cell, level) in [None, Some(0), Some(1)].into_iter().zip(levels) {
            let mut values = AttributeValues::default();
            if let Some(level) = level {
                values.set(Attribute::Dimmer, AttributeValue::Scalar(level));
            }
            let mapper = Mapper::new(&definition, channels, MapperOptions::default(), cell);
            mapper.map(&values, &mut slots);
        }
        slots
    };
    // Each cell has a dimmer, all of which start out dark.
    let none = json!([]);
    assert_eq!(slots(none.clone(), [None; 3]), [0, 0]);
    assert_eq!(slots(none, [None, None, Some(1.0)]), [0, 255]);
    // If there is one for all of them, only that does.
    let dimmer = json!([{ "name": "Dimmer", "attribute": "dimmer" }]);
    assert_eq!(slots(dimmer.clone(), [None; 3]), [255, 255, 0]);
    let levels = [Some(1.0), Some(0.0), None];
    assert_eq!(slots(dimmer, levels), [0, 255, 255]);
}

#[test]
fn cells_with_dimmer_channels_are_lit_if_the_fixture_has_a_dimmer() {
    let cell = |cell: usize, default: Option<u8>| {
        let name = format!("Dimmer {cell}");
        let mut channel = json!({ "name": name, "attribute": "dimmer", "cell": cell });
        if let Some(default) = default {
            channel["default"] = default.into();
        }
        channel
    };
    // The channels, and how bright each cell looks.
    let result = |channels: Value, level: Option<f32>| {
        let definition = json!({
            "name": "Bar", "manufacturer": "Test", "shape": "bar",
            "cells": { "columns": 2, "spacing": 0.1 },
            "modes": { "only": channels },
        });
        let definition = FixtureDefinition::from_json(&definition.to_string()).unwrap();
        let channels = &definition.modes["only"];
        let mapper = |cell| Mapper::new(&definition, channels, MapperOptions::default(), cell);
        let mut values = AttributeValues::default();
        let mut slots = vec![99; channels.len()];
        mapper(None).map(&values, &mut slots);
        if let Some(level) = level {
            values.set(Attribute::Dimmer, AttributeValue::Scalar(level));
        }
        let looks = [0, 1].map(|cell| {
            mapper(Some(cell)).map(&values, &mut slots);
            mapper(Some(cell)).look(&values).intensity
        });
        (slots, looks)
    };
    let dimmer = json!({ "name": "Dimmer", "attribute": "dimmer" });
    let both = json!([dimmer, cell(0, None), cell(1, None)]);
    assert_eq!(result(both.clone(), None), (vec![0, 255, 255], [1.0; 2]));
    assert_eq!(result(both.clone(), Some(0.0)), (vec![0, 0, 0], [0.0; 2]));
    assert_eq!(result(both, Some(0.2)), (vec![0, 51, 51], [0.2; 2]));
    // The definition can say otherwise.
    let default = json!([dimmer, cell(0, Some(51)), cell(1, Some(0))]);
    assert_eq!(result(default, None), (vec![0, 51, 0], [0.2, 0.0]));
    // Nothing else could turn them off.
    let alone = json!([cell(0, None), cell(1, None)]);
    assert_eq!(result(alone, None), (vec![0, 0], [0.0; 2]));
    // Two channels make up one value.
    let fine = json!([
        dimmer,
        { "name": "Dimmer 0", "attribute": "dimmer", "cell": 0, "fine": "Fine" },
        { "name": "Fine", "cell": 0 },
        cell(1, None),
    ]);
    assert_eq!(result(fine, None), (vec![0, 255, 255, 255], [1.0; 2]));
}

#[test]
fn the_look_matches_the_channels() {
    let close = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    let look = |fixture: &Fixture| fixture.mapper.look(&fixture.values);

    // Nothing is set.
    let wash = json!([
        { "name": "Pan", "attribute": "pan" },
        { "name": "Tilt", "attribute": "tilt", "default": 255 },
        { "name": "Dimmer", "attribute": "dimmer" },
        { "name": "Red", "attribute": "color.red" },
        { "name": "Green", "attribute": "color.green" },
        { "name": "Blue", "attribute": "color.blue" },
        { "name": "White", "attribute": "color.white" },
        { "name": "Zoom", "attribute": "zoom" },
        { "name": "Strobe", "attribute": "strobe", "ranges": [
            { "range": [0, 9], "value": "closed" },
            { "range": [10, 19], "value": "open" },
            { "range": [20, 255], "value": [1, 10] },
        ] },
    ]);
    let physical =
        json!({ "physical": { "beamAngle": [10, 40], "panRange": 400, "tiltRange": 200 } });
    let mut fixture = Fixture::with(physical, wash);
    let shown = look(&fixture);
    assert!(fixture.mapper.is_light());
    assert_eq!((shown.intensity, shown.rgb), (0.0, [1.0; 3]));
    assert_eq!(
        (shown.pan, shown.tilt, shown.zoom),
        (0.0, 100.0, Some(10.0))
    );

    fixture.dimmer(0.5).color([1.0, 0.25, 0.5]);
    fixture.set(Attribute::Pan, AttributeValue::Angle(500.0));
    fixture.set(Attribute::Zoom, AttributeValue::Scalar(90.0));
    fixture.strobe(Strobe::Hertz(50.0));
    let shown = look(&fixture);
    assert_eq!((shown.intensity, shown.rgb), (0.5, [1.0, 0.25, 0.5]));
    assert_eq!((shown.pan, shown.zoom), (200.0, Some(40.0)));
    close(shown.strobe, 10.0);
    fixture.strobe(Strobe::Closed);
    assert_eq!(look(&fixture).intensity, 0.0);
    assert_eq!(fixture.slots()[8], 4);
}

#[test]
fn channels_look_like_the_attributes_that_set_them() {
    let wash = json!([
        { "name": "Pan", "attribute": "pan", "fine": "Pan fine" },
        { "name": "Pan fine" },
        { "name": "Tilt", "attribute": "tilt" },
        { "name": "Dimmer", "attribute": "dimmer" },
        { "name": "Red", "attribute": "color.red" },
        { "name": "Green", "attribute": "color.green" },
        { "name": "Blue", "attribute": "color.blue" },
        { "name": "Zoom", "attribute": "zoom" },
        { "name": "Strobe", "attribute": "strobe", "ranges": [
            { "range": [0, 9], "value": "closed" },
            { "range": [10, 19], "value": "open" },
            { "range": [20, 255], "value": [1, 10] },
        ] },
        { "name": "Gobo", "attribute": "gobo", "ranges": [
            { "range": [0, 9], "value": "Open" },
            { "range": [10, 255], "value": "Dots" },
        ] },
        { "name": "Fog", "attribute": "fog" },
    ]);
    let physical =
        json!({ "physical": { "beamAngle": [10, 40], "panRange": 400, "tiltRange": 200 } });
    let mut set = Fixture::with(physical, wash);
    let unset = AttributeValues::default();
    set.dimmer(0.6).color([1.0, 0.2, 0.4]);
    set.set(Attribute::Pan, AttributeValue::Angle(-33.3));
    set.set(Attribute::Tilt, AttributeValue::Angle(60.0));
    set.set(Attribute::Zoom, AttributeValue::Scalar(25.0));
    set.set(Attribute::Fog, AttributeValue::Scalar(0.4));
    let dots = Slot {
        index: 1,
        shake: None,
    };
    set.set(Attribute::Gobo, AttributeValue::Slot(dots));
    for strobe in [Strobe::Hertz(0.0), Strobe::Hertz(5.0), Strobe::Closed] {
        set.strobe(strobe);
        let slots = set.slots();
        let expected = set.mapper.look(&set.values);
        let look = set.mapper.look_of_channels(&unset, &slots, |_| true);
        let numbers = |look: &Look| {
            let [r, g, b] = look.rgb;
            let zoom = look.zoom.unwrap();
            let (pan, tilt) = (look.pan, look.tilt);
            [
                look.intensity,
                r,
                g,
                b,
                pan,
                tilt,
                zoom,
                look.strobe,
                look.fog,
            ]
        };
        for (a, b) in numbers(&look).into_iter().zip(numbers(&expected)) {
            assert!((a - b).abs() < 0.5, "{look:?} is not {expected:?}");
        }
        assert!((look.pan + 33.3).abs() < 0.01, "{look:?}");
        assert_eq!((look.gobo, look.prism), (expected.gobo, None));
        // It does not matter which of them it is read from.
        let look = set.mapper.look_of_channels(&set.values, &slots, |_| false);
        assert_eq!(look, expected);
    }
    // Only what is raw is something else.
    set.strobe(Strobe::Hertz(0.0));
    let mut slots = set.slots();
    (slots[2], slots[3]) = (0, 255);
    let look = set
        .mapper
        .look_of_channels(&set.values, &slots, |i| i == 2 || i == 3);
    let expected = Look {
        tilt: -100.0,
        intensity: 1.0,
        ..set.mapper.look(&set.values)
    };
    assert_eq!(look, expected);
}

#[test]
fn channels_that_stand_in_for_a_dimmer_look_like_one() {
    // Emitters do.
    let mut rgbw = Fixture::new(json!([
        { "name": "Red", "attribute": "color.red" },
        { "name": "White", "attribute": "color.white" },
    ]));
    let look = |fixture: &Fixture, slots: &[u8]| {
        let values = &fixture.values;
        let look = fixture.mapper.look_of_channels(values, slots, |_| true);
        (look.intensity, look.rgb)
    };
    assert_eq!(look(&rgbw, &[0, 0]).0, 0.0);
    assert_eq!(look(&rgbw, &[51, 0]), (0.2, [1.0, 0.0, 0.0]));
    rgbw.dimmer(0.0);
    assert_eq!(look(&rgbw, &[255, 255]), (1.0, [1.0, 0.5, 0.5]));
    // As do shutters. The rest is filters.
    let spot = Fixture::with(
        json!({ "wheels": { "colors": [{ "name": "Open" }, { "name": "Red", "color": "#ff0000" }] } }),
        json!([
            { "name": "Shutter", "attribute": "strobe", "ranges": [
                { "range": [0, 9], "value": "closed" },
                { "range": [10, 255], "value": "open" },
            ] },
            { "name": "Colour", "attribute": "color.wheel", "wheel": "colors", "ranges": [
                { "range": [0, 9], "value": "Open" },
                { "range": [10, 19], "value": "Red" },
            ] },
        ]),
    );
    assert_eq!(look(&spot, &[0, 0]), (0.0, [1.0; 3]));
    assert_eq!(look(&spot, &[10, 0]), (1.0, [1.0; 3]));
    assert_eq!(look(&spot, &[10, 15]), (1.0, [1.0, 0.0, 0.0]));
    let cmy = Fixture::new(json!([
        { "name": "Cyan", "attribute": "color.cyan" },
        { "name": "CTO", "attribute": "color.cto" },
        { "name": "Dimmer", "attribute": "dimmer" },
    ]));
    assert_eq!(look(&cmy, &[255, 0, 51]), (0.2, [0.0, 1.0, 1.0]));
    let (_, [r, g, b]) = look(&cmy, &[0, 255, 255]);
    assert!(r > g && g > b, "{r} {g} {b}");
}

#[test]
fn filters_look_like_what_they_let_through() {
    let wheel = json!([
        { "name": "Shutter", "attribute": "strobe", "ranges": [
            { "range": [0, 9], "value": "closed" },
            { "range": [10, 255], "value": "open" },
        ] },
        { "name": "Colour", "attribute": "color.wheel", "wheel": "colors", "ranges": [
            { "range": [0, 9], "value": "Open" },
            { "range": [10, 19], "value": "Red" },
        ] },
        { "name": "Gobo", "attribute": "gobo", "ranges": [
            { "range": [0, 9], "value": "Open" },
            { "range": [10, 19], "value": "Dots" },
        ] },
    ]);
    let wheels = json!({ "wheels": {
        "colors": [{ "name": "Open" }, { "name": "Red", "color": "#ff0000" }],
    } });
    let mut spot = Fixture::with(wheels, wheel);
    let look = |fixture: &Fixture| fixture.mapper.look(&fixture.values);
    assert_eq!(look(&spot).intensity, 0.0);
    spot.dimmer(0.2).color([0.4, 0.1, 0.0]);
    let slot = |index| AttributeValue::Slot(Slot { index, shake: None });
    spot.set(Attribute::Gobo, slot(0));
    let shown = look(&spot);
    // It is either open or closed.
    assert_eq!((shown.intensity, shown.rgb), (1.0, [1.0, 0.0, 0.0]));
    assert_eq!(shown.gobo, None);
    spot.set(Attribute::Gobo, slot(1));
    assert_eq!(look(&spot).gobo, Some(1));

    // All a white light can do is dim, and anything else is dark.
    let white = json!([{ "name": "White", "attribute": "color.white" }]);
    let mut white = Fixture::new(white);
    white.dimmer(1.0).color([0.5, 0.5, 0.5]);
    assert_eq!(look(&white).rgb, [0.5; 3]);
    let mut uv = Fixture::new(json!([
        { "name": "Red", "attribute": "color.red" },
        { "name": "UV", "attribute": "color.uv" },
    ]));
    let mut color = Color::new([1.0, 1.0, 1.0]);
    color.emitters.set(EmitterKind::Uv, 1.0);
    uv.set(Attribute::Color, AttributeValue::Color(color));
    assert_eq!(look(&uv).rgb, [1.0, 0.0, 0.4]);

    let mut hazer = Fixture::new(json!([{ "name": "Fog", "attribute": "fog" }]));
    assert!(!hazer.mapper.is_light());
    hazer.set(Attribute::Fog, AttributeValue::Scalar(0.7));
    assert_eq!(look(&hazer).fog, 0.7);
}
