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
    fn with(mut definition: Value, channels: Value) -> Self {
        definition["name"] = "Test".into();
        definition["manufacturer"] = "Test".into();
        definition["shape"] = "other".into();
        definition["modes"] = json!({ "only": channels });
        let definition = FixtureDefinition::from_json(&definition.to_string()).unwrap();
        let channels = &definition.modes["only"];
        Self {
            mapper: Mapper::new(&definition, channels),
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
