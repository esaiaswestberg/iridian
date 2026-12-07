//! Where the bars of the timeline are.

/// The tempo from a point on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoChange {
    /// In seconds.
    pub time: f64,
    /// How many beats there have been by then.
    pub beat: f64,
    pub bpm: f64,
}

/// The tempo at every point. The first beat is where it starts, and there are beats before it as well.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    /// By time.
    pub changes: Vec<TempoChange>,
    pub beats_per_bar: u32,
}

impl Default for TempoMap {
    fn default() -> Self {
        Self {
            changes: Vec::new(),
            beats_per_bar: 4,
        }
    }
}

impl TempoMap {
    /// Adds a change after all others.
    pub fn push(&mut self, time: f64, bpm: f64) {
        let beat = self.beat(time).unwrap_or(0.0);
        self.changes.push(TempoChange { time, beat, bpm });
    }

    fn change(&self, is_before: impl Fn(&TempoChange) -> bool) -> Option<&TempoChange> {
        let next = self.changes.partition_point(is_before);
        self.changes.get(next.saturating_sub(1))
    }

    /// How many beats there have been by a time.
    pub fn beat(&self, time: f64) -> Option<f64> {
        let change = self.change(|change| change.time <= time)?;
        Some(change.beat + (time - change.time) * change.bpm / 60.0)
    }

    /// The tempo at a time.
    pub fn bpm(&self, time: f64) -> Option<f64> {
        Some(self.change(|change| change.time <= time)?.bpm)
    }

    /// When there have been that many beats.
    pub fn time(&self, beat: f64) -> Option<f64> {
        let change = self.change(|change| change.beat <= beat)?;
        Some(change.time + (beat - change.beat) * 60.0 / change.bpm)
    }

    /// When a beat of a bar is. Both count from 1.
    pub fn bar(&self, bar: f64, beat: f64) -> Option<f64> {
        self.time((bar - 1.0) * f64::from(self.beats_per_bar) + beat - 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_are_found() {
        let mut map = TempoMap::default();
        assert_eq!(map.bar(1.0, 1.0), None);
        map.push(10.0, 120.0);
        map.push(18.0, 60.0);
        assert_eq!(map.bar(1.0, 1.0), Some(10.0));
        assert_eq!(map.bar(2.0, 3.0), Some(13.0));
        assert_eq!(map.bar(5.0, 1.0), Some(18.0));
        assert_eq!(map.bar(6.0, 1.5), Some(22.5));
        assert_eq!(map.bar(0.0, 1.0), Some(8.0));
        for time in [0.0, 9.0, 10.0, 17.9, 18.0, 30.0] {
            let found = map.time(map.beat(time).unwrap()).unwrap();
            assert!((found - time).abs() < 1e-9);
        }
        assert_eq!((map.bpm(0.0), map.bpm(18.0)), (Some(120.0), Some(60.0)));
    }
}
