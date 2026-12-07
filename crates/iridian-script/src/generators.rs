//! How the SDK describes generators.

use std::hash::{DefaultHasher, Hash, Hasher};

use iridian_core::generator::{Clock, Generator, Number, Operand, Phase, Rate, Shape, Wave};
use iridian_fixtures::{Attribute, AttributeValue, Color, EmitterKind};
use serde::Deserialize;

use crate::ops::attribute_value;

/// Matches `GeneratorSpec` in packages/sdk/src/bridge.ts.
#[derive(Deserialize)]
pub struct GeneratorSpec {
    attribute: Attribute,
    shape: ShapeSpec,
    clock: ClockSpec,
    phase: Vec<PhaseSpec>,
    scale: Vec<(NumberSpec, NumberSpec)>,
    key: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum NumberSpec {
    Fixed(f64),
    Parameter { parameter: usize },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OperandSpec {
    Parameter {
        parameter: usize,
    },
    Color {
        color: [f32; 3],
        /// By their positions.
        emitters: Vec<(usize, f32)>,
    },
    /// As in `op_set_value`.
    Numbers {
        a: f64,
        b: Option<f64>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ShapeSpec {
    Wave {
        wave: WaveSpec,
        duty: NumberSpec,
        from: OperandSpec,
        to: OperandSpec,
    },
    Steps {
        steps: Vec<OperandSpec>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum WaveSpec {
    Sine,
    Square,
    Saw,
    Ramp,
    Triangle,
    Random,
    Noise,
}

#[derive(Deserialize)]
struct ClockSpec {
    rate: RateSpec,
    divide: f64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum RateSpec {
    Beats { beats: NumberSpec },
    Tempo { bpm: NumberSpec, beats: NumberSpec },
    Hertz { hertz: NumberSpec },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum PhaseSpec {
    Fan { amount: NumberSpec },
    Offset { by: NumberSpec },
    Reverse,
}

impl From<NumberSpec> for Number {
    fn from(number: NumberSpec) -> Self {
        match number {
            NumberSpec::Fixed(value) => Self::Fixed(value),
            NumberSpec::Parameter { parameter } => Self::Parameter(parameter),
        }
    }
}

impl From<GeneratorSpec> for Generator {
    fn from(spec: GeneratorSpec) -> Self {
        let operand = |operand| match operand {
            OperandSpec::Parameter { parameter } => Operand::Parameter(parameter),
            OperandSpec::Numbers { a, b } => {
                let kind = spec.attribute.kind();
                Operand::Fixed(attribute_value(kind, a, b.unwrap_or(f64::NAN)))
            }
            OperandSpec::Color { color, emitters } => {
                let mut color = Color::new(color);
                for (emitter, level) in emitters {
                    if let Some(emitter) = EmitterKind::ALL.get(emitter) {
                        color.emitters.set(*emitter, level);
                    }
                }
                Operand::Fixed(AttributeValue::Color(color))
            }
        };
        let shape = match spec.shape {
            ShapeSpec::Steps { steps } => Shape::Steps(steps.into_iter().map(operand).collect()),
            ShapeSpec::Wave {
                wave,
                duty,
                from,
                to,
            } => Shape::Wave {
                wave: match wave {
                    WaveSpec::Sine => Wave::Sine,
                    WaveSpec::Square => Wave::Square { duty: duty.into() },
                    WaveSpec::Saw => Wave::Saw,
                    WaveSpec::Ramp => Wave::Ramp,
                    WaveSpec::Triangle => Wave::Triangle,
                    WaveSpec::Random => Wave::Random,
                    WaveSpec::Noise => Wave::Noise,
                },
                from: operand(from),
                to: operand(to),
            },
        };
        let clock = Clock {
            rate: match spec.clock.rate {
                RateSpec::Beats { beats } => Rate::Beats(beats.into()),
                RateSpec::Tempo { bpm, beats } => Rate::Tempo {
                    bpm: bpm.into(),
                    beats: beats.into(),
                },
                RateSpec::Hertz { hertz } => Rate::Hertz(hertz.into()),
            },
            divide: spec.clock.divide,
        };
        let phase = spec.phase.into_iter().map(|phase| match phase {
            PhaseSpec::Fan { amount } => Phase::Fan(amount.into()),
            PhaseSpec::Offset { by } => Phase::Offset(by.into()),
            PhaseSpec::Reverse => Phase::Reverse,
        });
        let scale = spec.scale.into_iter();
        let mut hasher = DefaultHasher::new();
        spec.key.hash(&mut hasher);
        Self {
            shape,
            clock,
            phase: phase.collect(),
            scale: scale.map(|(low, high)| (low.into(), high.into())).collect(),
            key: hasher.finish(),
        }
    }
}
