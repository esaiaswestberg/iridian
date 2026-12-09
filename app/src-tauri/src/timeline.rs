//! Shows the UI what is on the timeline.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use iridian_audio::file::{AudioFile, Stereo};
use iridian_core::{Location, ShowGraph, timecode::Timecode};
use serde::Serialize;

use crate::state::State;

#[derive(Clone, Default, Serialize)]
pub struct TimelineView {
    events: Vec<EventView>,
    markers: Vec<MarkerView>,
    tempo: TempoView,
    tracks: Vec<TrackView>,
}

#[derive(Clone, Serialize)]
struct EventView {
    /// In seconds.
    time: f64,
    /// If it has one.
    end: Option<f64>,
    timecode: String,
    location: Option<Location>,
}

#[derive(Clone, Serialize)]
struct MarkerView {
    name: String,
    time: f64,
    timecode: String,
    location: Option<Location>,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct TempoView {
    changes: Vec<TempoChangeView>,
    beats_per_bar: u32,
}

#[derive(Clone, Serialize)]
struct TempoChangeView {
    time: f64,
    /// How many beats there have been by then.
    beat: f64,
    bpm: f64,
}

#[derive(Clone, Serialize)]
struct TrackView {
    file: String,
    /// In seconds.
    start: f64,
    location: Option<Location>,
}

impl From<&ShowGraph> for TimelineView {
    fn from(show: &ShowGraph) -> Self {
        let timecode = |time| Timecode::at(time, show.time.rate).to_string();
        let events = show.timeline.events.iter().map(|event| EventView {
            time: event.time,
            end: event.end,
            timecode: timecode(event.time),
            location: event.declared_at.clone(),
        });
        let markers = show.time.markers.iter().map(|marker| MarkerView {
            name: marker.name.clone(),
            time: marker.time,
            timecode: timecode(marker.time),
            location: marker.declared_at.clone(),
        });
        let tempo = &show.time.tempo;
        let changes = tempo.changes.iter().map(|change| TempoChangeView {
            time: change.time,
            beat: change.beat,
            bpm: change.bpm,
        });
        let tracks = show.tracks.tracks.iter().map(|track| TrackView {
            file: track.file.clone(),
            start: track.start,
            location: track.declared_at.clone(),
        });
        Self {
            events: events.collect(),
            markers: markers.collect(),
            tempo: TempoView {
                changes: changes.collect(),
                beats_per_bar: tempo.beats_per_bar,
            },
            tracks: tracks.collect(),
        }
    }
}

/// How many parts of a waveform there are per second.
const RESOLUTION: f64 = 50.0;
/// No show needs nearly as many at once.
const MAX_WAVEFORMS: usize = 100;

/// How loud a file is at each point.
#[derive(Debug, PartialEq, Serialize)]
pub struct Waveform {
    /// In seconds.
    duration: f64,
    /// The highest of each part, from 0 to 255.
    peaks: Vec<u8>,
}

impl Waveform {
    fn read(path: &Path) -> Result<Self, String> {
        let mut file = AudioFile::open(path)?;
        let (rate, mut peaks) = (file.rate(), Vec::new());
        let start = |part: usize| (part as f64 * rate / RESOLUTION) as u64;
        let mut length = 0;
        loop {
            // A bit at a time, as it may be hours long.
            let range = start(peaks.len())..start(peaks.len() + 1);
            let samples = file.read(range.clone());
            length += samples.len() as u64;
            let loudest = |max: f32, [left, right]: &Stereo| max.max(left.abs()).max(right.abs());
            if !samples.is_empty() {
                let peak = samples.iter().fold(0.0, loudest);
                peaks.push((peak * 255.0).round() as u8);
            }
            if (samples.len() as u64) < range.end - range.start {
                break;
            }
        }
        Ok(Self {
            duration: length as f64 / rate,
            peaks,
        })
    }
}

/// Those of files that have been looked at, and when they were changed last.
#[derive(Default)]
pub struct Waveforms(Mutex<HashMap<PathBuf, (SystemTime, Arc<Waveform>)>>);

impl Waveforms {
    fn get(&self, path: &Path) -> Result<Arc<Waveform>, String> {
        let modified = fs::metadata(path).and_then(|file| file.modified());
        let modified = modified.map_err(|error| error.to_string())?;
        // One at a time, so that this leaves the computer to the show.
        let mut known = self.0.lock().unwrap();
        if let Some((when, waveform)) = known.get(path)
            && *when == modified
        {
            return Ok(waveform.clone());
        }
        let waveform = Arc::new(Waveform::read(path)?);
        if known.len() >= MAX_WAVEFORMS {
            known.clear();
        }
        known.insert(path.into(), (modified, waveform.clone()));
        Ok(waveform)
    }
}

/// The waveform of a track of the show.
#[tauri::command(async)]
pub fn waveform(state: tauri::State<State>, file: String) -> Result<Arc<Waveform>, String> {
    let path = {
        let open = state.open.lock().unwrap();
        let session = &open.as_ref().ok_or("no project is open")?.session;
        let show = session.show();
        if !show.tracks.tracks.iter().any(|track| track.file == file) {
            return Err("it is not in the show".into());
        }
        session.project().join(&file)
    };
    state.waveforms.get(&path)
}

#[cfg(test)]
mod tests {
    use iridian_audio::wav;

    use super::*;
    use crate::fixtures::tests::open;

    #[test]
    fn what_is_on_the_timeline_is_listed() {
        let (_dir, session) = open(
            "import { at, between, fixture, tempo, track, transport } from '@iridian-dmx/sdk'
import { RgbPar } from '@iridian-dmx/fixtures-generic'
const par = fixture(RgbPar, { id: 'par', patch: '1.1', mode: '3ch' })
transport.frameRate = 30
transport.marker('chorus', 8)
transport.tempoMap([{ at: 0, bpm: 120 }, { at: 4, bpm: 60 }])
tempo.beatsPerBar = 3
at(1.5, () => transport.pause())
between({ bar: 2 }, transport.markers.chorus, () => par.dimmer.set(1))
track('song.wav', { start: 2 })",
        );
        let timeline = TimelineView::from(&*session.show());
        let timeline = serde_json::to_value(timeline).unwrap();
        assert_eq!(timeline["events"][0]["time"], 1.5);
        assert_eq!(timeline["events"][0]["timecode"], "00:00:01:15");
        assert_eq!(timeline["events"][0]["location"]["line"], 8);
        assert_eq!(timeline["events"][1]["time"], 1.5);
        assert_eq!(timeline["events"][1]["end"], 8.0);
        assert_eq!(timeline["markers"][0]["name"], "chorus");
        assert_eq!(timeline["markers"][0]["location"]["line"], 5);
        assert_eq!(timeline["tempo"]["changes"][1]["beat"], 8.0);
        assert_eq!(timeline["tempo"]["beatsPerBar"], 3);
        assert_eq!(timeline["tracks"][0]["file"], "song.wav");
        assert_eq!(timeline["tracks"][0]["start"], 2.0);
    }

    #[test]
    fn waveforms_show_how_loud_files_are() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.wav");
        // Silent for a second, and then loud on the right for half of one.
        let mut samples = vec![[0.0, 0.0]; 44_100];
        samples.extend(vec![[0.0, -0.5]; 22_050]);
        wav::write(&path, 44_100, &samples).unwrap();
        let waveforms = Waveforms::default();
        let waveform = waveforms.get(&path).unwrap();
        assert_eq!(waveform.duration, 1.5);
        assert_eq!(waveform.peaks.len(), 75);
        assert!(waveform.peaks[..50].iter().all(|peak| *peak == 0));
        assert!(waveform.peaks[50..].iter().all(|peak| *peak >= 127));
        assert!(Arc::ptr_eq(&waveform, &waveforms.get(&path).unwrap()));
        assert!(waveforms.get(&dir.path().join("other.wav")).is_err());
    }
}
