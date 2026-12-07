//! Turns a show into channel values.

use std::{collections::HashMap, time::Duration};

use iridian_core::{Fixture, Frame, Place, ShowGraph, Slots, show::Value};
use iridian_fixtures::{Attribute, AttributeValue, AttributeValues};

use crate::{Tick, Universes};

/// Values that replace those of the base layer.
pub type Overlay = Vec<(Place, Value)>;

/// Computes frames. Remembers which universes have been in use.
#[derive(Default)]
pub struct Renderer {
    universes: Universes,
    blackout: bool,
    /// Of each part of each fixture. Kept to avoid allocating them for every frame.
    attributes: Vec<AttributeValues>,
    /// What each fixture was last told to do, and when, by its id.
    actions: HashMap<String, (String, Duration)>,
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
        overlay_attributes(&mut self.attributes, overlay);
        for fixture in &show.fixtures {
            let values = &mut self.attributes[fixture.first_part..][..fixture.parts.len()];
            trigger(&mut self.actions, fixture, &mut values[0], tick);
            let slots: &mut Slots = self.universes.slots_mut(fixture.universe, tick);
            let first = usize::from(fixture.address) - 1;
            let slots = &mut slots[first..first + fixture.channels.len()];
            for (part, values) in fixture.parts.iter().zip(values) {
                part.mapper.map(values, slots);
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

/// Replaces the values of some attributes.
pub(crate) fn overlay_attributes(attributes: &mut [AttributeValues], overlay: &[(Place, Value)]) {
    for (place, value) in overlay {
        if let (Place::Attribute(part, attribute), Value::Attribute(value)) = (place, value)
            && let Some(attributes) = attributes.get_mut(*part)
        {
            attributes.set(*attribute, *value);
        }
    }
}

/// Ends an action once it has been held for long enough. It starts when the value changes to it, so
/// one that is left as it is does not start again, even if the code is loaded again.
fn trigger(
    actions: &mut HashMap<String, (String, Duration)>,
    fixture: &Fixture,
    values: &mut AttributeValues,
    tick: Tick,
) {
    let mapper = &fixture.parts[0].mapper;
    let action = match values.get(Attribute::Control) {
        Some(AttributeValue::Action(Some(index))) => mapper.action(index),
        _ => None,
    };
    let Some(action) = action else {
        actions.remove(&fixture.id);
        return;
    };
    let started = match actions.get(&fixture.id) {
        Some((last, started)) if last == action => *started,
        _ => {
            actions.insert(fixture.id.clone(), (action.into(), tick.time));
            tick.time
        }
    };
    let elapsed = tick.time.saturating_sub(started).as_secs_f64();
    let hold = mapper.hold(action);
    if hold.is_some_and(|hold| elapsed >= hold) {
        values.set(Attribute::Control, AttributeValue::Action(None));
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use iridian_core::{
        UniverseId,
        show::{Declarations, FixtureDeclaration, FixturePatch, Target, Write},
    };
    use iridian_fixtures::{FixtureDefinition, Mapper, MapperOptions};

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
            ..Default::default()
        };
        ShowGraph::build(&declarations).unwrap()
    }

    fn level(value: f32) -> (Target, Value) {
        let target = Target::Attribute {
            fixture: "a".into(),
            cell: None,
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

    #[test]
    fn actions_are_held_once_for_as_long_as_they_take() {
        let definition = FixtureDefinition::from_json(
            r#"{ "name": "Lamp", "manufacturer": "Test", "shape": "other", "modes": { "2ch": [
                { "name": "Control", "attribute": "control", "default": 5, "ranges": [
                    { "range": [10, 10], "value": "reset", "hold": 3 },
                    { "range": [20, 20], "value": "quiet" }
                ] },
                { "name": "Other" }
            ] } }"#,
        );
        let mut show = dimmer(&[]);
        let fixture = &mut show.fixtures[0];
        fixture.channels = definition.as_ref().unwrap().modes["2ch"].clone();
        fixture.parts[0].mapper = Mapper::new(
            &definition.unwrap(),
            &fixture.channels,
            MapperOptions::default(),
            None,
        );
        let mut renderer = Renderer::new();
        let mut at = |seconds, action| {
            let mut show = show.clone();
            show.base.attributes[0].set(Attribute::Control, AttributeValue::Action(action));
            let tick = Tick {
                number: 0,
                time: Duration::from_secs(seconds),
                next: Duration::ZERO,
            };
            slots(&renderer.render(&show, &[], tick))[510]
        };
        assert_eq!(at(0, None), 5);
        assert_eq!(at(1, Some(0)), 10);
        assert_eq!(at(3, Some(0)), 10);
        assert_eq!(at(4, Some(0)), 5);
        assert_eq!(at(100, Some(0)), 5);
        // Again, once it has been something else.
        assert_eq!(at(101, None), 5);
        assert_eq!(at(102, Some(0)), 10);
        // Right away, and for as long as it is set.
        assert_eq!(at(103, Some(1)), 20);
        assert_eq!(at(900, Some(1)), 20);
        assert_eq!(at(901, Some(7)), 5);
    }
}
