//! What the SDK can call.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use deno_core::{ModuleSpecifier, OpState, op2, v8};
use deno_error::JsErrorBox;
use iridian_core::{
    ControlDeclaration, ControlKey, Location, StageElement, SurfaceDeclaration, Surfaces,
    analysis::{self, Analysis, SectionKind},
    audio::AudioFeatures,
    control::{ControlInput, ControlValue},
    generator::{Generated, Generator},
    layer::LayerDeclaration,
    playback::{Moment, PlaybackCommand},
    show::{
        Command, CueDeclaration, CueStackDeclaration, CueTiming, Declarations, EffectDeclaration,
        FixtureDeclaration, FixturePatch, GroupDeclaration, MidiDeclaration, Owner, Release,
        Setting, Target, Value, Write,
    },
    timeline::{EventActions, EventDeclaration},
    transport::{
        ClockSignal, ClockSource, MarkerDeclaration, TempoDeclaration, TempoSource, TimeInput,
        TrackDeclaration, TransportConfig,
    },
};
use iridian_fixtures::{
    AttributeKind, AttributeValue, Color, EmitterKind, FixtureDefinition, Slot, Strobe,
};

use crate::{
    FrameUpdate, Inbox, Input, LogEntry, LogLevel, MidiState, OscState,
    error::locate,
    generators::GeneratorSpec,
    package::find_model,
    watch::{FunctionInfo, FunctionKind, Watch},
};

struct Context {
    project: PathBuf,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
    watch: Arc<Watch>,
    /// The function to call in every frame.
    on_frame: Option<v8::Global<v8::Function>>,
    /// Whether the show has been declared.
    loaded: bool,
    definitions: Vec<Arc<FixtureDefinition>>,
    generators: Vec<Arc<Generator>>,
    fixtures: Vec<FixtureDeclaration>,
    groups: Vec<GroupDeclaration>,
    stage: Vec<StageElement>,
    layers: Vec<LayerDeclaration>,
    effects: Vec<EffectDeclaration>,
    cue_stacks: Vec<CueStackDeclaration>,
    events: Vec<EventDeclaration>,
    markers: Vec<MarkerDeclaration>,
    tempo_map: Vec<TempoDeclaration>,
    tracks: Vec<TrackDeclaration>,
    transport: TransportConfig,
    surfaces: Surfaces,
    /// By the position of the control.
    controls: Vec<ControlState>,
    kept: Arc<KeptValues>,
    midi_devices: Vec<MidiDeclaration>,
    midi: Arc<KnownMidi>,
    osc: Arc<KnownOsc>,
    audio: Arc<HeardAudio>,
    /// Whether OSC messages are to be received.
    uses_osc: bool,
    inbox: Inbox,
    /// The last input to a control that the script knows of.
    last_input: u64,
    /// The last message from a device or another app that it knows of.
    last_message: u64,
    commands: Vec<Command>,
    /// With the position of each in `values`.
    targets: HashMap<Target, u32>,
    /// What sets attributes, by the number that it has.
    owners: Vec<Owner>,
    /// The file that something was last in, with its URL.
    last_file: Option<(String, Location)>,
    values: Vec<TargetValue>,
    /// The numbers of those that have been set since the show was declared. In large shows, that is only a
    /// small part.
    dynamic: Vec<usize>,
    sent: Arc<SentValues>,
    now: Moment,
}

impl Context {
    /// Like the function. It is mostly the same file again.
    fn locate(&mut self, url: &str, line: u32, column: u32) -> Option<Location> {
        if let Some((last, location)) = &self.last_file
            && last == url
        {
            let file = location.file.clone();
            return Some(Location { file, line, column });
        }
        let location = locate(&self.project, url, line.into(), column.into())?;
        self.last_file = Some((url.into(), location.clone()));
        Some(location)
    }
}

/// Finds what a target was last sent with, by its number. Nothing until the show runs.
pub type SentValues = Mutex<Option<Box<dyn Fn(usize) -> Option<AttributeValue> + Send>>>;

/// The value that a control had before, if any.
pub type KeptValues =
    dyn Fn(&ControlKey, &ControlDeclaration) -> Option<ControlValue> + Send + Sync;

/// What is known of a MIDI device.
pub type KnownMidi = dyn Fn(&str) -> MidiState + Send + Sync;

/// The last OSC message to an address, if any.
pub type HeardAudio = dyn Fn() -> Arc<AudioFeatures> + Send + Sync;
pub type KnownOsc = dyn Fn(&str) -> Option<OscState> + Send + Sync;

struct ControlState {
    value: Option<ControlValue>,
    /// Whether there is something about it that nobody has been told.
    changed: bool,
}

struct TargetValue {
    target: Target,
    /// Nothing until it is set.
    value: Option<Value>,
    /// When it was released, if it has not been set since.
    released: Option<Release>,
    /// The value when the engine was last told.
    sent: Option<Value>,
    /// Whether it has been set or released since the show was declared.
    dynamic: bool,
    first_used_at: Option<Location>,
}

#[allow(clippy::too_many_arguments)]
pub fn set_up(
    state: &mut OpState,
    project: &Path,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
    watch: Arc<Watch>,
    kept: Arc<KeptValues>,
    midi: Arc<KnownMidi>,
    osc: Arc<KnownOsc>,
    audio: Arc<HeardAudio>,
    inbox: Inbox,
    sent: Arc<SentValues>,
    now: Moment,
) {
    state.put(Context {
        project: project.into(),
        log,
        watch,
        on_frame: None,
        loaded: false,
        definitions: Vec::new(),
        generators: Vec::new(),
        fixtures: Vec::new(),
        groups: Vec::new(),
        stage: Vec::new(),
        layers: Vec::new(),
        effects: Vec::new(),
        cue_stacks: Vec::new(),
        events: Vec::new(),
        markers: Vec::new(),
        tempo_map: Vec::new(),
        tracks: Vec::new(),
        transport: TransportConfig::default(),
        surfaces: Surfaces::default(),
        controls: Vec::new(),
        kept,
        midi_devices: Vec::new(),
        midi,
        osc,
        audio,
        uses_osc: false,
        inbox,
        last_input: 0,
        last_message: 0,
        commands: Vec::new(),
        targets: HashMap::new(),
        owners: Vec::new(),
        last_file: None,
        values: Vec::new(),
        dynamic: Vec::new(),
        sent,
        now,
    });
}

/// The function to call in every frame.
pub fn on_frame(state: &OpState) -> Option<v8::Global<v8::Function>> {
    state.borrow::<Context>().on_frame.clone()
}

/// The time of the frame that is computed next.
pub fn set_now(state: &mut OpState, now: &Moment) {
    state.borrow_mut::<Context>().now = now.clone();
}

/// Everything that has been referred to so far, in the order of the numbers it has.
pub fn targets(state: &OpState) -> Vec<Target> {
    let values = state.borrow::<Context>().values.iter();
    values.map(|value| value.target.clone()).collect()
}

/// What has changed since the script was loaded. `known` is how many targets there were the last
/// time.
pub fn take_update(state: &mut OpState, known: &mut usize, duration: Duration) -> FrameUpdate {
    let context = state.borrow_mut::<Context>();
    let mut values = Vec::new();
    // What was set first goes first, so that the same code always does the same.
    context.dynamic.sort_unstable();
    for i in context.dynamic.iter().copied() {
        let value = &mut context.values[i];
        if let Some(current) = &value.value {
            value.sent.clone_from(&value.value);
            let setting = Setting {
                value: current.clone(),
                released: value.released,
            };
            values.push((i, setting));
        }
    }
    let controls = context.controls.iter_mut().enumerate();
    let controls = controls.filter_map(|(i, control)| {
        std::mem::take(&mut control.changed).then_some((i, control.value.clone()?))
    });
    let controls = controls.collect();
    let new = context.values[*known..].iter();
    let new_targets = new.map(|value| value.target.clone()).collect();
    *known = context.values.len();
    FrameUpdate {
        new_targets,
        values,
        commands: std::mem::take(&mut context.commands),
        controls,
        last_input: context.last_input,
        last_message: context.last_message,
        duration,
    }
}

/// The values of controls, by their position.
pub fn take_controls(state: &mut OpState) -> Vec<Option<ControlValue>> {
    let controls = state.borrow_mut::<Context>().controls.iter_mut();
    let values = controls.map(|control| {
        control.changed = false;
        control.value.clone()
    });
    values.collect()
}

/// What the script has declared while loading.
pub fn take_declarations(state: &mut OpState) -> Declarations {
    let context = state.borrow_mut::<Context>();
    context.loaded = true;
    for value in &mut context.values {
        value.sent.clone_from(&value.value);
    }
    let values = context.values.iter().enumerate();
    let values = values.filter_map(|(number, value)| {
        Some(Write {
            number,
            target: value.target.clone(),
            value: value.value.clone()?,
            written_at: value.first_used_at.clone(),
        })
    });
    Declarations {
        values: values.collect(),
        fixtures: std::mem::take(&mut context.fixtures),
        groups: std::mem::take(&mut context.groups),
        stage: std::mem::take(&mut context.stage),
        layers: std::mem::take(&mut context.layers),
        effects: std::mem::take(&mut context.effects),
        cue_stacks: std::mem::take(&mut context.cue_stacks),
        events: std::mem::take(&mut context.events),
        markers: std::mem::take(&mut context.markers),
        tempo_map: std::mem::take(&mut context.tempo_map),
        tracks: std::mem::take(&mut context.tracks),
        transport: context.transport.clone(),
        surfaces: context.surfaces.clone(),
        midi: std::mem::take(&mut context.midi_devices),
        osc: context.uses_osc,
        commands: std::mem::take(&mut context.commands),
    }
}

#[op2(fast)]
fn op_log(
    state: &mut OpState,
    #[string] level: &str,
    #[string] message: String,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow::<Context>();
    let level = match level {
        "debug" => LogLevel::Debug,
        "warn" => LogLevel::Warn,
        "error" => LogLevel::Error,
        _ => LogLevel::Info,
    };
    (context.log)(LogEntry {
        level,
        message,
        location: locate(&context.project, url, line.into(), column.into()),
    });
}

/// Returns a number for a fixture definition, to declare fixtures with.
#[op2(fast)]
#[smi]
fn op_define_fixture(
    state: &mut OpState,
    #[string] json: &str,
    #[string] url: &str,
) -> Result<u32, JsErrorBox> {
    let definition = FixtureDefinition::from_json(json);
    let mut definition = definition.map_err(|e| JsErrorBox::generic(e.to_string()))?;
    let context = state.borrow_mut::<Context>();
    if let Some(model) = &mut definition.physical.model {
        let module = ModuleSpecifier::parse(url).ok();
        let module = module.and_then(|url| url.to_file_path().ok());
        *model = find_model(&context.project, module.as_deref(), model)
            .map_err(|message| JsErrorBox::generic(format!("{}: {message}", definition.name)))?;
    }
    context.definitions.push(Arc::new(definition));
    Ok(context.definitions.len() as u32 - 1)
}

#[op2]
fn op_declare_fixture(
    state: &mut OpState,
    #[string] id: String,
    #[smi] definition: u32,
    #[serde] patch: FixturePatch,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<(), JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded {
        let message = format!("Fixture '{id}' comes too late. Add fixtures while the code loads");
        return Err(JsErrorBox::generic(message));
    }
    let Some(definition) = context.definitions.get(definition as usize).cloned() else {
        return Ok(());
    };
    context.fixtures.push(FixtureDeclaration {
        id,
        definition,
        patch,
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
    Ok(())
}

/// Returns a number for a group, to add fixtures to it with.
#[op2(fast)]
#[smi]
fn op_declare_group(
    state: &mut OpState,
    #[string] name: String,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    let error = |message| Err(JsErrorBox::generic(message));
    if context.loaded {
        return error(format!(
            "Group '{name}' comes too late. Make groups while the code loads"
        ));
    }
    if let Some(other) = context.groups.iter().find(|group| group.name == name) {
        let at = other.declared_at.as_ref();
        let at = at.map_or(String::new(), |location| format!(", at {location}"));
        return error(format!("There is already a group named '{name}'{at}"));
    }
    context.groups.push(GroupDeclaration {
        name,
        members: Vec::new(),
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
    Ok(context.groups.len() as u32 - 1)
}

#[op2(fast)]
fn op_add_to_group(state: &mut OpState, #[smi] group: u32, #[string] fixture: String) {
    let groups = &mut state.borrow_mut::<Context>().groups;
    if let Some(group) = groups.get_mut(group as usize) {
        group.members.push(fixture);
    }
}

#[op2]
fn op_declare_layer(
    state: &mut OpState,
    #[serde] mut layer: LayerDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<(), JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded {
        return Err(JsErrorBox::generic(format!(
            "Layer '{}' comes too late. Make layers while the code loads",
            layer.name
        )));
    }
    layer.declared_at = locate(&context.project, url, line.into(), column.into());
    context.layers.push(layer);
    Ok(())
}

#[op2]
fn op_declare_effect(
    state: &mut OpState,
    #[serde] mut effect: EffectDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<(), JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    let error = |message| Err(JsErrorBox::generic(message));
    let name = &effect.name;
    if context.loaded {
        return error(format!(
            "Effect '{name}' comes too late. Make effects while the code loads"
        ));
    }
    if let Some(other) = context.effects.iter().find(|other| other.name == *name) {
        let at = other.declared_at.as_ref();
        let at = at.map_or(String::new(), |location| format!(", at {location}"));
        return error(format!("There is already an effect named '{name}'{at}"));
    }
    effect.declared_at = locate(&context.project, url, line.into(), column.into());
    context.effects.push(effect);
    Ok(())
}

/// Returns a number for a cue stack, to add cues to it with.
#[op2]
#[smi]
fn op_declare_cue_stack(
    state: &mut OpState,
    #[serde] mut stack: CueStackDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    let error = |message| Err(JsErrorBox::generic(message));
    let name = &stack.name;
    if context.loaded {
        return error(format!(
            "Cue stack '{name}' comes too late. Make cue stacks while the code loads"
        ));
    }
    if let Some(other) = context.cue_stacks.iter().find(|other| other.name == *name) {
        let at = other.declared_at.as_ref();
        let at = at.map_or(String::new(), |location| format!(", at {location}"));
        return error(format!("There is already a cue stack named '{name}'{at}"));
    }
    stack.declared_at = locate(&context.project, url, line.into(), column.into());
    context.cue_stacks.push(stack);
    Ok(context.cue_stacks.len() as u32 - 1)
}

/// Adds a cue to a stack. `releases` are the numbers of targets.
#[op2]
fn op_add_cue(
    state: &mut OpState,
    #[smi] stack: u32,
    #[serde] timing: CueTiming,
    #[serde] releases: Vec<usize>,
    #[serde] actions: Vec<PlaybackCommand>,
) {
    let context = state.borrow_mut::<Context>();
    let releases = releases.into_iter().filter_map(|i| context.values.get(i));
    let releases = releases.map(|value| value.target.clone()).collect();
    if let Some(stack) = context.cue_stacks.get_mut(stack as usize) {
        stack.cues.push(CueDeclaration {
            timing,
            releases,
            actions,
        });
    }
}

/// Returns a number for an event, to say what it does with.
#[op2]
#[smi]
fn op_declare_event(
    state: &mut OpState,
    #[serde] mut event: EventDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded {
        return Err(JsErrorBox::generic(
            "This comes too late. Call at() and between() while the code loads",
        ));
    }
    event.declared_at = locate(&context.project, url, line.into(), column.into());
    context.events.push(event);
    Ok(context.events.len() as u32 - 1)
}

#[op2]
fn op_declare_marker(
    state: &mut OpState,
    #[string] name: String,
    #[serde] time: TimeInput,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<(), JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.markers.iter().any(|other| other.name == name) {
        return Err(JsErrorBox::generic(format!(
            "There is already a marker named '{name}'"
        )));
    }
    context.markers.push(MarkerDeclaration {
        name,
        time,
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
    Ok(())
}

/// Says what the tempo is on the timeline. The last call counts.
#[op2]
fn op_declare_tempo_map(
    state: &mut OpState,
    #[serde] mut map: Vec<TempoDeclaration>,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow_mut::<Context>();
    let declared_at = locate(&context.project, url, line.into(), column.into());
    for tempo in &mut map {
        tempo.declared_at = declared_at.clone();
    }
    context.tempo_map = map;
}

#[op2]
fn op_declare_track(
    state: &mut OpState,
    #[serde] mut track: TrackDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow_mut::<Context>();
    track.declared_at = locate(&context.project, url, line.into(), column.into());
    context.tracks.push(track);
}

/// Like `op_declare_track`, with the analysis of the song, which it returns for the SDK. Nothing if there is
/// none yet. Throws if there is one that is wrong.
#[op2]
#[serde]
fn op_declare_song(
    state: &mut OpState,
    #[serde] mut track: TrackDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<Option<SongInfo>, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    track.declared_at = locate(&context.project, url, line.into(), column.into());
    let path = analysis::path_for(&track.file);
    let inside = std::path::Path::new(&path).components().all(|part| {
        matches!(
            part,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    });
    if !inside {
        return Err(JsErrorBox::type_error(format!(
            "A song must be a path in the project, such as 'assets/song.wav', not '{}'",
            track.file
        )));
    }
    let text = match std::fs::read_to_string(context.project.join(&path)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            track.analysis = Some(Err(format!(
                "There is no analysis of '{}' yet. It goes in '{path}'",
                track.file
            )));
            context.tracks.push(track);
            return Ok(None);
        }
        Err(error) => {
            return Err(JsErrorBox::generic(format!(
                "{path} could not be read: {error}"
            )));
        }
    };
    let found = serde_json::from_str::<Analysis>(&text)
        .map_err(|error| error.to_string())
        .and_then(|analysis| analysis.check().map(|()| analysis));
    let analysis = found.map_err(|error| JsErrorBox::generic(format!("{path}: {error}")))?;
    if let Some(was) = &analysis.audio {
        let now = analysis::fingerprint(&context.project.join(&track.file));
        if now.is_ok_and(|now| now != *was) {
            (context.log)(LogEntry {
                level: LogLevel::Warn,
                message: format!(
                    "'{}' has changed since it was analysed, so its bars and sections may be off. Analyse it again",
                    track.file
                ),
                location: track.declared_at.clone(),
            });
        }
    }
    let info = SongInfo::from(&analysis);
    track.analysis = Some(Ok(Arc::new(analysis)));
    context.tracks.push(track);
    Ok(Some(info))
}

/// What the SDK knows of a song. Matches `SongInfo` in packages/sdk/src/bridge.ts.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SongInfo {
    duration: Option<f64>,
    sections: Vec<SectionInfo>,
    /// Values per second.
    level_rate: f64,
    levels: BTreeMap<String, Vec<f32>>,
    hits: BTreeMap<String, Vec<f64>>,
}

#[derive(serde::Serialize)]
struct SectionInfo {
    start: f64,
    end: Option<f64>,
    kind: Option<&'static str>,
    name: Option<String>,
    label: String,
    confidence: Option<f64>,
}

impl From<&Analysis> for SongInfo {
    fn from(analysis: &Analysis) -> Self {
        let sections = analysis.sections().into_iter().map(|placed| SectionInfo {
            start: placed.start,
            end: placed.end,
            kind: placed.section.kind.map(SectionKind::name),
            name: placed.section.name.clone(),
            label: placed.label(),
            confidence: placed.section.confidence,
        });
        let levels = analysis.levels.as_ref();
        Self {
            duration: analysis.end(),
            sections: sections.collect(),
            level_rate: levels.map_or(1.0, |levels| levels.rate),
            levels: levels
                .map(|levels| {
                    let curves = levels.curves.iter();
                    curves
                        .map(|(name, curve)| (name.clone(), curve.values()))
                        .collect()
                })
                .unwrap_or_default(),
            hits: analysis.hits.clone(),
        }
    }
}

#[op2]
fn op_declare_stage(
    state: &mut OpState,
    #[serde] mut element: StageElement,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow_mut::<Context>();
    element.declared_at = locate(&context.project, url, line.into(), column.into());
    context.stage.push(element);
}

/// Says what an event does.
#[op2]
fn op_set_event(state: &mut OpState, #[smi] event: u32, #[serde] actions: EventActions) {
    if let Some(event) = state.borrow_mut::<Context>().events.get_mut(event as usize) {
        event.actions = actions;
    }
}

/// Says what the transport follows. The last call counts.
#[op2]
fn op_declare_transport(state: &mut OpState, #[serde] transport: TransportConfig) {
    state.borrow_mut::<Context>().transport = transport;
}

/// Returns a number for a surface, to add controls to it with.
#[op2]
#[smi]
#[allow(clippy::too_many_arguments)]
fn op_declare_surface(
    state: &mut OpState,
    #[string] name: String,
    #[smi] columns: u32,
    #[smi] rows: u32,
    #[string] color: Option<String>,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    let error = |message| Err(JsErrorBox::generic(message));
    if context.loaded {
        return error(format!(
            "Surface '{name}' comes too late. Make surfaces while the code loads"
        ));
    }
    let surfaces = &mut context.surfaces.surfaces;
    if let Some(other) = surfaces.iter().find(|surface| surface.name == name) {
        let at = other.declared_at.as_ref();
        let at = at.map_or(String::new(), |location| format!(", at {location}"));
        return error(format!("There is already a surface named '{name}'{at}"));
    }
    surfaces.push(SurfaceDeclaration {
        name,
        grid: [columns, rows],
        color,
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
    Ok(surfaces.len() as u32 - 1)
}

/// Returns a number for a control.
#[op2]
#[smi]
fn op_declare_control(
    state: &mut OpState,
    #[serde] mut control: ControlDeclaration,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded {
        return Err(JsErrorBox::generic(format!(
            "'{}' comes too late. Add controls while the code loads",
            control.label
        )));
    }
    control.declared_at = locate(&context.project, url, line.into(), column.into());
    let kept = match context.surfaces.surfaces.is_empty() {
        true => None,
        false => (context.kept)(&context.surfaces.key(&control), &control),
    };
    context.controls.push(ControlState {
        value: kept.or_else(|| control.kind.default_value()),
        changed: false,
    });
    let controls = &mut context.surfaces.controls;
    controls.push(control);
    Ok(controls.len() as u32 - 1)
}

#[op2]
#[serde]
fn op_control_value(state: &mut OpState, #[smi] control: u32) -> Option<ControlValue> {
    let controls = &state.borrow::<Context>().controls;
    controls.get(control as usize)?.value.clone()
}

/// The script has changed a control.
#[op2]
fn op_set_control(state: &mut OpState, #[smi] control: u32, #[serde] value: ControlValue) {
    let controls = &mut state.borrow_mut::<Context>().controls;
    if let Some(control) = controls.get_mut(control as usize) {
        control.value = Some(value);
        control.changed = true;
    }
}

#[derive(serde::Serialize)]
struct MidiDevice {
    /// Stands for the device.
    number: usize,
    connected: bool,
    messages: Vec<Vec<u8>>,
}

#[op2]
#[serde]
fn op_declare_midi(
    state: &mut OpState,
    #[string] name: String,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<MidiDevice, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded {
        return Err(JsErrorBox::generic(format!(
            "midi('{name}') comes too late. Call it while the code loads"
        )));
    }
    let MidiState {
        connected,
        messages,
    } = (context.midi)(&name);
    context.midi_devices.push(MidiDeclaration {
        name,
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
    Ok(MidiDevice {
        number: context.midi_devices.len() - 1,
        connected,
        messages,
    })
}

/// Returns what there is to hear.
#[op2]
#[serde]
fn op_hear_audio(state: &mut OpState) -> AudioFeatures {
    let heard = (state.borrow::<Context>().audio)();
    AudioFeatures::clone(&heard)
}

/// Returns the last message to an address. Without one, it is about all of them.
#[op2]
#[serde]
fn op_declare_osc(
    state: &mut OpState,
    #[string] address: Option<String>,
) -> Result<Option<OscState>, JsErrorBox> {
    let context = state.borrow_mut::<Context>();
    if context.loaded && !context.uses_osc {
        return Err(JsErrorBox::generic(
            "This comes too late. Use osc() or osc.on() while the code loads",
        ));
    }
    context.uses_osc = true;
    Ok(address.and_then(|address| (context.osc)(&address)))
}

/// What has happened since this was last called.
#[op2]
#[serde]
fn op_take_inputs(state: &mut OpState) -> Vec<Input> {
    let context = state.borrow_mut::<Context>();
    let inputs = context.inbox.take();
    for input in &inputs {
        if let Input::Midi { seq, .. } | Input::Osc { seq, .. } = input {
            context.last_message = context.last_message.max(*seq);
        }
        let Input::Control {
            control,
            seq,
            input,
        } = input
        else {
            continue;
        };
        context.last_input = *seq;
        if let Some(control) = context.controls.get_mut(*control) {
            if let ControlInput::Set { value } = input {
                control.value = Some(value.clone());
            }
            // Even if the script leaves it at that, it may have said something else before.
            control.changed = true;
        }
    }
    inputs
}

/// Returns a number for a target, to set its value with. Looking targets up once makes setting them
/// cheap.
#[op2]
#[smi]
fn op_target(
    state: &mut OpState,
    #[serde] target: Target,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> u32 {
    add_target(state, target, url, line, column)
}

fn add_target(state: &mut OpState, target: Target, url: &str, line: u32, column: u32) -> u32 {
    let context = state.borrow_mut::<Context>();
    if let Some(index) = context.targets.get(&target) {
        return *index;
    }
    let first_used_at = context.locate(url, line, column);
    let index = context.values.len() as u32;
    context.targets.insert(target.clone(), index);
    context.values.push(TargetValue {
        target,
        value: None,
        released: None,
        sent: None,
        dynamic: false,
        first_used_at,
    });
    index
}

/// Returns a number for what sets attributes. It is the same for those that are equal.
#[op2]
#[smi]
fn op_owner(state: &mut OpState, #[serde] owner: Owner) -> u32 {
    let owners = &mut state.borrow_mut::<Context>().owners;
    let position = owners.iter().position(|other| *other == owner);
    position.unwrap_or_else(|| {
        owners.push(owner);
        owners.len() - 1
    }) as u32
}

/// Like `op_target`, but faster, for an attribute. `cell` is negative if it is one of the whole fixture.
#[allow(clippy::too_many_arguments)]
#[op2(fast)]
#[smi]
fn op_attribute_target(
    state: &mut OpState,
    #[smi] owner: u32,
    #[string] fixture: String,
    #[smi] cell: i32,
    #[string] attribute: &str,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> Result<u32, JsErrorBox> {
    let owner = state
        .borrow::<Context>()
        .owners
        .get(owner as usize)
        .cloned();
    let target = Target::Attribute {
        owner: owner.unwrap_or_default(),
        fixture,
        cell: usize::try_from(cell).ok(),
        attribute: attribute.parse().map_err(JsErrorBox::generic)?,
    };
    Ok(add_target(state, target, url, line, column))
}

/// Sets a target to a number. What it means depends on the target, and so does whether there is a
/// second one. See `encode` in packages/sdk/src/attribute.ts.
#[op2(fast)]
fn op_set_value(state: &mut OpState, #[smi] target: u32, a: f64, b: f64) {
    set(state, target, |target| {
        let kind = match target {
            Target::Attribute { attribute, .. } => attribute.kind(),
            Target::Parameter { attribute, .. } => {
                attribute.map_or(AttributeKind::Scalar, |attribute| attribute.kind())
            }
            Target::FixtureChannel { .. } | Target::UniverseChannel { .. } => {
                // `as` clamps.
                return Value::Channel(a.round() as u8);
            }
        };
        Value::Attribute(attribute_value(kind, a, b))
    });
}

/// The value that numbers of the SDK stand for.
pub fn attribute_value(kind: AttributeKind, a: f64, b: f64) -> AttributeValue {
    let number = a as f32;
    match kind {
        AttributeKind::Scalar => AttributeValue::Scalar(number),
        AttributeKind::Angle => AttributeValue::Angle(number),
        AttributeKind::Strobe => AttributeValue::Strobe(match a {
            OPEN => Strobe::Open,
            CLOSED => Strobe::Closed,
            _ => Strobe::Hertz(number.max(0.0)),
        }),
        AttributeKind::Slot => AttributeValue::Slot(Slot {
            index: a as u16,
            shake: (!b.is_nan()).then_some(b as f32),
        }),
        AttributeKind::Action => AttributeValue::Action((a >= 0.0).then_some(a as u16)),
        AttributeKind::Color => AttributeValue::Color(Color::new([number; 3])),
    }
}

const OPEN: f64 = -1.0;
const CLOSED: f64 = -2.0;

#[op2(fast)]
fn op_set_color(state: &mut OpState, #[smi] target: u32, r: f64, g: f64, b: f64) {
    let color = Color::new([r, g, b].map(|part| part as f32));
    set(state, target, |_| {
        Value::Attribute(AttributeValue::Color(color))
    });
}

/// Adds the level of an emitter to a colour that has just been set.
#[op2(fast)]
fn op_set_emitter(state: &mut OpState, #[smi] target: u32, #[smi] emitter: u32, level: f64) {
    let slot = state
        .borrow_mut::<Context>()
        .values
        .get_mut(target as usize);
    if let Some(slot) = slot
        && let Some(Value::Attribute(AttributeValue::Color(color))) = &mut slot.value
        && let Some(emitter) = EmitterKind::ALL.get(emitter as usize)
    {
        color.emitters.set(*emitter, level as f32);
    }
}

/// Returns a number for a generator, to set targets to it with.
#[op2(fast)]
#[smi]
fn op_generator(state: &mut OpState, #[string] json: &str) -> Result<u32, JsErrorBox> {
    let spec: GeneratorSpec =
        serde_json::from_str(json).map_err(|e| JsErrorBox::generic(e.to_string()))?;
    let generators = &mut state.borrow_mut::<Context>().generators;
    generators.push(Arc::new(spec.into()));
    Ok(generators.len() as u32 - 1)
}

/// Sets a target to a generator, with its place among all that are.
#[op2(fast)]
fn op_set_generator(
    state: &mut OpState,
    #[smi] target: u32,
    #[smi] generator: u32,
    #[smi] index: u32,
    #[smi] count: u32,
) {
    let generators = &state.borrow::<Context>().generators;
    if let Some(generator) = generators.get(generator as usize).cloned() {
        set(state, target, |_| {
            Value::Generated(Generated {
                generator,
                index,
                count,
            })
        });
    }
}

fn set(state: &mut OpState, target: u32, value: impl FnOnce(&Target) -> Value) {
    let context = state.borrow_mut::<Context>();
    if let Some(slot) = context.values.get_mut(target as usize) {
        slot.value = Some(value(&slot.target));
        slot.released = None;
        if context.loaded && !std::mem::replace(&mut slot.dynamic, true) {
            context.dynamic.push(target as usize);
        }
    }
}

/// Says that nothing sets a target any more, at a time. The value that it has fades out. Both are in
/// seconds.
#[op2(fast)]
fn op_release(state: &mut OpState, #[smi] target: u32, at: f64, fade: f64) {
    let context = state.borrow_mut::<Context>();
    if let Some(slot) = context.values.get_mut(target as usize) {
        match context.loaded {
            // It has never been sent.
            false => slot.value = None,
            true => {
                slot.released.get_or_insert(Release { at, fade });
                if !std::mem::replace(&mut slot.dynamic, true) {
                    context.dynamic.push(target as usize);
                }
            }
        }
    }
}

/// The value that a target was last sent with, as numbers like those it is set to. Empty if it has
/// none. A colour is followed by the levels of its emitters, with NaN for none.
#[op2]
#[serde]
fn op_output(state: &mut OpState, #[smi] target: u32) -> Vec<f64> {
    let context = state.borrow::<Context>();
    let sent = context.sent.lock().unwrap();
    let sent = sent.as_ref().and_then(|find| find(target as usize));
    let last = || {
        let value = context.values.get(target as usize)?;
        value.sent.clone().filter(|_| value.released.is_none())
    };
    let Some(value) = sent.map(Value::Attribute).or_else(last) else {
        return Vec::new();
    };
    let value = match value {
        Value::Channel(value) => return vec![value.into()],
        Value::Attribute(value) => value,
        // It is not known yet.
        Value::Generated(_) => return Vec::new(),
    };
    match value {
        AttributeValue::Scalar(value) | AttributeValue::Angle(value) => vec![value.into()],
        AttributeValue::Strobe(Strobe::Open) => vec![OPEN],
        AttributeValue::Strobe(Strobe::Closed) => vec![CLOSED],
        AttributeValue::Strobe(Strobe::Hertz(value)) => vec![value.into()],
        AttributeValue::Slot(slot) => vec![slot.index.into()],
        AttributeValue::Action(action) => vec![action.map_or(-1.0, Into::into)],
        AttributeValue::Color(color) => {
            let levels = EmitterKind::ALL.map(|e| color.emitters.get(e).unwrap_or(f32::NAN));
            let all = color.rgb.into_iter().chain(levels);
            all.map(Into::into).collect()
        }
    }
}

/// Registers the SDK's function that is called in every frame.
#[op2]
fn op_on_frame(state: &mut OpState, #[scoped] function: v8::Global<v8::Function>) {
    state.borrow_mut::<Context>().on_frame = Some(function);
}

/// A target is now set by a function.
#[op2(fast)]
fn op_set_function(
    state: &mut OpState,
    #[smi] target: u32,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow_mut::<Context>();
    let location = context.locate(url, line, column);
    let Some(value) = context.values.get(target as usize) else {
        return;
    };
    let info = FunctionInfo {
        kind: FunctionKind::Sets(value.target.to_string()),
        location,
    };
    context.watch.add_function(target, info);
}

/// Returns a number for a function that is called when something happens.
#[op2(fast)]
#[smi]
fn op_callback(
    state: &mut OpState,
    #[string] what: String,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) -> u32 {
    let context = state.borrow::<Context>();
    context.watch.add_callback(FunctionInfo {
        kind: FunctionKind::Callback(what),
        location: locate(&context.project, url, line.into(), column.into()),
    })
}

#[op2(fast)]
fn op_forget(state: &mut OpState, #[smi] callback: u32) {
    state.borrow::<Context>().watch.forget(callback);
}

/// The function for a target or a callback is about to be called. Negative if it is something else.
#[op2(fast)]
fn op_begin(state: &mut OpState, #[smi] target: i32) {
    state.borrow::<Context>().watch.begin(target.into());
}

/// Reports what the function for a target or a callback has thrown.
#[op2(fast)]
fn op_function_failed(
    state: &mut OpState,
    #[smi] target: u32,
    #[string] message: &str,
    #[string] url: &str,
    #[smi] line: u32,
    #[smi] column: u32,
) {
    let context = state.borrow::<Context>();
    let thrown_at = locate(&context.project, url, line.into(), column.into());
    let Some(function) = context.watch.function(target.into()) else {
        return;
    };
    (context.log)(LogEntry {
        level: LogLevel::Error,
        message: function.failed(message),
        location: thrown_at.or(function.location),
    });
}

/// Matches `Moment` in packages/sdk/src/bridge.ts.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct MomentInfo {
    time: f64,
    beat: f64,
    bpm: f64,
    tempo_source: TempoSource,
    declared_bpm: Option<f32>,
    applied: u64,
    effects: Vec<EffectInfo>,
    stacks: Vec<StackInfo>,
    link_peers: u64,
    transport: TransportInfo,
}

#[derive(serde::Serialize)]
struct TransportInfo {
    source: ClockSource,
    position: f64,
    timecode: String,
    playing: bool,
    signal: ClockSignal,
    fired: u64,
    recent: Vec<String>,
    tracks: Vec<TrackInfo>,
}

#[derive(serde::Serialize)]
struct TrackInfo {
    file: Arc<str>,
    start: f64,
}

#[derive(serde::Serialize)]
struct StackInfo {
    name: String,
    current: Option<String>,
    used: Vec<String>,
    steps: u64,
    recent: Vec<String>,
}

#[derive(serde::Serialize)]
struct EffectInfo {
    name: String,
    running: bool,
    active: bool,
    time: f64,
    beat: f64,
}

/// The time of the frame that is being computed.
#[op2]
#[serde]
fn op_now(state: &mut OpState) -> MomentInfo {
    let now = &state.borrow::<Context>().now;
    let effects = now.playback.effects.iter().map(|effect| EffectInfo {
        name: effect.name.to_string(),
        running: effect.running,
        active: effect.running || effect.level > 0.0,
        time: effect.time,
        beat: effect.beat,
    });
    let stacks = now.playback.stacks.iter().map(|stack| StackInfo {
        name: stack.name.to_string(),
        current: stack.current.as_deref().map(Into::into),
        used: stack.used.iter().map(|name| name.to_string()).collect(),
        steps: stack.steps,
        recent: stack.recent.iter().map(|name| name.to_string()).collect(),
    });
    MomentInfo {
        time: now.time.as_secs_f64(),
        beat: now.beat,
        bpm: now.bpm,
        tempo_source: now.tempo_source,
        declared_bpm: now.declared_bpm,
        applied: now.applied.seq,
        effects: effects.collect(),
        stacks: stacks.collect(),
        link_peers: now.link_peers,
        transport: TransportInfo {
            source: now.transport.source,
            position: now.transport.position,
            timecode: now.transport.timecode().to_string(),
            playing: now.transport.playing,
            signal: now.transport.signal,
            fired: now.transport.fired,
            recent: now
                .transport
                .recent
                .iter()
                .map(|name| name.to_string())
                .collect(),
            tracks: now
                .transport
                .tracks
                .iter()
                .map(|(file, start)| TrackInfo {
                    file: file.clone(),
                    start: *start,
                })
                .collect(),
        },
    }
}

#[op2]
fn op_command(state: &mut OpState, #[serde] command: Command) {
    state.borrow_mut::<Context>().commands.push(command);
}

deno_core::extension!(
    iridian,
    ops = [
        op_log,
        op_define_fixture,
        op_declare_fixture,
        op_declare_group,
        op_add_to_group,
        op_declare_layer,
        op_declare_effect,
        op_declare_cue_stack,
        op_add_cue,
        op_declare_event,
        op_set_event,
        op_declare_marker,
        op_declare_song,
        op_declare_tempo_map,
        op_declare_stage,
        op_declare_track,
        op_declare_transport,
        op_declare_surface,
        op_declare_control,
        op_control_value,
        op_set_control,
        op_declare_midi,
        op_declare_osc,
        op_hear_audio,
        op_take_inputs,
        op_target,
        op_owner,
        op_attribute_target,
        op_set_value,
        op_set_color,
        op_set_emitter,
        op_generator,
        op_set_generator,
        op_release,
        op_output,
        op_on_frame,
        op_set_function,
        op_callback,
        op_forget,
        op_begin,
        op_function_failed,
        op_now,
        op_command
    ]
);
