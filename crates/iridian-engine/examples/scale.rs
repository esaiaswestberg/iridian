//! Measures how long the engine takes to load a show with 256 full universes in which everything moves,
//! and to compute its frames. benchmarks/256-universes is the same show, as a project.
//!
//! ```sh
//! cargo run --release -p iridian-engine --example scale -- 1000
//! ```
//!
//! CI counts the instructions that this takes instead, as those are the same on any machine. See
//! scripts/benchmark.js.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iridian_core::{
    ShowGraph,
    generator::{Clock, Generated, Generator, Number, Operand, Phase, Rate, Shape, Wave},
    layer::{Blend, LayerDeclaration},
    playback::PlaybackCommand,
    show::{
        CueDeclaration, CueStackDeclaration, CueTiming, Declarations, EffectDeclaration,
        FixtureDeclaration, FixturePatch, Follow, Owner, Target, Value, Write,
    },
};
use iridian_engine::{FrameRate, Renderer, Tick};
use iridian_fixtures::{Attribute, AttributeValue, Color, FixtureDefinition};

const WASH: &str = r#"{ "name": "Wash", "manufacturer": "Test", "shape": "moving-head",
    "physical": { "panRange": 540, "tiltRange": 270, "beamAngle": [8, 45] },
    "modes": { "mode": [
        { "name": "Pan", "attribute": "pan", "fine": "Pan fine" }, { "name": "Pan fine" },
        { "name": "Tilt", "attribute": "tilt", "fine": "Tilt fine" }, { "name": "Tilt fine" },
        { "name": "Dimmer", "attribute": "dimmer" },
        { "name": "Strobe", "attribute": "strobe", "ranges": [
            { "range": [0, 9], "value": "open" }, { "range": [10, 255], "value": [1, 20] }
        ] },
        { "name": "Red", "attribute": "color.red" }, { "name": "Green", "attribute": "color.green" },
        { "name": "Blue", "attribute": "color.blue" }, { "name": "White", "attribute": "color.white" },
        { "name": "Zoom", "attribute": "zoom" }
    ] } }"#;

const PAR: &str = r#"{ "name": "Par", "manufacturer": "Test", "shape": "par", "modes": { "mode": [
        { "name": "Dimmer", "attribute": "dimmer" },
        { "name": "Red", "attribute": "color.red" }, { "name": "Green", "attribute": "color.green" },
        { "name": "Blue", "attribute": "color.blue" }, { "name": "White", "attribute": "color.white" }
    ] } }"#;

/// A bar with eight cells.
fn bar() -> String {
    let channels = (0..8).flat_map(|cell| {
        ["red", "green", "blue"].map(|part| {
            format!(r#"{{ "name": "{part} {cell}", "attribute": "color.{part}", "cell": {cell} }}"#)
        })
    });
    let channels: Vec<_> = channels.collect();
    format!(
        r#"{{ "name": "Bar", "manufacturer": "Test", "shape": "bar", "cells": {{ "columns": 8, "spacing": 0.125 }}, "modes": {{ "mode": [{}] }} }}"#,
        channels.join(",")
    )
}

/// Adds as many fixtures as fit in some universes. Returns their ids.
fn fill(show: &mut Declarations, name: &str, json: &str, universes: [u32; 2]) -> Vec<String> {
    let definition = Arc::new(FixtureDefinition::from_json(json).unwrap());
    let channels = definition.modes["mode"].len();
    let mut ids = Vec::new();
    for universe in universes[0]..=universes[1] {
        for i in 0..512 / channels {
            let id = format!("{name}{}", ids.len());
            show.fixtures.push(FixtureDeclaration {
                id: id.clone(),
                definition: definition.clone(),
                patch: FixturePatch {
                    name: id.clone(),
                    universe: universe.into(),
                    address: (i * channels + 1) as f64,
                    mode: "mode".into(),
                    ..Default::default()
                },
                declared_at: None,
            });
            ids.push(id);
        }
    }
    ids
}

/// Where an attribute is: a fixture, and perhaps one of its cells.
type Spot<'a> = (&'a String, Option<usize>);

fn set(
    show: &mut Declarations,
    owner: &Owner,
    spots: &[Spot],
    attribute: Attribute,
    value: impl Fn(u32, u32) -> Value,
) {
    for (i, (fixture, cell)) in spots.iter().enumerate() {
        show.values.push(Write {
            number: show.values.len(),
            target: Target::Attribute {
                owner: owner.clone(),
                fixture: (*fixture).clone(),
                cell: *cell,
                attribute,
            },
            value: value(i as u32, spots.len() as u32),
            written_at: None,
        });
    }
}

fn fixed(value: AttributeValue) -> impl Fn(u32, u32) -> Value {
    move |_, _| Value::Attribute(value)
}

fn generated(
    shape: Shape,
    rate: Rate,
    divide: f64,
    fan: f64,
    offset: f64,
) -> impl Fn(u32, u32) -> Value {
    let generator = Arc::new(Generator {
        shape,
        clock: Clock { rate, divide },
        phase: vec![
            Phase::Offset(Number::Fixed(offset)),
            Phase::Fan(Number::Fixed(fan)),
        ],
        scale: Vec::new(),
        key: 0,
    });
    move |index, count| {
        Value::Generated(Generated {
            generator: generator.clone(),
            index,
            count,
        })
    }
}

fn wave(wave: Wave, from: AttributeValue, to: AttributeValue) -> Shape {
    Shape::Wave {
        wave,
        from: Operand::Fixed(from),
        to: Operand::Fixed(to),
    }
}

fn color(srgb: [u8; 3]) -> AttributeValue {
    AttributeValue::Color(Color::from_srgb(srgb))
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 128, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];
const MAGENTA: [u8; 3] = [255, 0, 255];
const CYAN: [u8; 3] = [0, 255, 255];
const ORANGE: [u8; 3] = [255, 165, 0];

const EFFECTS: [&str; 3] = ["Move", "Colour", "Pixels"];

fn declarations() -> Declarations {
    use AttributeValue::{Angle, Scalar};
    let mut show = Declarations::default();
    let washes = fill(&mut show, "wash", WASH, [1, 128]);
    let pars = fill(&mut show, "par", PAR, [129, 192]);
    let bars = fill(&mut show, "bar", &bar(), [193, 256]);
    let washes: Vec<Spot> = washes.iter().map(|id| (id, None)).collect();
    let pars: Vec<Spot> = pars.iter().map(|id| (id, None)).collect();
    let cells = bars
        .iter()
        .flat_map(|id| (0..8).map(move |i| (id, Some(i))));
    let cells: Vec<Spot> = cells.collect();

    // The numbers of parameters that nothing sets.
    const UNSET: usize = 10;
    show.layers.push(LayerDeclaration {
        name: "fx".into(),
        priority: 10.0,
        blend: Some(Blend::Ltp),
        attributes: None,
        level: UNSET,
        declared_at: None,
    });
    let base = Owner::default();
    set(
        &mut show,
        &base,
        &washes,
        Attribute::Zoom,
        fixed(Scalar(20.0)),
    );
    set(
        &mut show,
        &base,
        &washes,
        Attribute::Color,
        fixed(color(BLUE)),
    );
    set(
        &mut show,
        &base,
        &pars,
        Attribute::Dimmer,
        fixed(Scalar(0.75)),
    );

    for name in EFFECTS {
        show.effects.push(EffectDeclaration {
            name: name.into(),
            layer: "fx".into(),
            fade_in: 0.0,
            fade_out: 0.0,
            size: UNSET,
            speed: UNSET,
            bpm: UNSET,
            keep: true,
            hidden: false,
            declared_at: None,
        });
    }
    let [movement, colour, pixels] = EFFECTS.map(|name| Owner::Effect { name: name.into() });
    let beats = |beats| Rate::Beats(Number::Fixed(beats));
    let sine = |from, to| wave(Wave::Sine, from, to);
    let pan = generated(sine(Angle(-90.0), Angle(90.0)), beats(8.0), 1.0, 4.0, 0.0);
    set(&mut show, &movement, &washes, Attribute::Pan, pan);
    let tilt = generated(sine(Angle(-40.0), Angle(40.0)), beats(8.0), 1.0, 4.0, 0.25);
    set(&mut show, &movement, &washes, Attribute::Tilt, tilt);
    let level = generated(sine(Scalar(0.0), Scalar(1.0)), beats(2.0), 1.0, 8.0, 0.0);
    set(&mut show, &movement, &washes, Attribute::Dimmer, level);
    let steps = [RED, MAGENTA, BLUE, CYAN].map(|c| Operand::Fixed(color(c)));
    let steps = generated(Shape::Steps(steps.into()), beats(1.0), 4.0, 16.0, 0.0);
    set(&mut show, &movement, &washes, Attribute::Color, steps);
    let shape = wave(Wave::Triangle, color(ORANGE), color(MAGENTA));
    let sweep = generated(shape, beats(4.0), 1.0, 8.0, 0.0);
    set(&mut show, &colour, &pars, Attribute::Color, sweep);
    let shape = sine(color(BLUE), color(WHITE));
    let sweep = generated(shape, beats(4.0), 1.0, 32.0, 0.0);
    set(&mut show, &pixels, &cells, Attribute::Color, sweep);
    let shape = wave(Wave::Noise, Scalar(0.0), Scalar(1.0));
    let sparkle = generated(shape, Rate::Hertz(Number::Fixed(2.0)), 1.0, 0.0, 0.0);
    set(&mut show, &pixels, &cells, Attribute::Dimmer, sparkle);

    let looks = [
        ("red", RED),
        ("green", GREEN),
        ("blue", BLUE),
        ("white", WHITE),
    ];
    show.cue_stacks.push(CueStackDeclaration {
        name: "Looks".into(),
        layer: "cues".into(),
        tracking: true,
        cues: looks
            .iter()
            .map(|(name, _)| CueDeclaration {
                timing: CueTiming {
                    name: (*name).into(),
                    fade: 2.0,
                    follow: Some(Follow::After(1.0)),
                    ..Default::default()
                },
                releases: Vec::new(),
                actions: Vec::new(),
            })
            .collect(),
        declared_at: None,
    });
    for (name, srgb) in looks {
        let cue = Owner::Cue {
            stack: "Looks".into(),
            cue: name.into(),
        };
        for spots in [&washes, &pars] {
            set(&mut show, &cue, spots, Attribute::Color, fixed(color(srgb)));
        }
    }
    show
}

fn main() {
    let frames: u32 = std::env::args()
        .nth(1)
        .map_or(1000, |s| s.parse().expect("expected a number of frames"));
    let declarations = declarations();
    let before = Instant::now();
    let show = ShowGraph::build(&declarations).unwrap();
    let load = before.elapsed();

    let mut renderer = Renderer::new();
    for name in EFFECTS {
        let command = PlaybackCommand::StartEffect {
            name: name.into(),
            initial: false,
        };
        renderer.execute(&show, &command, None, Duration::ZERO);
    }
    let command = PlaybackCommand::Go {
        stack: "Looks".into(),
        initial: false,
    };
    renderer.execute(&show, &command, None, Duration::ZERO);

    let period = FrameRate::default().period();
    let mut times = Vec::new();
    for number in 0..frames {
        let time = period * number;
        let tick = Tick {
            number: number.into(),
            time,
            next: time + period,
        };
        let before = Instant::now();
        let frame = renderer.render(&show, &[], tick);
        times.push(before.elapsed());
        assert_eq!(frame.universes.len(), 256);
        // Otherwise, it would not be much of a test.
        let changed = frame
            .universes
            .iter()
            .filter(|u| u.changed_in == frame.number);
        assert_eq!(changed.count(), 256);
    }
    let average = times.iter().sum::<Duration>() / frames.max(1);
    times.sort();
    let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
    println!(
        "{} fixtures, {} values. Loaded in {load:.1?}",
        show.fixtures.len(),
        show.writes.len()
    );
    println!(
        "{frames} frames: average {average:.2?}, 99% {:.2?}, worst {:.2?}, of {period:.1?} each",
        at(0.99),
        at(1.0)
    );
}
