//! The values of controls. They outlive the code that declares them.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

use iridian_core::{
    ControlDeclaration, ControlKey, ControlKind, Surfaces,
    control::{ButtonMode, ControlInput, ControlValue},
};
use iridian_project::SavedState;
use iridian_script::{Inbox, Input};

/// All controls, and where what is done to them goes.
#[derive(Default)]
pub struct Controls(Mutex<State>);

#[derive(Default)]
struct State {
    /// Which load the surfaces are from.
    generation: u64,
    surfaces: Arc<Surfaces>,
    /// The positions of controls that have a value.
    positions: HashMap<ControlKey, usize>,
    /// Nothing until there is code.
    inbox: Option<Inbox>,
    /// Includes those of controls that are gone, as they may come back.
    values: HashMap<ControlKey, Kept>,
    /// When buttons were pressed or let go of that the code does not know of yet, in moves.
    presses: VecDeque<(ControlKey, u64, bool)>,
    /// Goes up whenever a control is moved from outside the code.
    moves: u64,
    /// Goes up whenever any value changes.
    changes: u64,
}

struct Kept {
    value: ControlValue,
    /// When it was last moved, in moves.
    moved: u64,
    /// When it last changed, in changes.
    changed: u64,
    /// Whether anyone has moved it since it got its default. If not, the code can give it another.
    touched: bool,
    /// Whether it is kept between launches.
    saved: bool,
}

/// How many presses of buttons wait for new code, if what is running has stopped.
const MOST_PRESSES: usize = 1000;

/// What has changed about controls.
#[derive(Debug, PartialEq)]
pub struct ControlChanges {
    /// Which load this is about.
    pub generation: u64,
    /// What to ask for changes since next time.
    pub now: u64,
    /// All surfaces, if they are other than before.
    pub surfaces: Option<Arc<Surfaces>>,
    /// By the position of the control.
    pub values: Vec<(usize, ControlValue)>,
}

impl Controls {
    /// What new code starts with: the values that controls have now, and how often any has changed.
    /// It is told of what changes later.
    pub fn snapshot(&self) -> (HashMap<ControlKey, ControlValue>, u64) {
        let state = self.0.lock().unwrap();
        let touched = state.values.iter().filter(|(_, kept)| kept.touched);
        let values = touched.map(|(key, kept)| (key.clone(), kept.value.clone()));
        (values.collect(), state.changes)
    }

    /// Has controls start with what was saved.
    pub fn restore(&self, saved: &SavedState) {
        let mut state = self.0.lock().unwrap();
        for (surface, controls) in &saved.controls {
            for (id, value) in controls {
                // A later version may have more kinds of them.
                let Ok(value) = serde_json::from_value(value.clone()) else {
                    continue;
                };
                let key = ControlKey {
                    surface: surface.clone(),
                    id: id.clone(),
                };
                let kept = Kept {
                    value,
                    moved: 0,
                    changed: 0,
                    touched: true,
                    saved: true,
                };
                state.values.insert(key, kept);
            }
        }
    }

    /// Goes up whenever any value changes.
    pub fn changes(&self) -> u64 {
        self.0.lock().unwrap().changes
    }

    /// What is to be kept between launches.
    pub fn to_save(&self) -> SavedState {
        let state = self.0.lock().unwrap();
        let mut saved = SavedState::default();
        for (key, kept) in &state.values {
            if kept.saved && kept.touched {
                let controls = saved.controls.entry(key.surface.clone()).or_default();
                let value = serde_json::to_value(&kept.value).expect("values are valid JSON");
                controls.insert(key.id.clone(), value);
            }
        }
        saved
    }

    /// The code has been replaced.
    ///
    /// `values` are those that it has started with, by the position of the control, and `changes`
    /// is how often values had changed by the time that it started to load. `restart` is whether
    /// the code before has stopped by itself.
    pub fn commit(
        &self,
        generation: u64,
        surfaces: Arc<Surfaces>,
        values: Vec<Option<ControlValue>>,
        changes: u64,
        inbox: Inbox,
        restart: bool,
    ) {
        let mut state = self.0.lock().unwrap();
        state.generation = generation;
        state.positions.clear();
        for (i, (control, value)) in surfaces.controls.iter().zip(values).enumerate() {
            if !control.kind.is_operable() {
                continue;
            }
            let key = surfaces.key(control);
            state.positions.insert(key.clone(), i);
            let Some(value) = value else { continue };
            match state.values.get(&key) {
                // The code does not know that yet.
                Some(kept) if kept.changed > changes => {
                    if let Some(value) = control.kind.accept(&kept.value) {
                        let seq = kept.moved;
                        let input = ControlInput::Set { value };
                        inbox.push(Input::Control {
                            control: i,
                            seq,
                            input,
                        });
                    } else {
                        state.put(key.clone(), value, None);
                    }
                }
                Some(kept) => {
                    let touched =
                        kept.touched && start_value(control, Some(kept.value.clone())).is_some();
                    state.put(key.clone(), value, None);
                    state.values.get_mut(&key).expect("just put").touched = touched;
                }
                None => state.put(key.clone(), value, None),
            }
            if let Some(kept) = state.values.get_mut(&key) {
                // Nobody can hold a button for that long.
                let flash = ControlKind::Button {
                    mode: ButtonMode::Flash,
                    default: false,
                };
                kept.saved = control.persist && control.kind != flash;
            }
        }
        for (key, seq, pressed) in std::mem::take(&mut state.presses) {
            // Pressing it may be what has stopped the code. It must not be held forever, though.
            if restart && pressed {
                continue;
            }
            if let Some(&control) = state.positions.get(&key) {
                let input = ControlInput::Press { pressed };
                inbox.push(Input::Control {
                    control,
                    seq,
                    input,
                });
            }
        }
        state.surfaces = surfaces;
        state.inbox = Some(inbox);
    }

    /// Someone has moved a control or pressed a button.
    pub fn operate(&self, key: &ControlKey, input: ControlInput) {
        let mut state = self.0.lock().unwrap();
        let Some(&i) = state.positions.get(key) else {
            return;
        };
        state.moves += 1;
        let seq = state.moves;
        let input = match input {
            ControlInput::Set { value } => {
                let Some(value) = state.surfaces.controls[i].kind.accept(&value) else {
                    return;
                };
                state.put(key.clone(), value.clone(), Some(seq));
                state.touch(key);
                ControlInput::Set { value }
            }
            // What it does is up to the code.
            ControlInput::Press { pressed } => {
                if let Some(kept) = state.values.get_mut(key) {
                    kept.moved = seq;
                }
                if state.presses.len() == MOST_PRESSES {
                    state.presses.pop_front();
                }
                state.presses.push_back((key.clone(), seq, pressed));
                input
            }
        };
        if let Some(inbox) = &state.inbox {
            inbox.push(Input::Control {
                control: i,
                seq,
                input,
            });
        }
    }

    /// The code has changed values. `seen` is the last time that a control was moved that it knows
    /// of. What it says about controls that were moved later is out of date, and it will know better
    /// in the next frame.
    pub fn changed_by_code(&self, generation: u64, seen: u64, values: &[(usize, ControlValue)]) {
        let mut state = self.0.lock().unwrap();
        if state.generation != generation {
            return;
        }
        while state.presses.front().is_some_and(|press| press.1 <= seen) {
            state.presses.pop_front();
        }
        for (i, value) in values {
            let surfaces = state.surfaces.clone();
            let Some(control) = surfaces.controls.get(*i) else {
                continue;
            };
            let key = surfaces.key(control);
            let moved = state.values.get(&key).map_or(0, |kept| kept.moved);
            if moved <= seen {
                state.put(key.clone(), value.clone(), None);
                state.touch(&key);
            }
        }
    }

    /// What has changed, given what is known already: a generation, and a number of changes.
    pub fn changes_since(&self, generation: u64, changes: u64) -> ControlChanges {
        let state = self.0.lock().unwrap();
        let all = state.generation != generation;
        let mut values = Vec::new();
        if all || state.changes != changes {
            for (key, &i) in &state.positions {
                if let Some(kept) = state.values.get(key)
                    && (all || kept.changed > changes)
                {
                    values.push((i, kept.value.clone()));
                }
            }
        }
        values.sort_by_key(|(i, _)| *i);
        ControlChanges {
            generation: state.generation,
            now: state.changes,
            surfaces: all.then(|| state.surfaces.clone()),
            values,
        }
    }

    /// The value of a control.
    pub fn value(&self, control: &ControlKey) -> Option<ControlValue> {
        let state = self.0.lock().unwrap();
        state.positions.get(control)?;
        state.values.get(control).map(|kept| kept.value.clone())
    }
}

impl State {
    /// `moved` is when, if this is because it was moved.
    fn put(&mut self, key: ControlKey, value: ControlValue, moved: Option<u64>) {
        let kept = self.values.get(&key);
        let same = kept.is_some_and(|kept| kept.value == value);
        if !same {
            self.changes += 1;
        }
        let changed = match kept {
            Some(kept) if same => kept.changed,
            _ => self.changes,
        };
        let kept = Kept {
            value,
            moved: moved.or(kept.map(|kept| kept.moved)).unwrap_or(0),
            changed,
            touched: kept.is_some_and(|kept| kept.touched),
            saved: kept.is_some_and(|kept| kept.saved),
        };
        self.values.insert(key, kept);
    }

    fn touch(&mut self, key: &ControlKey) {
        if let Some(kept) = self.values.get_mut(key)
            && !kept.touched
        {
            kept.touched = true;
            self.changes += 1;
        }
    }
}

/// What a control starts with: the value that it had before, if that still makes sense.
pub fn start_value(
    control: &ControlDeclaration,
    kept: Option<ControlValue>,
) -> Option<ControlValue> {
    let kept = kept.filter(|_| control.persist);
    kept.and_then(|value| control.kind.accept(&value))
}
