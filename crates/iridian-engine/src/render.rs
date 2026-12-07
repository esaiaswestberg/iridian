//! Turns a show into channel values.

use iridian_core::{Frame, Place, ShowGraph, Slots, show::Value};
use iridian_fixtures::{AttributeValue, AttributeValues};

use crate::{Tick, Universes};

/// Values that replace those of the base layer.
pub type Overlay = Vec<(Place, Value)>;

/// Computes frames. Remembers which universes have been in use.
#[derive(Default)]
pub struct Renderer {
    universes: Universes,
    blackout: bool,
    /// Of each fixture. Kept to avoid allocating them for every frame.
    attributes: Vec<AttributeValues>,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// While on, every channel is zero.
    pub fn set_blackout(&mut self, on: bool) {
        self.blackout = on;
    }

    pub fn render(&mut self, show: &ShowGraph, overlay: &[(Place, Value)], tick: Tick) -> Frame {
        self.universes.clear();
        self.attributes.clone_from(&show.base.attributes);
        for (place, value) in overlay {
            if let (Place::Attribute(fixture, attribute), Value::Attribute(value)) = (place, value)
                && let Some(attributes) = self.attributes.get_mut(*fixture)
            {
                attributes.set(*attribute, *value);
            }
        }
        for (fixture, values) in show.fixtures.iter().zip(&self.attributes) {
            let slots: &mut Slots = self.universes.slots_mut(fixture.universe, tick);
            let first = usize::from(fixture.address) - 1;
            for (channel, slot) in fixture.channels.iter().zip(&mut slots[first..]) {
                let value = channel.attribute.and_then(|p| values.get(p.attribute()));
                *slot = match value {
                    Some(AttributeValue::Scalar(value)) => scalar_to_dmx(value),
                    _ => channel.default.unwrap_or(0),
                };
            }
        }
        for (universe, channels) in &show.base.raw {
            let slots = self.universes.slots_mut(*universe, tick);
            for (index, value) in channels {
                slots[*index] = *value;
            }
        }
        for (place, value) in overlay {
            if let (Place::Channel(universe, index), Value::Channel(value)) = (place, value) {
                self.universes.slots_mut(*universe, tick)[*index] = *value;
            }
        }
        if self.blackout {
            // After the rest, so that new universes are sent too.
            self.universes.clear();
        }
        self.universes.publish(tick)
    }
}

/// Maps 0 to 1 onto 0 to 255.
fn scalar_to_dmx(value: f32) -> u8 {
    // `as` clamps.
    (value * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use iridian_core::{
        UniverseId,
        show::{Declarations, FixtureDeclaration, FixturePatch, Target, Write},
    };
    use iridian_fixtures::{Attribute, FixtureDefinition};

    use super::*;

    fn tick(number: u64) -> Tick {
        Tick {
            number,
            time: Duration::ZERO,
            next: Duration::ZERO,
        }
    }

    fn dimmer(values: &[(Target, Value)]) -> ShowGraph {
        let definition = FixtureDefinition::from_json(
            r#"{ "name": "Dimmer", "manufacturer": "Test", "shape": "dimmer", "modes": { "2ch": [
                { "name": "Dimmer", "attribute": "dimmer" }, { "name": "Macro", "default": 8 }
            ] } }"#,
        );
        let declarations = Declarations {
            fixtures: vec![FixtureDeclaration {
                id: "a".into(),
                definition: Arc::new(definition.unwrap()),
                patch: FixturePatch {
                    universe: 2.0,
                    address: 511.0,
                    mode: "2ch".into(),
                    ..Default::default()
                },
                declared_at: None,
            }],
            values: values
                .iter()
                .map(|(target, value)| Write {
                    target: target.clone(),
                    value: *value,
                    written_at: None,
                })
                .collect(),
            commands: vec![],
        };
        ShowGraph::build(&declarations).unwrap()
    }

    fn level(value: f32) -> (Target, Value) {
        let target = Target::Attribute {
            fixture: "a".into(),
            attribute: Attribute::Dimmer,
        };
        (target, Value::Attribute(AttributeValue::Scalar(value)))
    }

    fn slots(frame: &Frame) -> Slots {
        *frame.universe(UniverseId::new(2).unwrap()).unwrap().slots
    }

    #[test]
    fn attributes_set_their_channels() {
        for (value, expected) in [
            (0.0, 0),
            (0.5, 128),
            (1.0, 255),
            (0.001, 0),
            (0.999, 255),
            (-1.0, 0),
            (9.0, 255),
        ] {
            let frame = Renderer::new().render(&dimmer(&[level(value)]), &[], tick(0));
            let slots = slots(&frame);
            assert_eq!(slots[510..], [expected, 8], "{value}");
            assert_eq!(slots[..510], [0; 510]);
        }
    }

    #[test]
    fn channels_have_their_default_if_nothing_sets_them() {
        let frame = Renderer::new().render(&dimmer(&[]), &[], tick(0));
        assert_eq!(slots(&frame)[510..], [0, 8]);
    }

    #[test]
    fn raw_values_win_over_attributes() {
        let raw = Target::FixtureChannel {
            fixture: "a".into(),
            channel: 1,
        };
        let show = dimmer(&[(raw, Value::Channel(7)), level(1.0)]);
        let frame = Renderer::new().render(&show, &[], tick(0));
        assert_eq!(slots(&frame)[510..], [7, 8]);
    }

    #[test]
    fn blackout_sends_zeros_on_every_universe() {
        let mut renderer = Renderer::new();
        let show = dimmer(&[level(1.0)]);
        renderer.set_blackout(true);
        assert_eq!(slots(&renderer.render(&show, &[], tick(0))), [0; 512]);
        renderer.set_blackout(false);
        let frame = renderer.render(&show, &[], tick(1));
        assert_eq!(slots(&frame)[510..], [255, 8]);
    }

    #[test]
    fn what_is_removed_from_the_show_goes_dark() {
        let mut renderer = Renderer::new();
        renderer.render(&dimmer(&[level(1.0)]), &[], tick(0));
        let frame = renderer.render(&ShowGraph::default(), &[], tick(1));
        assert_eq!(slots(&frame), [0; 512]);
    }

    #[test]
    fn the_overlay_replaces_the_base_layer() {
        let show = dimmer(&[level(1.0)]);
        let place = |(target, value): (Target, Value)| (show.resolve(&target).unwrap(), value);
        let channel = Target::UniverseChannel {
            universe: 2,
            channel: 3,
        };
        let overlay = [place(level(0.5)), place((channel, Value::Channel(9)))];
        let mut renderer = Renderer::new();
        let first = slots(&renderer.render(&show, &overlay, tick(0)));
        assert_eq!((first[510], first[2]), (128, 9));
        // And only for as long as it is there.
        let second = slots(&renderer.render(&show, &[], tick(1)));
        assert_eq!((second[510], second[2]), (255, 0));
    }
}
