//! Shows the UI effects and cue stacks, and plays them.

use iridian_core::{
    playback::{PlaybackCommand, StackStatus},
    transport::{ClockSignal, ClockSource, TransportStatus},
};
use iridian_show::Session;
use serde::Serialize;

use crate::{
    programmer::{self, ProgrammedView},
    state::State,
};

#[derive(Clone, Default, PartialEq, Serialize)]
pub struct PlaybackView {
    /// Rounded to a tenth.
    bpm: f64,
    /// In the order of the code.
    effects: Vec<EffectView>,
    stacks: Vec<StackView>,
    /// What is set by hand.
    programmer: Vec<ProgrammedView>,
    transport: TransportView,
}

#[derive(Clone, Default, PartialEq, Serialize)]
struct TransportView {
    source: ClockSource,
    timecode: String,
    /// In seconds.
    position: f64,
    playing: bool,
    signal: ClockSignal,
    /// The section that is played over and over, from and to, in seconds.
    looped: Option<(f64, f64)>,
}

impl From<&TransportStatus> for TransportView {
    fn from(status: &TransportStatus) -> Self {
        Self {
            source: status.source,
            timecode: status.timecode().to_string(),
            position: status.position,
            playing: status.playing,
            signal: status.signal,
            looped: status.looped,
        }
    }
}

#[derive(Clone, PartialEq, Serialize)]
struct EffectView {
    name: String,
    running: bool,
    /// How far it has faded in, from 0 to 1.
    level: f32,
}

#[derive(Clone, PartialEq, Serialize)]
struct StackView {
    name: String,
    /// The names of its cues.
    cues: Vec<String>,
    current: Option<String>,
    next: Option<String>,
    /// How much of the last fade is over, from 0 to 1.
    progress: f32,
}

impl PlaybackView {
    pub fn of(session: &Session) -> Self {
        let moment = session.playback();
        let show = session.show();
        let effects = moment.playback.effects.iter();
        let effects = effects
            .filter(|effect| !effect.hidden)
            .map(|effect| EffectView {
                name: effect.name.to_string(),
                running: effect.running,
                level: effect.level,
            });
        let stacks = moment.playback.stacks.iter().map(|status| {
            // It may be of another version of the show, for a moment.
            let stack = show
                .cue_stacks
                .iter()
                .find(|stack| stack.name == status.name);
            let cues = stack.iter().flat_map(|stack| &stack.cues);
            StackView::new(status, cues.map(|cue| cue.name.to_string()).collect())
        });
        Self {
            bpm: (moment.bpm * 10.0).round() / 10.0,
            effects: effects.collect(),
            stacks: stacks.collect(),
            programmer: programmer::view(&show, &moment.playback.programmer),
            transport: (&moment.transport).into(),
        }
    }
}

impl StackView {
    fn new(status: &StackStatus, cues: Vec<String>) -> Self {
        Self {
            name: status.name.to_string(),
            cues,
            current: status.current.as_deref().map(Into::into),
            next: status.next.as_deref().map(Into::into),
            progress: status.progress,
        }
    }
}

/// Starts or stops an effect, has a cue stack go, and so on.
#[tauri::command]
pub fn play(state: tauri::State<State>, command: PlaybackCommand) {
    if let Some(open) = &*state.open.lock().unwrap() {
        open.session.play(command);
    }
}
