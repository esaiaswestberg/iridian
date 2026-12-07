//! What the SDK can call.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use iridian_core::{
    Location,
    show::{Command, Declarations, FixtureDeclaration, FixturePatch, Target, Write},
};
use iridian_fixtures::FixtureDefinition;

use crate::{LogEntry, LogLevel, error::locate};

struct Context {
    project: PathBuf,
    log: Arc<dyn Fn(LogEntry) + Send + Sync>,
    definitions: Vec<Arc<FixtureDefinition>>,
    fixtures: Vec<FixtureDeclaration>,
    commands: Vec<Command>,
    /// With the position of each in `values`.
    targets: HashMap<Target, u32>,
    values: Vec<TargetValue>,
}

struct TargetValue {
    target: Target,
    /// Nothing until it is set.
    value: Option<f64>,
    first_used_at: Option<Location>,
}

pub fn set_up(state: &mut OpState, project: &Path, log: Arc<dyn Fn(LogEntry) + Send + Sync>) {
    state.put(Context {
        project: project.into(),
        log,
        definitions: Vec::new(),
        fixtures: Vec::new(),
        commands: Vec::new(),
        targets: HashMap::new(),
        values: Vec::new(),
    });
}

/// What the script has declared so far.
pub fn take_declarations(state: &mut OpState) -> Declarations {
    let context = state.borrow_mut::<Context>();
    let values = context.values.iter().filter_map(|value| {
        Some(Write {
            target: value.target.clone(),
            value: value.value?,
            written_at: value.first_used_at.clone(),
        })
    });
    Declarations {
        values: values.collect(),
        fixtures: std::mem::take(&mut context.fixtures),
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
fn op_define_fixture(state: &mut OpState, #[string] json: &str) -> Result<u32, JsErrorBox> {
    let definition = FixtureDefinition::from_json(json);
    let definition = definition.map_err(|e| JsErrorBox::generic(e.to_string()))?;
    let definitions = &mut state.borrow_mut::<Context>().definitions;
    definitions.push(Arc::new(definition));
    Ok(definitions.len() as u32 - 1)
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
) {
    let context = state.borrow_mut::<Context>();
    let Some(definition) = context.definitions.get(definition as usize).cloned() else {
        return;
    };
    context.fixtures.push(FixtureDeclaration {
        id,
        definition,
        patch,
        declared_at: locate(&context.project, url, line.into(), column.into()),
    });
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
    let context = state.borrow_mut::<Context>();
    if let Some(index) = context.targets.get(&target) {
        return *index;
    }
    let index = context.values.len() as u32;
    context.targets.insert(target.clone(), index);
    context.values.push(TargetValue {
        target,
        value: None,
        first_used_at: locate(&context.project, url, line.into(), column.into()),
    });
    index
}

#[op2(fast)]
fn op_set_value(state: &mut OpState, #[smi] target: u32, value: f64) {
    if let Some(slot) = state
        .borrow_mut::<Context>()
        .values
        .get_mut(target as usize)
    {
        slot.value = Some(value);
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
        op_target,
        op_set_value,
        op_command
    ]
);
