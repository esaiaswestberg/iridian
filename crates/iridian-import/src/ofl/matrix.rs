//! Fixtures with several pixels.

use std::cmp::Ordering;

use iridian_fixtures::CellLayout;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use super::{metres, positive};
use crate::{draft::rounded, import::ImportError};

/// A universe has fewer channels.
const MAX_PIXELS: usize = 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatrixSpec {
    pixel_count: Option<[usize; 3]>,
    pixel_keys: Option<Vec<Vec<Vec<Option<String>>>>>,
    #[serde(default)]
    pixel_groups: serde_json::Map<String, Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PixelSpec {
    dimensions: Option<[f64; 3]>,
    spacing: Option<[f64; 3]>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum RepeatFor {
    /// All of them in some order.
    Each(String),
    Pixels(Vec<String>),
}

/// What a channel is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixel {
    One(usize),
    Group(usize),
}

pub struct Matrix {
    /// How many there are from left to right, from top to bottom, and from front to back.
    size: [usize; 3],
    pixels: Vec<(String, [usize; 3])>,
    groups: Vec<(String, Vec<usize>)>,
}

impl Matrix {
    pub fn new(spec: &MatrixSpec) -> Result<Self, ImportError> {
        let mut pixels = Vec::new();
        let size = if let Some(keys) = &spec.pixel_keys {
            for (z, plane) in keys.iter().enumerate() {
                for (y, row) in plane.iter().enumerate() {
                    for (x, key) in row.iter().enumerate() {
                        if let Some(key) = key {
                            pixels.push((key.clone(), [x, y, z]));
                        }
                    }
                }
            }
            let rows = || keys.iter().flatten();
            [
                rows().map(Vec::len).max().unwrap_or(0),
                keys.iter().map(Vec::len).max().unwrap_or(0),
                keys.len(),
            ]
        } else {
            let size = spec.pixel_count.unwrap_or_default();
            let count = size.iter().try_fold(1, |a: usize, b| a.checked_mul(*b));
            if count.is_none_or(|count| count > MAX_PIXELS) {
                return Err(too_many());
            }
            let axes: Vec<_> = (0..3).filter(|axis| size[*axis] > 1).collect();
            for z in 0..size[2] {
                for y in 0..size[1] {
                    for x in 0..size[0] {
                        let place = [x, y, z];
                        let numbers = axes.iter().map(|axis| (place[*axis] + 1).to_string());
                        let numbers: Vec<_> = numbers.collect();
                        let key = match numbers.len() {
                            0 => "1".into(),
                            1 => numbers.concat(),
                            _ => format!("({})", numbers.join(", ")),
                        };
                        pixels.push((key, place));
                    }
                }
            }
            size
        };
        if pixels.len() > MAX_PIXELS || spec.pixel_groups.len() > MAX_PIXELS {
            return Err(too_many());
        }
        let groups = spec.pixel_groups.iter().map(|(name, spec)| {
            let members = pixels.iter().enumerate();
            let members = members.filter(|(_, pixel)| is_member(spec, pixel));
            (name.clone(), members.map(|(i, _)| i).collect())
        });
        let groups = groups.collect();
        Ok(Self {
            size,
            pixels,
            groups,
        })
    }

    pub fn count(&self) -> usize {
        self.pixels.len()
    }

    /// Whether a group has all pixels.
    pub fn is_everything(&self, group: usize) -> bool {
        self.groups[group].1.len() == self.pixels.len()
    }

    /// What channels can be for, by name.
    pub fn names(&self) -> impl Iterator<Item = (&str, Pixel)> {
        let pixels = self.pixels.iter().enumerate();
        let groups = self.groups.iter().enumerate();
        pixels
            .map(|(i, (name, _))| (name.as_str(), Pixel::One(i)))
            .chain(groups.map(|(i, (name, _))| (name.as_str(), Pixel::Group(i))))
    }

    /// The names of pixels or groups that channels are repeated for.
    pub fn repeat(&self, repeat: &RepeatFor) -> Vec<String> {
        let order = match repeat {
            RepeatFor::Pixels(names) => return names.clone(),
            RepeatFor::Each(order) => order,
        };
        let mut pixels: Vec<_> = self.pixels.iter().collect();
        match order.strip_prefix("eachPixel") {
            Some("Group") => return self.groups.iter().map(|(name, _)| name.clone()).collect(),
            Some("ABC") => pixels.sort_by(|a, b| natural(&a.0, &b.0)),
            Some(axes) => {
                let axes = axes.chars().rev().map(|axis| match axis {
                    'X' => 0,
                    'Y' => 1,
                    _ => 2,
                });
                let axes: Vec<usize> = axes.collect();
                pixels.sort_by_key(|(_, place)| {
                    axes.iter().map(|axis| place[*axis]).collect::<Vec<_>>()
                });
            }
            None => {}
        }
        pixels.into_iter().map(|(name, _)| name.clone()).collect()
    }

    /// Where the pixels are, and some of the groups after them. Also whether that is a guess.
    pub fn layout(
        &self,
        spec: &PixelSpec,
        size: Option<[f64; 3]>,
        groups: &[usize],
    ) -> (CellLayout, bool) {
        let [columns, rows, _] = self.size.map(|count| count.max(1));
        let pitch = |axis: usize| {
            let pixel = spec.dimensions.map_or(0.0, |size| size[axis]);
            let pitch = pixel + spec.spacing?[axis];
            positive(&pitch).then(|| metres(pitch))
        };
        let (pitch, guessed) = match (pitch(0), pitch(1), size) {
            (Some(x), Some(y), _) => ([x, y], false),
            (Some(x), None, _) => ([x, x], false),
            (None, _, Some([width, height, _])) if positive(&width) && positive(&height) => {
                let x = metres(width) / columns as f64;
                let y = metres(height) / rows as f64;
                let pitch = match (columns, rows) {
                    (1, _) => y,
                    (_, 1) => x,
                    // They are usually as far apart both ways.
                    _ => x.min(y),
                };
                ([rounded(pitch); 2], false)
            }
            _ => ([0.1; 2], true),
        };
        let is_grid = self.size[2] <= 1 && columns * rows == self.pixels.len();
        if is_grid && groups.is_empty() && (pitch[0] == pitch[1] || columns == 1 || rows == 1) {
            let spacing = if columns == 1 { pitch[1] } else { pitch[0] };
            let grid = CellLayout::Grid {
                columns: columns as u32,
                rows: rows as u32,
                spacing,
            };
            return (grid, guessed);
        }
        // Like those of a grid.
        let middle = |count: usize| (count as f64 - 1.0) / 2.0;
        let mut positions: Vec<_> = self
            .pixels
            .iter()
            .map(|(_, [x, y, _])| {
                let x = (*x as f64 - middle(columns)) * pitch[0];
                let z = (middle(rows) - *y as f64) * pitch[1];
                [rounded(x), 0.0, rounded(z)]
            })
            .collect();
        for group in groups {
            let members = &self.groups[*group].1;
            let sum = members.iter().fold([0.0; 3], |sum, pixel| {
                let place = positions[*pixel];
                [0, 1, 2].map(|axis| sum[axis] + place[axis])
            });
            let count = members.len().max(1) as f64;
            positions.push(sum.map(|total| rounded(total / count)));
        }
        (CellLayout::Positions { positions }, guessed)
    }
}

fn too_many() -> ImportError {
    ImportError::Damaged("there are too many pixels".into())
}

/// Whether a pixel belongs to a group.
fn is_member(spec: &Value, (name, place): &(String, [usize; 3])) -> bool {
    match spec {
        Value::String(all) => all == "all",
        Value::Array(names) => names.iter().any(|other| other == name),
        Value::Object(constraints) => constraints.iter().all(|(key, rules)| {
            let rules = rules.as_array().into_iter().flatten();
            let mut rules = rules.filter_map(Value::as_str);
            let axis = match key.as_str() {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => return rules.all(|rule| Regex::new(rule).is_ok_and(|r| r.is_match(name))),
            };
            rules.all(|rule| obeys(place[axis] + 1, rule))
        }),
        _ => false,
    }
}

/// Such as `<=5`, `=5`, `3n+1` and `even`.
fn obeys(number: usize, rule: &str) -> bool {
    let parse = |text: &str| text.parse::<usize>().ok();
    if let Some(max) = rule.strip_prefix("<=") {
        return parse(max).is_some_and(|max| number <= max);
    }
    if let Some(min) = rule.strip_prefix(">=") {
        return parse(min).is_some_and(|min| number >= min);
    }
    if let Some(same) = rule.strip_prefix('=') {
        return parse(same) == Some(number);
    }
    match rule {
        "even" => return number.is_multiple_of(2),
        "odd" => return !number.is_multiple_of(2),
        _ => {}
    }
    let Some((divisor, rest)) = rule.split_once('n') else {
        return false;
    };
    let rest = match rest.trim_start_matches('+') {
        "" => Some(0),
        rest => parse(rest),
    };
    match (parse(divisor), rest) {
        (Some(divisor @ 1..), Some(rest)) => number % divisor == rest,
        _ => false,
    }
}

/// Like people would sort: 2 comes before 10.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut number = 0u64;
                    while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
                        number = number.saturating_mul(10).saturating_add(digit.into());
                        chars.next();
                    }
                    number
                };
                match number(&mut a).cmp(&number(&mut b)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.to_lowercase().cmp(y.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matrix(json: &str) -> Matrix {
        Matrix::new(&serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn pixels_are_repeated_in_order() {
        let matrix = matrix(
            r#"{ "pixelCount": [2, 11, 1], "pixelGroups": { "Left": { "x": ["=1"] }, "All": "all" } }"#,
        );
        let repeat = |order: &str| matrix.repeat(&RepeatFor::Each(order.into()));
        assert_eq!(repeat("eachPixelXYZ")[..3], ["(1, 1)", "(2, 1)", "(1, 2)"]);
        assert_eq!(repeat("eachPixelYXZ")[..2], ["(1, 1)", "(1, 2)"]);
        assert_eq!(repeat("eachPixelABC")[1..3], ["(1, 2)", "(1, 3)"]);
        assert_eq!(repeat("eachPixelGroup"), ["Left", "All"]);
        assert!(matrix.is_everything(1));
        assert_eq!(matrix.groups[0].1.len(), 11);
    }

    #[test]
    fn rules_choose_pixels() {
        for (rule, expected) in [
            ("<=2", "110000"),
            (">=5", "000011"),
            ("=3", "001000"),
            ("even", "010101"),
            ("odd", "101010"),
            ("3n", "001001"),
            ("3n+1", "100100"),
            ("0n", "000000"),
            ("n", "000000"),
        ] {
            let found = (1..=6).map(|n| if obeys(n, rule) { '1' } else { '0' });
            assert_eq!(found.collect::<String>(), expected, "{rule}");
        }
    }

    #[test]
    fn there_can_be_gaps() {
        let matrix = matrix(
            r#"{ "pixelKeys": [[[null, "T", null], ["L", "C", "R"]]], "pixelGroups": { "LR": ["L", "R"], "n": { "name": ["^[TC]$"] } } }"#,
        );
        let (layout, guessed) = matrix.layout(&PixelSpec::default(), None, &[0, 1]);
        assert!(guessed);
        let expected = [
            [0.0, 0.0, 0.05],
            [-0.1, 0.0, -0.05],
            [0.0, 0.0, -0.05],
            [0.1, 0.0, -0.05],
            [0.0, 0.0, -0.05],
            [0.0, 0.0, 0.0],
        ];
        assert_eq!(layout.positions(), expected);
    }

    #[test]
    fn there_is_a_limit() {
        for json in [
            r#"{ "pixelCount": [100000, 100000, 100000] }"#,
            r#"{ "pixelCount": [18446744073709551615, 2, 2] }"#,
        ] {
            assert!(Matrix::new(&serde_json::from_str(json).unwrap()).is_err());
        }
    }
}
