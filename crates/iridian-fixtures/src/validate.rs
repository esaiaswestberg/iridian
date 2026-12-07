//! Checks that fixture definitions make sense.

use std::collections::{HashMap, HashSet};

use crate::{
    AttributePath, BeamAngle, ChannelRange, ChannelSpec, ColorChannel, FixtureDefinition,
    RangeValue,
};

const MAX_CHANNELS: usize = 512;

/// What is wrong with a definition.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("The fixture definition {name} is not valid: {}", problems.join("; "))]
pub struct DefinitionError {
    /// In quotes, or a description.
    pub name: String,
    pub problems: Vec<String>,
}

pub fn parse(json: &str) -> Result<FixtureDefinition, DefinitionError> {
    let mut deserializer = serde_json::Deserializer::from_str(json);
    let definition: FixtureDefinition = serde_path_to_error::deserialize(&mut deserializer)
        .map_err(|e| {
            let value: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
            // Without the position, which is in JSON that the author has never seen.
            let message = e.inner().to_string();
            let message = message.split(" at line ").next().unwrap_or_default();
            let path = e.path().to_string();
            DefinitionError {
                name: match value.get("name").and_then(|name| name.as_str()) {
                    Some(name) => format!("'{name}'"),
                    None => "without a name".into(),
                },
                problems: vec![match path.as_str() {
                    "." => message.into(),
                    path => format!("{path}: {message}"),
                }],
            }
        })?;
    let problems = check(&definition);
    if problems.is_empty() {
        Ok(definition)
    } else {
        Err(DefinitionError {
            name: format!("'{}'", definition.name),
            problems,
        })
    }
}

fn check(definition: &FixtureDefinition) -> Vec<String> {
    let mut problems = Vec::new();
    if definition.name.is_empty() {
        problems.push("the name is empty".into());
    }
    check_physical(definition, &mut problems);
    for (name, slots) in &definition.wheels {
        if slots.is_empty() {
            problems.push(format!("wheel '{name}' has no slots"));
        }
        let mut names = HashSet::new();
        for slot in slots.iter().filter(|slot| !names.insert(&slot.name)) {
            let slot = &slot.name;
            problems.push(format!("wheel '{name}' has two slots named '{slot}'"));
        }
    }
    if definition.cells.as_ref().is_some_and(|c| c.count() == 0) {
        problems.push("cells: there are none".into());
    }
    if definition.modes.is_empty() {
        problems.push("there are no modes".into());
    }
    for (mode, channels) in &definition.modes {
        let mut found = Vec::new();
        check_mode(definition, channels, &mut found);
        let found = found.into_iter();
        problems.extend(found.map(|problem| format!("mode '{mode}': {problem}")));
    }
    problems
}

fn check_physical(definition: &FixtureDefinition, problems: &mut Vec<String>) {
    let physical = &definition.physical;
    let angles = match physical.beam_angle {
        Some(BeamAngle::Fixed(angle)) => vec![angle],
        Some(BeamAngle::Zoom(angles)) => angles.to_vec(),
        None => vec![],
    };
    for (name, values) in [
        ("beamAngle", &angles[..]),
        ("panRange", physical.pan_range.as_slice()),
        ("tiltRange", physical.tilt_range.as_slice()),
        ("weight", physical.weight.as_slice()),
    ] {
        for value in values.iter().filter(|value| **value <= 0.0) {
            problems.push(format!("physical.{name} must be more than 0, not {value}"));
        }
    }
    for (kind, emitter) in &physical.emitters {
        let path = AttributePath::Color(ColorChannel::Emitter(*kind));
        let wrong = match (emitter.wavelength, emitter.xy) {
            (Some(nm), None) if !(380.0..=780.0).contains(&nm) => {
                "has a wavelength that is not visible light, which goes from 380 to 780 nm"
            }
            (None, Some([x, y])) if x < 0.0 || y <= 0.0 || x + y > 1.0 => {
                "has an xy that is not a colour"
            }
            (Some(_), None) | (None, Some(_)) => continue,
            _ => "needs either a wavelength or xy",
        };
        problems.push(format!("physical.emitters: {path} {wrong}"));
    }
}

fn check_mode(
    definition: &FixtureDefinition,
    channels: &[ChannelSpec],
    problems: &mut Vec<String>,
) {
    if channels.is_empty() {
        problems.push("there are no channels".into());
    }
    if channels.len() > MAX_CHANNELS {
        let count = channels.len();
        problems.push(format!(
            "there are {count} channels, but a universe has 512"
        ));
    }
    let mut names = HashMap::new();
    for channel in channels {
        if names.insert(channel.name.as_str(), channel).is_some() {
            problems.push(format!("there are two channels named '{}'", channel.name));
        }
    }
    let mut fine_channels = HashSet::new();
    for channel in channels {
        let name = &channel.name;
        let mut problem = |text: String| problems.push(format!("channel '{name}' {text}"));
        if let Some(fine) = &channel.fine {
            match names.get(fine.as_str()) {
                None => problem(format!(
                    "has the fine channel '{fine}', which does not exist"
                )),
                Some(other) if other.attribute.is_some() || other.fine.is_some() => problem(
                    format!("has the fine channel '{fine}', which is a channel in its own right"),
                ),
                Some(_) if !fine_channels.insert(fine) => problem(format!(
                    "has the fine channel '{fine}', which is another channel's as well"
                )),
                Some(_) => {}
            }
        }
        if let Some(cell) = channel.cell {
            match definition.cells.as_ref().map_or(0, |cells| cells.count()) {
                0 => problem(format!(
                    "is for cell {cell}, but the definition has no `cells`"
                )),
                count if cell >= count => problem(format!(
                    "is for cell {cell}, but cells go from 0 to {}",
                    count - 1
                )),
                _ => {}
            }
        }
        check_ranges(definition, channel, &mut problem);
    }
}

fn check_ranges(
    definition: &FixtureDefinition,
    channel: &ChannelSpec,
    problem: &mut impl FnMut(String),
) {
    for ChannelRange { range, hold, .. } in &channel.ranges {
        let [first, last] = range;
        if first > last {
            problem(format!("has the range {first}–{last}, which is backwards"));
        }
        if hold.is_some_and(|hold| hold < 0.0) {
            problem(format!("has a negative hold at {first}–{last}"));
        }
    }
    for pair in channel.ranges.windows(2) {
        let ([a, b], [c, d]) = (pair[0].range, pair[1].range);
        if c <= b {
            problem(format!(
                "has the range {c}–{d} after {a}–{b}. They must be in order, without overlaps"
            ));
        }
    }

    let wheel = match channel.wheel.as_deref() {
        Some(name) => {
            let wheel = definition.wheels.get(name);
            if wheel.is_none() {
                problem(format!("turns the wheel '{name}', which does not exist"));
            }
            wheel
        }
        None => None,
    };
    let color_wheel = AttributePath::Color(ColorChannel::Wheel);
    if channel.attribute == Some(color_wheel) && channel.wheel.is_none() {
        problem("must say which `wheel` it turns, as that is where the colours are".into());
    }
    for range in &channel.ranges {
        let [first, last] = range.range;
        match (channel.attribute, &range.value) {
            (Some(AttributePath::Strobe), Some(RangeValue::Name(name)))
                if !matches!(name.as_str(), "open" | "closed") =>
            {
                problem(format!(
                    "has the value '{name}' at {first}–{last}, but a strobe can only be 'open', 'closed' or a frequency"
                ));
            }
            (
                Some(AttributePath::Gobo | AttributePath::Prism | AttributePath::Control),
                Some(RangeValue::Number(_) | RangeValue::Span(_)),
            ) => problem(format!("needs a name as the value at {first}–{last}")),
            (_, Some(RangeValue::Name(name))) => {
                let known =
                    |slots: &Vec<_>| slots.iter().any(|s: &crate::WheelSlot| s.name == *name);
                if wheel.is_some_and(|slots| !known(slots)) {
                    problem(format!(
                        "has the value '{name}' at {first}–{last}, but its wheel has no slot of that name"
                    ));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn definition(change: impl FnOnce(&mut Value)) -> Result<FixtureDefinition, DefinitionError> {
        let mut json = json!({
            "name": "Spot",
            "manufacturer": "Test",
            "shape": "moving-head",
            "physical": {
                "dimensions": [0.3, 0.5, 0.3],
                "weight": 12.5,
                "beamAngle": [10, 40],
                "panRange": 540,
                "tiltRange": 270,
                "emitters": { "red": { "wavelength": 630 }, "warmWhite": { "xy": [0.46, 0.41] } },
            },
            "wheels": { "colors": [{ "name": "Open", "color": "#ffffff" }, { "name": "Red", "color": "#FF0000" }] },
            "cells": { "columns": 2, "spacing": 0.1 },
            "modes": { "big": [
                { "name": "Pan", "attribute": "pan", "fine": "Pan fine", "default": 128 },
                { "name": "Pan fine" },
                { "name": "Colour", "attribute": "color.wheel", "wheel": "colors", "ranges": [
                    { "range": [0, 9], "value": "Open" },
                    { "range": [10, 19], "value": "Red" },
                    { "range": [128, 255] },
                ] },
                { "name": "Strobe", "attribute": "strobe", "ranges": [
                    { "range": [0, 0], "value": "closed" },
                    { "range": [1, 99], "value": "open" },
                    { "range": [100, 255], "value": [1, 20] },
                ] },
                { "name": "Left", "attribute": "dimmer", "cell": 0 },
                { "name": "Right", "attribute": "dimmer", "cell": 1 },
                { "name": "Control", "attribute": "control", "ranges": [
                    { "range": [200, 210], "value": "reset", "hold": 3 },
                ] },
            ] },
        });
        change(&mut json);
        FixtureDefinition::from_json(&json.to_string())
    }

    #[test]
    fn a_definition_is_read() {
        let definition = definition(|_| {}).unwrap();
        assert_eq!(
            definition.physical.beam_angle,
            Some(BeamAngle::Zoom([10.0, 40.0]))
        );
        assert_eq!(definition.cells.as_ref().unwrap().count(), 2);
        assert_eq!(definition.wheels["colors"][1].color.unwrap().0, [255, 0, 0]);
        let channels = &definition.modes["big"];
        assert_eq!(channels[0].attribute, Some(AttributePath::Pan));
        assert_eq!(channels[0].default, Some(128));
        assert_eq!(
            channels[3].ranges[2].value,
            Some(RangeValue::Span([1.0, 20.0]))
        );
    }

    #[test]
    fn what_is_wrong_is_explained() {
        type Change = fn(&mut Value);
        let cases: &[(Change, &str)] = &[
            (|d| d["modes"] = json!({}), "there are no modes"),
            (
                |d| d["modes"]["x"] = json!([]),
                "mode 'x': there are no channels",
            ),
            (
                |d| d["modes"]["big"][1]["name"] = json!("Pan"),
                "mode 'big': there are two channels named 'Pan'",
            ),
            (
                |d| d["modes"]["big"][0]["fine"] = json!("Nope"),
                "channel 'Pan' has the fine channel 'Nope', which does not exist",
            ),
            (
                |d| d["modes"]["big"][0]["fine"] = json!("Strobe"),
                "which is a channel in its own right",
            ),
            (
                |d| d["modes"]["big"][3]["fine"] = json!("Pan fine"),
                "which is another channel's as well",
            ),
            (
                |d| d["modes"]["big"][0]["attribute"] = json!("pam"),
                "modes.big[0].attribute: there is no attribute 'pam'",
            ),
            (
                |d| d["modes"]["big"][0]["atribute"] = json!("pan"),
                "unknown field `atribute`",
            ),
            (
                |d| d["modes"]["big"][0]["default"] = json!(256),
                "modes.big[0].default",
            ),
            (
                |d| d["modes"]["big"][4]["cell"] = json!(2),
                "channel 'Left' is for cell 2, but cells go from 0 to 1",
            ),
            (
                |d| drop(d.as_object_mut().unwrap().remove("cells")),
                "is for cell 0, but the definition has no `cells`",
            ),
            (
                |d| d["modes"]["big"][2]["ranges"][1]["range"] = json!([9, 19]),
                "channel 'Colour' has the range 9–19 after 0–9",
            ),
            (
                |d| d["modes"]["big"][2]["ranges"][1]["range"] = json!([19, 10]),
                "has the range 19–10, which is backwards",
            ),
            (
                |d| d["modes"]["big"][2]["ranges"][1]["value"] = json!("Blue"),
                "its wheel has no slot of that name",
            ),
            (
                |d| d["modes"]["big"][2]["wheel"] = json!("gobos"),
                "turns the wheel 'gobos', which does not exist",
            ),
            (
                |d| {
                    drop(
                        d["modes"]["big"][2]
                            .as_object_mut()
                            .unwrap()
                            .remove("wheel"),
                    )
                },
                "must say which `wheel` it turns",
            ),
            (
                |d| d["modes"]["big"][3]["ranges"][0]["value"] = json!("shut"),
                "a strobe can only be 'open', 'closed' or a frequency",
            ),
            (
                |d| d["modes"]["big"][6]["ranges"][0]["value"] = json!(3),
                "channel 'Control' needs a name as the value at 200–210",
            ),
            (
                |d| d["wheels"]["colors"][1]["color"] = json!("red"),
                "expected a colour such as '#ff8800', not 'red'",
            ),
            (
                |d| d["wheels"]["colors"][1]["name"] = json!("Open"),
                "wheel 'colors' has two slots named 'Open'",
            ),
            (
                |d| d["physical"]["panRange"] = json!(0),
                "physical.panRange must be more than 0, not 0",
            ),
            (
                |d| d["physical"]["emitters"]["red"] = json!({ "wavelength": 63 }),
                "physical.emitters: color.red has a wavelength that is not visible light",
            ),
            (
                |d| d["physical"]["emitters"]["red"] = json!({}),
                "color.red needs either a wavelength or xy",
            ),
            (
                |d| d["shape"] = json!("banana"),
                "shape: unknown variant `banana`",
            ),
        ];
        for (change, expected) in cases {
            let error = definition(*change).unwrap_err().to_string();
            assert!(
                error.starts_with("The fixture definition 'Spot' is not valid: "),
                "{error}"
            );
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("line 1"), "{error}");
        }
        let error = FixtureDefinition::from_json("{}").unwrap_err().to_string();
        assert!(error.contains("without a name"), "{error}");
    }

    #[test]
    fn all_problems_are_reported_at_once() {
        let error = definition(|d| {
            d["modes"]["big"][0]["fine"] = json!("Nope");
            d["physical"]["tiltRange"] = json!(-1);
        });
        assert_eq!(error.unwrap_err().problems.len(), 2);
    }
}
