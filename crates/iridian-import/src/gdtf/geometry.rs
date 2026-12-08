//! The parts of a fixture, and where they are.
//!
//! GDTF has Z up, and Y away from the audience. What comes out of here has Y up and Z towards it, and starts
//! from where the axes cross, as that is a fixture's position (ADR 0020).

use std::collections::HashMap;

use crate::{model::Joint, xml::Element};

pub type Vector = [f64; 3];

/// By row, as they are written. The last one is left out, as it always is the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix([[f64; 4]; 3]);

impl Matrix {
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    /// From text such as `{1,0,0,0}{0,1,0,0}{0,0,1,0}{0,0,0,1}`.
    fn parse(text: &str) -> Option<Self> {
        let mut rows = text.split('{').skip(1);
        let mut matrix = Self::IDENTITY;
        for row in &mut matrix.0 {
            let mut numbers = rows.next()?.split(['}', ',']);
            for number in row {
                *number = numbers.next()?.trim().parse().ok()?;
                // Further away is a mistake.
                if !number.is_finite() || number.abs() > 1000.0 {
                    return None;
                }
            }
        }
        Some(matrix)
    }

    fn then(&self, inner: &Self) -> Self {
        let row = |row: [f64; 4]| {
            std::array::from_fn(|column| {
                let sum: f64 = (0..3).map(|i| row[i] * inner.0[i][column]).sum();
                sum + if column == 3 { row[3] } else { 0.0 }
            })
        };
        Self(self.0.map(row))
    }

    pub fn apply(&self, [x, y, z]: Vector) -> Vector {
        self.0.map(|[a, b, c, d]| a * x + b * y + c * z + d)
    }

    fn position(&self) -> Vector {
        self.0.map(|row| row[3])
    }

    fn column(&self, i: usize) -> Vector {
        self.0.map(|row| row[i])
    }
}

fn subtract(a: Vector, b: Vector) -> Vector {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn dot(a: Vector, b: Vector) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

/// Which parts there are.
pub struct Geometries<'a> {
    /// By name.
    top: HashMap<&'a str, &'a Element>,
}

/// Things within a fixture that have a place.
fn is_geometry(name: &str) -> bool {
    name == "Geometry"
        || name == "Axis"
        || name == "Beam"
        || name == "GeometryReference"
        || name.starts_with("Filter")
        || name.starts_with("Media")
        || matches!(
            name,
            "Laser" | "Display" | "Structure" | "Support" | "Magnet" | "Inventory" | "WiringObject"
        )
}

const MAX_DEPTH: usize = 16;
const MAX_PLACES: usize = 3000;

impl<'a> Geometries<'a> {
    pub fn new(fixture: &'a Element) -> Self {
        let list = fixture.child("Geometries");
        let list = list.iter().flat_map(|list| &list.children);
        let named = list.filter_map(|g| Some((g.attribute("Name")?, g)));
        Self {
            top: named.collect(),
        }
    }

    /// The parts of one of the fixture's forms. The axes are names of parts.
    pub fn tree(&self, root: &str, pan: Option<&str>, tilt: Option<&str>) -> Tree<'a> {
        let mut tree = Tree {
            places: vec![],
            pan: None,
            tilt: None,
            origin: [0.0; 3],
        };
        if let Some(root) = self.top.get(root) {
            let top = Place {
                // Where the whole fixture is does not matter.
                matrix: Matrix::IDENTITY,
                ..Place::default()
            };
            self.add(&mut tree, root, top, 0);
        }
        let find = |name: Option<&str>| {
            let name = name?;
            tree.places.iter().position(|place| place.is(name))
        };
        (tree.pan, tree.tilt) = (find(pan), find(tilt));
        tree.origin = tree.find_origin();
        tree
    }

    fn add(&self, tree: &mut Tree<'a>, element: &'a Element, mut place: Place<'a>, depth: usize) {
        if depth > MAX_DEPTH || tree.places.len() >= MAX_PLACES {
            return;
        }
        place.names.extend(element.attribute("Name"));
        place.model = element.attribute("Model").filter(|model| !model.is_empty());
        place.is_light = element.name == "Beam";
        place.beam(element);
        let mut content = vec![element];
        if element.name == "GeometryReference" {
            let target = element.attribute("Geometry");
            if let Some(target) = target.and_then(|name| self.top.get(name)) {
                place.names.extend(target.attribute("Name"));
                let model = target.attribute("Model").filter(|model| !model.is_empty());
                place.model = place.model.or(model);
                if target.name == "Beam" {
                    place.is_light = true;
                    place.beam(target);
                }
                content = vec![target];
            }
            for item in element.all("Break") {
                let number = |name| item.number(name).map(|n| n as i64);
                let part = number("DMXBreak").unwrap_or(1);
                let offset = number("DMXOffset").unwrap_or(1) - 1;
                let offset = offset.clamp(0, 1 << 20) as usize;
                place.breaks.push((part, offset));
            }
        }
        let number = tree.places.len();
        let (matrix, breaks) = (place.matrix, place.breaks.clone());
        tree.places.push(place);
        let children = content.iter().flat_map(|element| &element.children);
        for child in children.filter(|child| is_geometry(&child.name)) {
            let own = child.attribute("Position").and_then(Matrix::parse);
            let child_place = Place {
                parent: Some(number),
                matrix: matrix.then(&own.unwrap_or(Matrix::IDENTITY)),
                breaks: breaks.clone(),
                ..Place::default()
            };
            self.add(tree, child, child_place, depth + 1);
        }
    }
}

/// The parts of a fixture. Those within others come after them.
pub struct Tree<'a> {
    pub places: Vec<Place<'a>>,
    /// What turns.
    pan: Option<usize>,
    tilt: Option<usize>,
    /// Where the axes cross, as GDTF has it.
    origin: Vector,
}

/// A part of a fixture.
pub struct Place<'a> {
    /// That of itself, and that of what it is a copy of.
    names: Vec<&'a str>,
    parent: Option<usize>,
    matrix: Matrix,
    pub model: Option<&'a str>,
    is_light: bool,
    /// How wide its light is, in degrees.
    angle: Option<f64>,
    /// In metres.
    radius: Option<f64>,
    /// How far to add to the addresses of its channels, for each of the fixture's start addresses.
    breaks: Vec<(i64, usize)>,
}

impl Default for Place<'_> {
    fn default() -> Self {
        Self {
            names: vec![],
            parent: None,
            matrix: Matrix::IDENTITY,
            model: None,
            is_light: false,
            angle: None,
            radius: None,
            breaks: vec![],
        }
    }
}

impl Place<'_> {
    pub fn is(&self, name: &str) -> bool {
        self.names.contains(&name)
    }

    fn beam(&mut self, element: &Element) {
        let positive = |n: &f64| *n > 0.0;
        self.angle = element.number("BeamAngle").filter(positive).or(self.angle);
        self.radius = element
            .number("BeamRadius")
            .filter(positive)
            .or(self.radius);
    }

    /// Which start address a channel here is counted from, and how far away that is. If the channel does not
    /// say which, it is the one that all copies of this part have in common.
    pub fn address(&self, part: Option<i64>) -> (i64, usize) {
        let found = match part {
            Some(part) => self.breaks.iter().rfind(|(other, _)| *other == part),
            None => self.breaks.last(),
        };
        let (part, offset) = found.copied().unwrap_or((part.unwrap_or(1), 0));
        (part, offset)
    }
}

impl Tree<'_> {
    /// Whether a part is another one, or within it.
    pub fn is_in(&self, part: usize, of: usize) -> bool {
        let mut current = Some(part);
        while let Some(place) = current {
            if place == of {
                return true;
            }
            current = self.places[place].parent;
        }
        false
    }

    /// The cell that a part is in.
    pub fn cell_of(&self, place: usize, cells: &HashMap<usize, usize>) -> Option<usize> {
        let mut current = Some(place);
        while let Some(place) = current {
            if let Some(cell) = cells.get(&place) {
                return Some(*cell);
            }
            current = self.places[place].parent;
        }
        None
    }

    /// What a part turns along with.
    pub fn joint_of(&self, place: usize) -> Joint {
        let within = |axis: Option<usize>| axis.is_some_and(|axis| self.is_in(place, axis));
        if within(self.tilt) {
            Joint::Head
        } else if within(self.pan) {
            Joint::Yoke
        } else {
            Joint::Base
        }
    }

    fn lights_in(&self, place: usize) -> impl Iterator<Item = &Place<'_>> {
        let places = self.places.iter().enumerate();
        let lights = places.filter(move |(i, other)| other.is_light && self.is_in(*i, place));
        lights.map(|(_, place)| place)
    }

    /// The middle of what light comes out of in a part, as GDTF has it.
    fn middle_of(&self, place: usize) -> Vector {
        let mut sum = [0.0; 3];
        let mut count = 0.0;
        for light in self.lights_in(place) {
            let position = light.matrix.position();
            sum = [0, 1, 2].map(|i| sum[i] + position[i]);
            count += 1.0;
        }
        match count {
            0.0 => self.places[place].matrix.position(),
            _ => sum.map(|n| n / count),
        }
    }

    fn find_origin(&self) -> Vector {
        let matrix = |place: Option<usize>| place.map(|place| self.places[place].matrix);
        if self.places.is_empty() {
            return [0.0; 3];
        }
        let target = match matrix(self.tilt) {
            Some(tilt) => tilt.position(),
            None => self.middle_of(0),
        };
        // Pan turns around its Z axis.
        match matrix(self.pan) {
            Some(pan) => {
                let [start, axis] = [pan.position(), pan.column(2)];
                let along = dot(subtract(target, start), axis);
                [0, 1, 2].map(|i| start[i] + axis[i] * along)
            }
            None => target,
        }
    }

    /// Axes of real fixtures may not quite cross.
    pub fn off_axis(&self) -> Option<String> {
        let tilt = self.places[self.tilt?].matrix;
        let away = subtract(tilt.position(), self.origin);
        let along = dot(away, tilt.column(0));
        let distance = (dot(away, away) - along * along).max(0.0).sqrt();
        (distance > 0.01).then(|| {
            let cm = (distance * 100.0).round();
            format!("That its axes of pan and tilt are {cm} cm apart. They cross in the view")
        })
    }

    /// Where something in GDTF is in Iridian.
    fn convert(&self, position: Vector) -> Vector {
        let [x, y, z] = subtract(position, self.origin);
        [x, z, -y]
    }

    /// Where a position within a part is.
    pub fn locate(&self, place: usize, position: Vector) -> Vector {
        self.convert(self.places[place].matrix.apply(position))
    }

    /// The middle of what light comes out of in a part.
    pub fn light_of(&self, place: usize) -> Vector {
        self.convert(self.middle_of(place))
    }

    /// What all light comes out of, where, and how wide that is, if there is any.
    pub fn lens(&self) -> Option<(Joint, Vector, f64)> {
        let mut lights = self.places.iter().enumerate();
        let (first, place) = lights.find(|(_, place)| place.is_light)?;
        let joint = self.joint_of(first);
        Some((joint, self.light_of(0), place.radius.unwrap_or(0.05) * 2.0))
    }

    /// How wide the light is, in degrees.
    pub fn beam_angle(&self) -> Option<f64> {
        let mut lights = self.places.iter().filter(|place| place.is_light);
        let angle = lights.find_map(|place| place.angle);
        angle.filter(|angle| *angle < 180.0)
    }
}
