//! Values that change by themselves, as functions of time and the beat.

use std::{collections::HashMap, f64::consts::TAU, sync::Arc};

use iridian_fixtures::AttributeValue;

/// A generator of the SDK, for one kind of attribute. The engine evaluates it in every frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Generator {
    pub shape: Shape,
    pub clock: Clock,
    /// What changes where in the cycle it is, in the order that it was written in.
    pub phase: Vec<Phase>,
    /// What numbers are mapped to, one after another. What was 0 becomes the first.
    pub scale: Vec<(Number, Number)>,
    /// Identifies it if its speed can change, also once the code is loaded again.
    pub key: u64,
}

/// A number of a generator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Fixed(f64),
    /// The parameter with this number.
    Parameter(usize),
}

/// A value of a generator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Operand {
    Fixed(AttributeValue),
    /// The parameter with this number.
    Parameter(usize),
}

/// What it does in the course of a cycle.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Wave {
        wave: Wave,
        from: Operand,
        to: Operand,
    },
    /// Each of some values for as long as the others.
    Steps(Vec<Operand>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    /// Up and down, smoothly.
    Sine,
    /// Up for a part of the cycle.
    Square { duty: Number },
    /// Down, and then back up at once.
    Saw,
    /// Up, and then back down at once.
    Ramp,
    /// Up and down, at the same speed.
    Triangle,
    /// Anything, but the same during a cycle.
    Random,
    /// Anything, smoothly.
    Noise,
}

/// How fast it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub rate: Rate,
    /// How often that is in a cycle, such as the number of steps.
    pub divide: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rate {
    /// Once in this many beats.
    Beats(Number),
    /// Once in this many beats of a tempo of its own.
    Tempo { bpm: Number, beats: Number },
    /// This often per second.
    Hertz(Number),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Is behind the first one by this many cycles at the last.
    Fan(Number),
    /// Is ahead by this many cycles.
    Offset(Number),
    /// Goes the other way.
    Reverse,
}

/// The value of a target that a generator makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Generated {
    pub generator: Arc<Generator>,
    /// The place of the target among those that the generator is for, from 0.
    pub index: u32,
    /// How many places there are.
    pub count: u32,
}

/// When a generator is evaluated.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    /// Goes up with each frame.
    pub frame: u64,
    /// In seconds.
    pub time: f64,
    pub beat: f64,
}

/// How far generators have come whose speed can change.
#[derive(Debug, Default)]
pub struct Clocks(HashMap<u64, Cycles>);

#[derive(Debug)]
struct Cycles {
    count: f64,
    /// When that was.
    at: Now,
}

impl Clocks {
    /// How many cycles there have been by now, at a rate per unit of `x`, which is a time or a beat.
    fn advance(&mut self, key: u64, now: Now, rate: f64, x: impl Fn(Now) -> f64) -> f64 {
        // As if it had always been like this.
        let start = || Cycles {
            count: x(now) * rate,
            at: now,
        };
        let cycles = self.0.entry(key).or_insert_with(start);
        if cycles.at.frame != now.frame {
            // Otherwise, it is not a continuation of that.
            *cycles = match cycles.at.frame + 1 == now.frame {
                true => Cycles {
                    count: cycles.count + (x(now) - x(cycles.at)) * rate,
                    at: now,
                },
                false => start(),
            };
        }
        cycles.count
    }

    /// Forgets those that have not been used since.
    pub fn retain(&mut self, frame: u64) {
        self.0.retain(|_, cycles| cycles.at.frame >= frame);
    }
}

/// What generators can use.
pub struct Scope<'a> {
    pub now: Now,
    /// By their numbers.
    pub parameters: &'a [Option<AttributeValue>],
    pub clocks: &'a mut Clocks,
}

impl Scope<'_> {
    fn parameter(&self, number: usize) -> Option<AttributeValue> {
        self.parameters.get(number).copied().flatten()
    }

    /// Zero if there is none.
    fn number(&self, number: Number) -> f64 {
        let value = match number {
            Number::Fixed(value) => value,
            Number::Parameter(number) => match self.parameter(number) {
                Some(AttributeValue::Scalar(value)) => value.into(),
                _ => 0.0,
            },
        };
        if value.is_finite() { value } else { 0.0 }
    }

    fn operand(&self, operand: Operand) -> Option<AttributeValue> {
        match operand {
            Operand::Fixed(value) => Some(value),
            Operand::Parameter(number) => self.parameter(number),
        }
    }
}

impl Generated {
    /// The value at a time. Nothing if something that it is made from has none.
    pub fn value(&self, scope: &mut Scope) -> Option<AttributeValue> {
        let Generator {
            shape,
            clock,
            phase,
            scale,
            key,
        } = &*self.generator;
        let mut cycle = clock.cycle(*key, scope);
        for change in phase.iter().rev() {
            match change {
                Phase::Fan(amount) => {
                    let place = f64::from(self.index) / f64::from(self.count.max(1));
                    cycle -= place * scope.number(*amount);
                }
                Phase::Offset(by) => cycle += scope.number(*by),
                Phase::Reverse => cycle = -cycle,
            }
        }
        let mut value = match shape {
            Shape::Wave { wave, from, to } => {
                let level = wave.level(cycle, self.index, scope);
                let (from, to) = (scope.operand(*from)?, scope.operand(*to)?);
                from.mix(&to, level as f32)
            }
            Shape::Steps(steps) => {
                let step = fraction(cycle) * steps.len() as f64;
                scope.operand(*steps.get(step as usize)?)?
            }
        };
        for (low, high) in scale {
            let (low, high) = (scope.number(*low) as f32, scope.number(*high) as f32);
            match &mut value {
                AttributeValue::Scalar(value) | AttributeValue::Angle(value) => {
                    *value = low + (high - low) * *value;
                }
                _ => {}
            }
        }
        Some(value)
    }
}

/// The part after the point, which counts up even below zero. Less than 1.
fn fraction(value: f64) -> f64 {
    // What is just short of a whole number is one. Otherwise, beats that are not exact would make
    // steps start a frame late.
    let value = value + 1e-9;
    value - value.floor()
}

impl Clock {
    /// How many cycles there have been.
    fn cycle(&self, key: u64, scope: &mut Scope) -> f64 {
        let per = |scope: &Scope, number| match scope.number(number) {
            number if number > 0.0 => 1.0 / number,
            _ => 0.0,
        };
        let is_fixed = |number: &Number| matches!(number, Number::Fixed(_));
        let (rate, fixed) = match &self.rate {
            Rate::Beats(beats) => (per(scope, *beats), is_fixed(beats)),
            Rate::Tempo { bpm, beats } => (
                scope.number(*bpm) / 60.0 * per(scope, *beats),
                is_fixed(bpm) && is_fixed(beats),
            ),
            Rate::Hertz(hertz) => (scope.number(*hertz), is_fixed(hertz)),
        };
        let rate = rate / self.divide.max(1.0);
        let x: fn(Now) -> f64 = match self.rate {
            Rate::Beats(_) => |now| now.beat,
            Rate::Tempo { .. } | Rate::Hertz(_) => |now| now.time,
        };
        match fixed {
            true => x(scope.now) * rate,
            false => scope.clocks.advance(key, scope.now, rate, x),
        }
    }
}

impl Wave {
    /// From 0 to 1.
    fn level(self, cycle: f64, index: u32, scope: &Scope) -> f64 {
        let at = fraction(cycle);
        match self {
            Self::Sine => (1.0 - (at * TAU).cos()) / 2.0,
            Self::Square { duty } => f64::from(at < scope.number(duty)),
            Self::Saw => 1.0 - at,
            Self::Ramp => at,
            Self::Triangle => 1.0 - (at * 2.0 - 1.0).abs(),
            Self::Random => random((cycle + 1e-9).floor() as i64, index),
            Self::Noise => {
                let whole = cycle.floor() as i64;
                let (a, b) = (random(whole, index), random(whole + 1, index));
                let t = cycle - cycle.floor();
                a + (b - a) * t * t * (3.0 - 2.0 * t)
            }
        }
    }
}

/// A number from 0 to 1 that is always the same for the same place and cycle.
fn random(cycle: i64, index: u32) -> f64 {
    let mut hash = (cycle as u64) ^ u64::from(index).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    // SplitMix64.
    hash = hash.wrapping_add(0x9E37_79B9_7F4A_7C15);
    hash = (hash ^ hash >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    hash = (hash ^ hash >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    hash ^= hash >> 31;
    (hash >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use AttributeValue::Scalar;

    fn wave(wave: Wave) -> Generator {
        Generator {
            shape: Shape::Wave {
                wave,
                from: Operand::Fixed(Scalar(0.0)),
                to: Operand::Fixed(Scalar(1.0)),
            },
            clock: Clock {
                rate: Rate::Beats(Number::Fixed(4.0)),
                divide: 1.0,
            },
            phase: Vec::new(),
            scale: Vec::new(),
            key: 0,
        }
    }

    /// The values at these beats, rounded.
    fn at(generator: &Generator, place: (u32, u32), beats: &[f64]) -> Vec<f32> {
        let generated = Generated {
            generator: Arc::new(generator.clone()),
            index: place.0,
            count: place.1,
        };
        let value = |beat: &f64| {
            let now = Now {
                frame: 0,
                time: beat * 10.0,
                beat: *beat,
            };
            let scope = &mut Scope {
                now,
                parameters: &[],
                clocks: &mut Clocks::default(),
            };
            match generated.value(scope) {
                Some(Scalar(value)) => (value * 1000.0).round() / 1000.0,
                other => panic!("{other:?}"),
            }
        };
        beats.iter().map(value).collect()
    }

    const FIRST: (u32, u32) = (0, 1);

    #[test]
    fn waves_have_their_shapes() {
        let duty = Number::Fixed(0.25);
        for (shape, expected) in [
            (Wave::Sine, [0.0, 0.5, 1.0, 0.5, 0.0]),
            (Wave::Square { duty }, [1.0, 0.0, 0.0, 0.0, 1.0]),
            (Wave::Saw, [1.0, 0.75, 0.5, 0.25, 1.0]),
            (Wave::Ramp, [0.0, 0.25, 0.5, 0.75, 0.0]),
            (Wave::Triangle, [0.0, 0.5, 1.0, 0.5, 0.0]),
        ] {
            let values = at(&wave(shape), FIRST, &[0.0, 1.0, 2.0, 3.0, 4.0]);
            assert_eq!(values, expected, "{shape:?}");
        }
    }

    #[test]
    fn random_values_are_always_the_same() {
        let random = wave(Wave::Random);
        let values = at(&random, FIRST, &[0.0, 1.0, 3.9, 4.0, 8.0, -1.0]);
        assert!(values[0] == values[1] && values[1] == values[2]);
        let mut different = values[2..].to_vec();
        different.extend(at(&random, (1, 2), &[0.0]));
        different.sort_by(f32::total_cmp);
        different.dedup();
        assert_eq!(different.len(), 5, "{different:?}");

        let noise = wave(Wave::Noise);
        let beats: Vec<_> = (0..2000).map(|i| f64::from(i) * 0.02).collect();
        let values = at(&noise, FIRST, &beats);
        assert!(
            values
                .windows(2)
                .all(|pair| (pair[0] - pair[1]).abs() < 0.02)
        );
        let low = values.iter().copied().fold(1.0, f32::min);
        let high = values.iter().copied().fold(0.0, f32::max);
        assert!(low < 0.2 && high > 0.8, "{low} {high}");
    }

    #[test]
    fn steps_take_turns() {
        let mut steps = wave(Wave::Sine);
        steps.shape = Shape::Steps([0.1, 0.2, 0.3].map(|v| Operand::Fixed(Scalar(v))).into());
        steps.clock = Clock {
            rate: Rate::Beats(Number::Fixed(1.0)),
            divide: 3.0,
        };
        assert_eq!(
            at(&steps, FIRST, &[0.0, 0.9, 1.0, 2.0, 2.99, 3.0, 4.0]),
            [0.1, 0.1, 0.2, 0.3, 0.3, 0.1, 0.2]
        );
        // Three of them show one each.
        steps.phase = vec![Phase::Fan(Number::Fixed(1.0))];
        let places: Vec<_> = (0..3).map(|i| at(&steps, (i, 3), &[0.0])[0]).collect();
        assert_eq!(places, [0.1, 0.3, 0.2]);
    }

    #[test]
    fn the_phase_can_be_changed() {
        let mut ramp = wave(Wave::Ramp);
        let one = Number::Fixed(1.0);
        ramp.phase = vec![Phase::Fan(one)];
        // The second is where the first was before.
        assert_eq!(at(&ramp, (1, 4), &[0.0, 1.0, 2.0]), [0.75, 0.0, 0.25]);
        ramp.phase = vec![Phase::Offset(Number::Fixed(0.25))];
        assert_eq!(at(&ramp, FIRST, &[0.0, 1.0]), [0.25, 0.5]);
        // The wave goes to the other side.
        ramp.phase = vec![Phase::Fan(one), Phase::Reverse];
        assert_eq!(at(&ramp, (1, 4), &[0.0, 1.0]), [0.75, 0.5]);
        ramp.phase.clear();
        ramp.scale = vec![(Number::Fixed(0.5), one)];
        assert_eq!(at(&ramp, FIRST, &[0.0, 2.0]), [0.5, 0.75]);
    }

    #[test]
    fn the_speed_can_change_without_a_jump() {
        let mut ramp = wave(Wave::Ramp);
        ramp.clock.rate = Rate::Tempo {
            bpm: Number::Parameter(0),
            beats: Number::Fixed(1.0),
        };
        let generated = Generated {
            generator: Arc::new(ramp),
            index: 0,
            count: 1,
        };
        let mut clocks = Clocks::default();
        let mut at = |frame, time, bpm| {
            let scope = &mut Scope {
                now: Now {
                    frame,
                    time,
                    beat: 0.0,
                },
                parameters: &[Some(Scalar(bpm))],
                clocks: &mut clocks,
            };
            match generated.value(scope) {
                Some(Scalar(value)) => (value * 1000.0).round() / 1000.0,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(at(1, 10.1, 60.0), 0.1);
        assert_eq!(at(2, 10.2, 60.0), 0.2);
        assert_eq!(at(2, 10.2, 60.0), 0.2);
        assert_eq!(at(3, 10.3, 120.0), 0.4);
        assert_eq!(at(4, 10.4, 120.0), 0.6);
        assert_eq!(at(5, 10.5, 0.0), 0.6);
        // After a break, it is as if it had always had that tempo.
        assert_eq!(at(9, 10.6, 60.0), 0.6);
        assert_eq!(at(10, 10.7, 60.0), 0.7);
    }
}
