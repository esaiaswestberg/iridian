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
    let corners = || all.iter().flatten().map(|i| model.positions[*i as usize]);
    let least = corners().fold([f32::MAX; 3], |a, b| [0, 1, 2].map(|i| a[i].min(b[i])));
    let greatest = corners().fold([f32::MIN; 3], |a, b| [0, 1, 2].map(|i| a[i].max(b[i])));
    let size = (0..3).fold(0.0f32, |size, i| size.max(greatest[i] - least[i]));
    // Which of cells of some size a place is in. Those that are too far away are in the last.
    let cell_of =
        |place: [f32; 3], cell: f32| [0, 1, 2].map(|i| ((place[i] - least[i]) / cell) as u32);

    let mut slack = 0.0;
    let mut cell = size / 1024.0;
    while triangles.len() > most {
        // One corner in each cell stands for all others.
        let mut cells = HashMap::new();
        let mut known = HashSet::new();
        triangles.retain_mut(|triangle| {
            *triangle = triangle.map(|i| {
                let key = cell_of(model.positions[i as usize], cell);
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
    triangles.sort_by_cached_key(|triangle| {
        let corners = triangle.map(|i| model.positions[i as usize]);
        let middle = [0, 1, 2].map(|i| corners.iter().map(|corner| corner[i] / 3.0).sum());
        curve(cell_of(middle, size / 1024.0))
    });
    Outline {
        indices: triangles.into_flattened(),
        slack,
    }
}

/// Where a cell is on a curve that goes through all of them, and mostly from one to the next (Morton's).
fn curve(cell: [u32; 3]) -> u32 {
    let bits = (0..10).flat_map(|bit| cell.map(|n| n.min(1023) >> bit & 1));
    bits.enumerate().fold(0, |sum, (i, bit)| sum | bit << i)
}
