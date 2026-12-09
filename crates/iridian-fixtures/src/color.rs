//! Colours of light.

use serde::{Deserialize, Serialize};

use crate::EmitterKind;

/// A colour, as amounts of light: twice the number is twice the light. The primaries are those of
/// sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    /// Red, green and blue, from 0 to 1.
    pub rgb: [f32; 3],
    /// Emitters to set to a level, instead of what the colour would need.
    pub emitters: EmitterLevels,
}

/// The levels of some emitters, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterLevels([f32; EmitterKind::ALL.len()]);

/// Stands for no level. An `Option` for each would make colours almost twice as large, and large shows
/// slower.
const NO_LEVEL: f32 = -1.0;

impl Default for EmitterLevels {
    fn default() -> Self {
        Self::NONE
    }
}

/// As an `Option` for each, so that what is saved does not depend on how it is stored.
impl Serialize for EmitterLevels {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let levels: [Option<f32>; EmitterKind::ALL.len()] = EmitterKind::ALL.map(|e| self.get(e));
        levels.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for EmitterLevels {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let levels = <[Option<f32>; EmitterKind::ALL.len()]>::deserialize(deserializer)?;
        let mut result = Self::NONE;
        for (emitter, level) in EmitterKind::ALL.into_iter().zip(levels) {
            if let Some(level) = level {
                result.set(emitter, level);
            }
        }
        Ok(result)
    }
}

impl EmitterLevels {
    const NONE: Self = Self([NO_LEVEL; EmitterKind::ALL.len()]);

    pub fn get(&self, emitter: EmitterKind) -> Option<f32> {
        let level = self.0[emitter as usize];
        (level != NO_LEVEL).then_some(level)
    }

    pub fn set(&mut self, emitter: EmitterKind, level: f32) {
        self.0[emitter as usize] = level.clamp(0.0, 1.0);
    }
}

impl Color {
    pub const WHITE: Self = Self::new([1.0, 1.0, 1.0]);
    pub const BLACK: Self = Self::new([0.0, 0.0, 0.0]);

    pub const fn new(rgb: [f32; 3]) -> Self {
        Self {
            rgb,
            emitters: EmitterLevels::NONE,
        }
    }

    /// From sRGB as it is used on screens and in colour codes.
    pub fn from_srgb(rgb: [u8; 3]) -> Self {
        Self::new(rgb.map(|value| {
            let value = f32::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }))
    }

    /// White light of a colour temperature, in kelvin.
    pub fn kelvin(kelvin: f32) -> Self {
        // A fit of the colours of black bodies by Kim et al., as in packages/sdk/src/color.ts.
        let t = f64::from(kelvin.clamp(1667.0, 25_000.0));
        let x = if t <= 4000.0 {
            -0.266_123_9e9 / t.powi(3) - 0.234_358_9e6 / t.powi(2) + 0.877_695_6e3 / t + 0.179_91
        } else {
            -3.025_846_9e9 / t.powi(3) + 2.107_037_9e6 / t.powi(2) + 0.222_634_7e3 / t + 0.240_39
        };
        let y = if t <= 2222.0 {
            -1.106_381_4 * x.powi(3) - 1.348_110_2 * x.powi(2) + 2.185_558_32 * x - 0.202_196_83
        } else if t <= 4000.0 {
            -0.954_947_6 * x.powi(3) - 1.374_185_93 * x.powi(2) + 2.091_370_15 * x - 0.167_488_67
        } else {
            3.081_758 * x.powi(3) - 5.873_386_7 * x.powi(2) + 3.751_129_97 * x - 0.370_014_83
        };
        let (x, z) = (x / y, (1.0 - x - y) / y);
        let rgb = [
            3.240_454_2 * x - 1.537_138_5 - 0.498_531_4 * z,
            -0.969_266 * x + 1.876_010_8 + 0.041_556 * z,
            0.055_643_4 * x - 0.204_025_9 + 1.057_225_2 * z,
        ];
        let max = rgb.into_iter().fold(0.0, f64::max);
        Self::new(rgb.map(|part| (part / max).clamp(0.0, 1.0) as f32))
    }

    /// The colour temperature, in kelvin, if it is white light of some kind.
    pub fn temperature(&self) -> Option<f32> {
        let max = self.max();
        if max <= 0.0 {
            return None;
        }
        let bright = Self::new(self.rgb.map(|part| part / max));
        let [r, g, b] = bright.rgb;
        let x = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
        let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
        let z = 0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b;
        let (x, y) = (x / (x + y + z), y / (x + y + z));
        // McCamy's approximation. It gives a number for any colour, so that is checked after.
        let n = (x - 0.332) / (0.1858 - y);
        let kelvin = 449.0 * n.powi(3) + 3525.0 * n.powi(2) + 6823.3 * n + 5520.33;
        let valid = (1667.0..=25_000.0).contains(&kelvin);
        (valid && bright.difference(&Self::kelvin(kelvin)) < 0.04).then_some(kelvin)
    }

    /// How different two colours look.
    pub fn difference(&self, other: &Self) -> f32 {
        let (a, b) = (self.oklab(), other.oklab());
        let squares = a.into_iter().zip(b).map(|(a, b)| (a - b) * (a - b));
        squares.sum::<f32>().sqrt()
    }

    /// The brightest of the three.
    pub fn max(&self) -> f32 {
        self.rgb.into_iter().fold(0.0, f32::max)
    }

    /// A colour between two, which is `self` if `t` is 0 and `other` if it is 1.
    ///
    /// Goes through OKLCH, so that the colours on the way look as bright and as vivid as the ends.
    pub fn mix(&self, other: &Self, t: f32) -> Self {
        if t <= 0.0 {
            return *self;
        }
        if t >= 1.0 {
            return *other;
        }
        let ((l1, c1, h1), (l2, c2, h2)) = (self.oklch(), other.oklch());
        let (h1, h2) = match (h1, h2) {
            (Some(h1), Some(h2)) => (h1, h2),
            // Grey has no hue, so it takes on the other's.
            (h1, h2) => {
                let hue = h1.or(h2).unwrap_or(0.0);
                (hue, hue)
            }
        };
        // The shorter way around.
        let turn = (h2 - h1 + 540.0).rem_euclid(360.0) - 180.0;
        let l = l1 + (l2 - l1) * t;
        let c = c1 + (c2 - c1) * t;
        let hue = (h1 + turn * t).to_radians();
        let mut mixed = Self::from_oklab([l, c * hue.cos(), c * hue.sin()]);
        for (i, level) in mixed.emitters.0.iter_mut().enumerate() {
            let (a, b) = (self.emitters.0[i], other.emitters.0[i]);
            *level = if a != NO_LEVEL && b != NO_LEVEL {
                a + (b - a) * t
            } else if t < 0.5 {
                a
            } else {
                b
            };
        }
        mixed
    }

    /// Lightness, chroma, and the hue in degrees if it has one.
    fn oklch(&self) -> (f32, f32, Option<f32>) {
        let [l, a, b] = self.oklab();
        let chroma = a.hypot(b);
        let hue = (chroma > 1e-3).then(|| b.atan2(a).to_degrees());
        (l, chroma, hue)
    }

    /// In OKLab, where distances match how different colours look.
    pub fn oklab(&self) -> [f32; 3] {
        let [r, g, b] = self.rgb;
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        [
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ]
    }

    fn from_oklab([l, a, b]: [f32; 3]) -> Self {
        let cube = |x: f32| x * x * x;
        let (l, m, s) = (
            cube(l + 0.396_337_78 * a + 0.215_803_76 * b),
            cube(l - 0.105_561_346 * a - 0.063_854_17 * b),
            cube(l - 0.089_484_18 * a - 1.291_485_5 * b),
        );
        let rgb = [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ];
        Self::new(rgb.map(|value| value.clamp(0.0, 1.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::new([1.0, 0.0, 0.0]);
    const BLUE: Color = Color::new([0.0, 0.0, 1.0]);

    #[track_caller]
    fn assert_close(color: Color, expected: [f32; 3]) {
        let close = color
            .rgb
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 0.005);
        assert!(close, "{:?} is not {expected:?}", color.rgb);
    }

    #[test]
    fn screen_colours_become_amounts_of_light() {
        assert_close(Color::from_srgb([255, 0, 128]), [1.0, 0.0, 0.216]);
    }

    #[test]
    fn white_light_has_a_temperature() {
        for kelvin in [2700.0, 3200.0, 4000.0, 5600.0, 6500.0, 9000.0] {
            let found = Color::kelvin(kelvin).temperature().unwrap();
            assert!((found / kelvin - 1.0).abs() < 0.04, "{kelvin} K: {found} K");
        }
        // However bright it is.
        let dim = Color::new(Color::kelvin(3200.0).rgb.map(|part| part * 0.1));
        assert!((dim.temperature().unwrap() - 3200.0).abs() < 100.0);
        let white = Color::WHITE.temperature().unwrap();
        assert!((white - 6500.0).abs() < 50.0, "{white}");
        let green = Color::new([0.0, 1.0, 0.0]);
        let magenta = Color::new([1.0, 0.0, 1.0]);
        for color in [
            RED,
            green,
            BLUE,
            magenta,
            Color::new([1.0, 0.6, 1.0]),
            Color::BLACK,
        ] {
            assert_eq!(color.temperature(), None, "{color:?}");
        }
    }

    #[test]
    fn oklab_can_be_converted_back() {
        for rgb in [[1.0, 0.0, 0.0], [0.0, 0.5, 0.2], [0.9, 0.9, 0.9], [0.0; 3]] {
            assert_close(Color::from_oklab(Color::new(rgb).oklab()), rgb);
        }
        // From Björn Ottosson's article.
        let [l, a, b] = RED.oklab();
        assert!((l - 0.628).abs() < 1e-3 && (a - 0.225).abs() < 1e-3 && (b - 0.126).abs() < 1e-3);
    }

    #[test]
    fn colours_are_mixed_the_short_way_around_the_wheel() {
        assert_eq!(RED.mix(&BLUE, 0.0), RED);
        assert_eq!(RED.mix(&BLUE, 1.0), BLUE);
        // Through magenta, not through green, and not through the grey in between.
        // The SDK gets the same, which is tested in iridian-script.
        assert_close(RED.mix(&BLUE, 0.5), [0.49, 0.0, 0.54]);
        assert!((RED.mix(&BLUE, 0.3).rgb[0] - BLUE.mix(&RED, 0.7).rgb[0]).abs() < 1e-3);
    }

    #[test]
    fn white_and_black_have_no_hue() {
        let [r, g, b] = RED.mix(&Color::WHITE, 0.5).rgb;
        assert!(r > 0.9 && (g - b).abs() < 0.15 && g > 0.1, "{r} {g} {b}");
        let [r, g, b] = Color::BLACK.mix(&BLUE, 0.5).rgb;
        assert!(r < 0.02 && g < 0.02 && b > 0.05, "{r} {g} {b}");
        assert_close(Color::BLACK.mix(&Color::WHITE, 0.5), [0.125; 3]);
    }

    #[test]
    fn emitter_levels_are_mixed() {
        let with = |level| {
            let mut color = RED;
            color.emitters.set(EmitterKind::Uv, level);
            color
        };
        let uv = |color: Color| color.emitters.get(EmitterKind::Uv);
        assert_eq!(uv(with(0.0).mix(&with(1.0), 0.25)), Some(0.25));
        assert_eq!(uv(with(1.0).mix(&RED, 0.25)), Some(1.0));
        assert_eq!(uv(with(1.0).mix(&RED, 0.75)), None);
    }
}
