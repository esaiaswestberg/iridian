//! Surfaces and the controls on them.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{Location, Problem};

/// A call to `surface()`.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceDeclaration {
    pub name: String,
    /// Columns and rows.
    pub grid: [u32; 2],
    /// As in CSS.
    pub color: Option<String>,
    pub declared_at: Option<Location>,
}

/// A control, as the SDK declares it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ControlDeclaration {
    /// The position of its surface among all.
    pub surface: usize,
    /// Tells it apart from others on its surface, now and when the code changes.
    pub id: String,
    /// For people.
    pub label: String,
    /// The column and row of its top left corner, from 0.
    pub at: [u32; 2],
    /// In columns and rows.
    pub size: [u32; 2],
    /// The keyboard shortcut that operates it.
    pub key: Option<String>,
    /// Whether its value is kept.
    pub persist: bool,
    pub kind: ControlKind,
    #[serde(skip)]
    pub declared_at: Option<Location>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ControlKind {
    /// A text.
    Label,
    Fader {
        range: [f64; 2],
        default: f64,
        unit: Option<String>,
        step: Option<f64>,
    },
    Encoder {
        /// Nothing if it can go on forever.
        range: Option<[f64; 2]>,
        default: f64,
        unit: Option<String>,
        step: f64,
    },
    Button {
        mode: ButtonMode,
        /// Whether a toggle is on at first.
        default: bool,
    },
    Xy {
        x: [f64; 2],
        y: [f64; 2],
        default: Point,
    },
    ColorPicker {
        default: LightColor,
    },
    Select {
        options: Vec<String>,
        default: String,
    },
    /// Shows a cue stack.
    CueStack {
        /// Its name.
        stack: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonMode {
    /// On while it is held.
    Flash,
    /// Changes whenever it is pressed.
    Toggle,
    /// Has no value.
    Trigger,
}

impl ControlKind {
    /// Whether there is anything to do with it.
    pub fn is_operable(&self) -> bool {
        *self != Self::Label
    }

    /// What it is set to unless it is moved.
    pub fn default_value(&self) -> Option<ControlValue> {
        match self {
            Self::Label | Self::CueStack { .. } => None,
            Self::Fader { default, .. } | Self::Encoder { default, .. } => {
                Some(ControlValue::Number(*default))
            }
            Self::Button { mode, default } => {
                (*mode != ButtonMode::Trigger).then_some(ControlValue::Bool(*default))
            }
            Self::Xy { default, .. } => Some(ControlValue::Point(*default)),
            Self::ColorPicker { default } => Some(ControlValue::Color(default.clone())),
            Self::Select { default, .. } => Some(ControlValue::Text(default.clone())),
        }
    }

    /// The value that it has when it is set to one. Nothing if it cannot have anything like it.
    pub fn accept(&self, value: &ControlValue) -> Option<ControlValue> {
        match (self, value) {
            (Self::Fader { range, .. }, ControlValue::Number(n)) => {
                Some(ControlValue::Number(n.clamp(range[0], range[1])))
            }
            (Self::Encoder { range, .. }, ControlValue::Number(n)) => {
                let [min, max] = range.unwrap_or([f64::MIN, f64::MAX]);
                Some(ControlValue::Number(n.clamp(min, max)))
            }
            (Self::Button { mode, .. }, ControlValue::Bool(_)) => {
                (*mode != ButtonMode::Trigger).then(|| value.clone())
            }
            (Self::Xy { x, y, .. }, ControlValue::Point(point)) => {
                Some(ControlValue::Point(Point {
                    x: point.x.clamp(x[0], x[1]),
                    y: point.y.clamp(y[0], y[1]),
                }))
            }
            (Self::ColorPicker { .. }, ControlValue::Color(color)) => {
                Some(ControlValue::Color(LightColor {
                    red: color.red.clamp(0.0, 1.0),
                    green: color.green.clamp(0.0, 1.0),
                    blue: color.blue.clamp(0.0, 1.0),
                    emitters: color.emitters.clone(),
                }))
            }
            (Self::Select { options, .. }, ControlValue::Text(text)) => {
                options.contains(text).then(|| value.clone())
            }
            _ => None,
        }
    }
}

/// The value of a control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ControlValue {
    Bool(bool),
    Number(f64),
    Text(String),
    Point(Point),
    Color(LightColor),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// As in the SDK: in amounts of light, from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LightColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    /// The levels of emitters that it says something about.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub emitters: BTreeMap<String, f64>,
}

/// Something that is done to a control.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ControlInput {
    Set {
        value: ControlValue,
    },
    /// A button is pressed or let go of.
    Press {
        pressed: bool,
    },
}

/// What a control is known by, whatever else about it changes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ControlKey {
    /// The name of its surface.
    pub surface: String,
    pub id: String,
}

/// All surfaces of a show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surfaces {
    pub surfaces: Vec<SurfaceDeclaration>,
    /// In the order in which they were declared, whatever their surface.
    pub controls: Vec<ControlDeclaration>,
}

impl Surfaces {
    pub fn key(&self, control: &ControlDeclaration) -> ControlKey {
        ControlKey {
            surface: self.surfaces[control.surface].name.clone(),
            id: control.id.clone(),
        }
    }

    /// Finds everything that does not make sense.
    pub fn check(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let mut ids = HashMap::new();
        let mut keys: HashMap<String, &ControlDeclaration> = HashMap::new();
        // By surface and place.
        let mut cells: HashMap<(usize, u32, u32), &ControlDeclaration> = HashMap::new();
        for control in &self.controls {
            let ControlDeclaration {
                label, at, size, ..
            } = control;
            let Some(surface) = self.surfaces.get(control.surface) else {
                continue;
            };
            let on = format!("'{label}' on surface '{}'", surface.name);
            let mut problem = |message: String| {
                problems.push(Problem {
                    message,
                    location: control.declared_at.clone(),
                });
            };
            let there = |other: &ControlDeclaration| match &other.declared_at {
                Some(location) => format!(" (at {location})"),
                None => String::new(),
            };
            if control.kind.is_operable()
                && let Some(other) = ids.insert((control.surface, &control.id), control)
            {
                problem(format!(
                    "{on} has the id '{}', and so does '{}'{}. Give one of them another id",
                    control.id,
                    other.label,
                    there(other)
                ));
            }
            if let Some(key) = &control.key
                && let Some(other) = keys.insert(key.to_lowercase(), control)
            {
                let other_label = &other.label;
                problem(format!(
                    "{on} has the key '{key}', and so does '{other_label}'{}",
                    there(other)
                ));
            }
            let [columns, rows] = surface.grid;
            if at[0] + size[0] > columns || at[1] + size[1] > rows {
                problem(format!(
                    "{on} does not fit: it ends at column {} and row {}, but the grid has {columns} columns and {rows} rows",
                    at[0] + size[0],
                    at[1] + size[1],
                ));
                continue;
            }
            let mut mentioned = HashSet::new();
            for column in at[0]..at[0] + size[0] {
                for row in at[1]..at[1] + size[1] {
                    let place = (control.surface, column, row);
                    if let Some(other) = cells.insert(place, control)
                        && mentioned.insert(std::ptr::from_ref(other))
                    {
                        problem(format!(
                            "{on} overlaps '{}'{}, at [{column}, {row}]",
                            other.label,
                            there(other)
                        ));
                    }
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surface(name: &str, grid: [u32; 2]) -> SurfaceDeclaration {
        SurfaceDeclaration {
            name: name.into(),
            grid,
            color: None,
            declared_at: None,
        }
    }

    fn label(surface: usize, label: &str, at: [u32; 2], size: [u32; 2]) -> ControlDeclaration {
        ControlDeclaration {
            surface,
            id: label.into(),
            label: label.into(),
            at,
            size,
            key: None,
            persist: true,
            kind: ControlKind::Label,
            declared_at: None,
        }
    }

    fn problems(controls: Vec<ControlDeclaration>) -> Vec<String> {
        let surfaces = Surfaces {
            surfaces: vec![surface("Main", [4, 3]), surface("More", [1, 1])],
            controls,
        };
        surfaces.check().into_iter().map(|p| p.message).collect()
    }

    #[test]
    fn controls_can_fill_a_grid() {
        let controls = vec![
            label(0, "a", [0, 0], [2, 2]),
            label(0, "b", [2, 0], [2, 2]),
            label(0, "c", [0, 2], [4, 1]),
            label(1, "a", [0, 0], [1, 1]),
        ];
        assert_eq!(problems(controls), [""; 0]);
    }

    #[test]
    fn controls_must_be_inside_the_grid() {
        for (at, size) in [([4, 0], [1, 1]), ([0, 2], [1, 2]), ([3, 0], [2, 1])] {
            let problems = problems(vec![label(0, "a", at, size)]);
            assert!(
                problems.len() == 1
                    && problems[0].starts_with("'a' on surface 'Main' does not fit: "),
                "{problems:?}"
            );
        }
    }

    #[test]
    fn controls_must_not_overlap() {
        let controls = vec![
            label(0, "a", [0, 0], [2, 2]),
            label(0, "b", [1, 1], [2, 1]),
            label(0, "c", [0, 0], [4, 1]),
        ];
        assert_eq!(
            problems(controls),
            [
                "'b' on surface 'Main' overlaps 'a', at [1, 1]",
                "'c' on surface 'Main' overlaps 'a', at [0, 0]",
            ]
        );
    }

    #[test]
    fn keys_must_be_different() {
        let mut a = label(0, "a", [0, 0], [1, 1]);
        a.key = Some("Q".into());
        let mut b = label(1, "b", [0, 0], [1, 1]);
        b.key = Some("q".into());
        assert_eq!(
            problems(vec![a, b]),
            ["'b' on surface 'More' has the key 'q', and so does 'a'"]
        );
    }
}
