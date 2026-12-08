//! Makes models simple enough for shadows.

use std::collections::{HashMap, HashSet};

use super::Model;

/// Lights draw all of these that are in their way, for each frame.
pub const MOST_TRIANGLES: usize = 20_000;

/// What is in the way of light.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// Three positions of the model for each triangle. Those that are near each other follow each other.
    pub indices: Vec<u32>,
    /// How far from the model they can be.
    pub slack: f32,
}

pub fn outline(model: &Model, most: usize) -> Outline {
    let mut triangles = Vec::new();
    let (all, _) = model.indices.as_chunks::<3>();
    let mut rest = all;
    for part in &model.parts {
        let part_triangles;
        (part_triangles, rest) = rest.split_at(part.indices as usize / 3);
        // Light goes through it.
        if part.surface.color[3] < 1.0 || part.surface.cutoff > 0.0 {
            continue;
        }
        triangles.extend_from_slice(part_triangles);
    }
    let area = Area::of(&model.positions, all);
    let slack = simplify(&model.positions, &mut triangles, &area, most);
    triangles.sort_by_cached_key(|triangle| {
        let corners = triangle.map(|i| model.positions[i as usize]);
        let middle = [0, 1, 2].map(|i| corners.iter().map(|corner| corner[i] / 3.0).sum());
        curve(area.cell_of(middle, area.size / 1024.0))
    });
    Outline {
        indices: triangles.into_flattened(),
        slack,
    }
}

/// The part of space that a model is in.
pub struct Area {
    least: [f32; 3],
    /// Along the longest side.
    size: f32,
}

impl Area {
    pub fn of(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> Self {
        let corners = || triangles.iter().flatten().map(|i| positions[*i as usize]);
        let least = corners().fold([f32::MAX; 3], |a, b| [0, 1, 2].map(|i| a[i].min(b[i])));
        let greatest = corners().fold([f32::MIN; 3], |a, b| [0, 1, 2].map(|i| a[i].max(b[i])));
        let size = (0..3).fold(0.0f32, |size, i| size.max(greatest[i] - least[i]));
        Self { least, size }
    }

    /// Which of cells of some size a place is in. Those that are too far away are in the last.
    fn cell_of(&self, place: [f32; 3], cell: f32) -> [u32; 3] {
        [0, 1, 2].map(|i| ((place[i] - self.least[i]) / cell) as u32)
    }
}

/// Leaves out triangles until there are not too many. Says how far from where they were the rest can be.
pub fn simplify(
    positions: &[[f32; 3]],
    triangles: &mut Vec<[u32; 3]>,
    area: &Area,
    most: usize,
) -> f32 {
    let mut slack = 0.0;
    let mut cell = area.size / 1024.0;
    while triangles.len() > most {
        // One corner in each cell stands for all others.
        let mut cells = HashMap::new();
        let mut known = HashSet::new();
        triangles.retain_mut(|triangle| {
            *triangle = triangle.map(|i| {
                let key = area.cell_of(positions[i as usize], cell);
                *cells.entry(key).or_insert(i)
            });
            let [a, b, c] = *triangle;
            let mut sorted = *triangle;
            sorted.sort_unstable();
            a != b && b != c && c != a && known.insert(sorted)
        });
        slack += cell;
        cell *= 1.5;
    }
    slack
}

/// Where a cell is on a curve that goes through all of them, and mostly from one to the next (Morton's).
fn curve(cell: [u32; 3]) -> u32 {
    let bits = (0..10).flat_map(|bit| cell.map(|n| n.min(1023) >> bit & 1));
    bits.enumerate().fold(0, |sum, (i, bit)| sum | bit << i)
}
