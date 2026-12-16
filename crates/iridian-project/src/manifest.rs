//! `iridian.json` and its machine-local overrides.

use std::{
    fs, io,
    path::{Component, Path},
};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::{InputsConfig, OutputConfig};

pub const MANIFEST_FILE: &str = "iridian.json";
pub const LOCAL_FILE: &str = ".iridian/local.json";

/// An Iridian project.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(title = "Iridian project")]
pub struct Manifest {
    #[serde(rename = "$schema", default)]
    _schema: Option<String>,
    /// The show's name.
    pub name: String,
    /// The versions of the SDK that the project works with, such as `^1.0.0`.
    #[serde(default)]
    pub sdk: Option<String>,
    /// The module that is run first.
    #[serde(default = "default_entry")]
    pub entry: String,
    /// Frames per second.
    #[serde(default = "default_frame_rate")]
    #[schemars(range(min = 1, max = 200))]
    pub frame_rate: f64,
    /// Where DMX is sent.
    #[serde(default)]
    pub outputs: Vec<OutputConfig>,
    /// What the show is controlled with.
    #[serde(default)]
    pub inputs: InputsConfig,
    /// Extra sources of fixture definitions.
    #[serde(default)]
    pub fixture_libraries: Vec<Value>,
    /// `outputs` as it is written.
    #[serde(skip)]
    pub outputs_json: Vec<Value>,
    /// Whether the outputs come from this machine's overrides.
    #[serde(skip)]
    pub outputs_overridden: bool,
    /// Whether control values are kept between launches.
    #[serde(default = "default_persist_state")]
    pub persist_state: bool,
    /// How songs are analysed.
    #[serde(default)]
    pub analysis: AnalysisConfig,
}

/// How songs are analysed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalysisConfig {
    /// A program that analyses a song instead of Iridian: it prints the analysis as JSON on stdout.
    /// Either a command for the shell, such as `python3 tools/analyse.py {file}`, or the program and
    /// its arguments, such as `["python3", "tools/analyse.py", "{file}"]`. `{file}` is the path of
    /// the audio, and the command runs in the project's folder. Iridian asks before it first runs.
    #[serde(default)]
    pub provider: Option<ProviderCommand>,
}

/// A command that analyses songs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ProviderCommand {
    Shell(String),
    Program(Vec<String>),
}

impl ProviderCommand {
    /// As it is written, to show to the user.
    pub fn describe(&self) -> String {
        match self {
            Self::Shell(command) => command.clone(),
            Self::Program(parts) => parts.join(" "),
        }
    }
}

fn default_entry() -> String {
    "src/main.ts".into()
}

fn default_frame_rate() -> f64 {
    44.0
}

fn default_persist_state() -> bool {
    true
}

/// What is wrong with a manifest, in terms that its author can act on.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {message}")]
pub struct ManifestError {
    /// Relative to the project.
    pub file: &'static str,
    pub message: String,
}

impl Manifest {
    /// Reads a project's manifest, with its local overrides applied.
    pub fn load(project: &Path) -> Result<Self, ManifestError> {
        Self::from_files(|file| read_text(project, file))
    }

    /// Likewise, if the text of each file is known.
    pub fn from_texts<'a>(text: impl Fn(&str) -> Option<&'a str>) -> Result<Self, ManifestError> {
        Self::from_files(|file| Ok(text(file).map(Into::into)))
    }

    fn from_files(
        read: impl Fn(&'static str) -> Result<Option<String>, ManifestError>,
    ) -> Result<Self, ManifestError> {
        let read = |file| read(file)?.map(|text| parse(file, &text)).transpose();
        let mut value = match read(MANIFEST_FILE)? {
            Some(value) => value,
            None => {
                return Err(error(
                    MANIFEST_FILE,
                    "not found. Every Iridian project has this file",
                ));
            }
        };
        let manifest = Self::from_value(&value, MANIFEST_FILE)?;
        match read(LOCAL_FILE)? {
            Some(local) => {
                let outputs_overridden = local.get("outputs").is_some();
                merge(&mut value, local);
                // The manifest was valid on its own, so this is about the overrides.
                let manifest = Self::from_value(&value, LOCAL_FILE)?;
                Ok(Self {
                    outputs_overridden,
                    ..manifest
                })
            }
            None => Ok(manifest),
        }
    }

    /// Changes one output in a project's manifest: `old` becomes `new`. Without `old`, it is added.
    /// Without `new`, it is removed.
    pub fn edit_output(
        project: &Path,
        index: usize,
        old: Option<&Value>,
        new: Option<Value>,
    ) -> Result<(), ManifestError> {
        if Self::load(project)?.outputs_overridden {
            return Err(error(LOCAL_FILE, "overrides the outputs. Edit it instead"));
        }
        let text = read_text(project, MANIFEST_FILE)?;
        let text = text.ok_or_else(|| error(MANIFEST_FILE, "not found"))?;
        let mut value = parse(MANIFEST_FILE, &text)?;
        let outputs = value
            .as_object_mut()
            .expect("checked when read")
            .entry("outputs")
            .or_insert_with(|| Value::Array(vec![]))
            .as_array_mut()
            .expect("checked when loaded");
        // The user decided on this by looking at the old value.
        if old.is_some() && outputs.get(index) != old {
            return Err(error(MANIFEST_FILE, "has changed meanwhile. Try again"));
        }
        match (old, new) {
            (Some(_), Some(new)) => outputs[index] = new,
            (Some(_), None) => drop(outputs.remove(index)),
            (None, Some(new)) => outputs.push(new),
            (None, None) => {}
        }
        Self::from_value(&value, MANIFEST_FILE)?;
        write(project, MANIFEST_FILE, &value)
            .map_err(|e| error(MANIFEST_FILE, format!("could not be saved: {e}")))
    }

    fn from_value(value: &Value, file: &'static str) -> Result<Self, ManifestError> {
        let mut manifest: Self = serde_path_to_error::deserialize(value).map_err(|e| {
            let path = e.path().to_string();
            match path.as_str() {
                "." => error(file, e.inner()),
                path => error(file, format!("{path}: {}", e.inner())),
            }
        })?;
        manifest.check().map_err(|message| error(file, message))?;
        let outputs = value.get("outputs").and_then(Value::as_array);
        manifest.outputs_json = outputs.cloned().unwrap_or_default();
        Ok(manifest)
    }

    fn check(&self) -> Result<(), String> {
        if !(1.0..=200.0).contains(&self.frame_rate) {
            let rate = self.frame_rate;
            return Err(format!("frameRate: must be between 1 and 200, not {rate}"));
        }
        let inside = |c| matches!(c, Component::Normal(_) | Component::CurDir);
        if self.entry.is_empty() || !Path::new(&self.entry).components().all(inside) {
            return Err(format!(
                "entry: must be a path inside the project, not {:?}",
                self.entry
            ));
        }
        for (i, output) in self.outputs.iter().enumerate() {
            output
                .check()
                .map_err(|message| format!("outputs[{i}]: {message}"))?;
        }
        self.inputs.check()
    }
}

fn error(file: &'static str, message: impl ToString) -> ManifestError {
    let message = message.to_string();
    ManifestError { file, message }
}

/// Reads a file, if it exists.
fn read_text(project: &Path, file: &'static str) -> Result<Option<String>, ManifestError> {
    match fs::read_to_string(project.join(file)) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(file, format!("could not be read: {e}"))),
    }
}

/// Reads a JSON object.
fn parse(file: &'static str, text: &str) -> Result<Value, ManifestError> {
    // The message says which line and column.
    let value: Value = serde_json::from_str(text).map_err(|e| error(file, e))?;
    if !value.is_object() {
        return Err(error(file, "must contain an object, in curly braces"));
    }
    Ok(value)
}

/// Replaces a file by renaming, so that nobody reads it half-written.
fn write(project: &Path, file: &str, value: &Value) -> io::Result<()> {
    let path = project.join(file);
    let temp = project.join(format!(".{file}.tmp"));
    fs::write(&temp, serde_json::to_string_pretty(value)? + "\n")?;
    fs::rename(temp, path)
}

/// Applies a JSON Merge Patch (RFC 7396): objects are merged, `null` removes a key, and anything
/// else, including an array, is replaced.
fn merge(target: &mut Value, patch: Value) {
    let Value::Object(patch) = patch else {
        *target = patch;
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Default::default());
    }
    let target = target.as_object_mut().expect("made an object above");
    for (key, value) in patch {
        if value.is_null() {
            target.remove(&key);
        } else {
            merge(target.entry(key).or_insert(Value::Null), value);
        }
    }
}

/// Describes `iridian.json` to editors.
pub fn json_schema() -> Value {
    schemars::schema_for!(Manifest).to_value()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn load(manifest: &str, local: Option<&str>) -> Result<Manifest, ManifestError> {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(MANIFEST_FILE), manifest).unwrap();
        if let Some(local) = local {
            fs::create_dir(dir.path().join(".iridian")).unwrap();
            fs::write(dir.path().join(LOCAL_FILE), local).unwrap();
        }
        Manifest::load(dir.path())
    }

    fn load_error(manifest: &str) -> String {
        load(manifest, None).unwrap_err().to_string()
    }

    #[test]
    fn only_the_name_is_required() {
        let manifest = load(r#"{ "name": "My Show" }"#, None).unwrap();
        assert_eq!(manifest.name, "My Show");
        assert_eq!(manifest.entry, "src/main.ts");
        assert_eq!(manifest.frame_rate, 44.0);
        assert!(manifest.outputs.is_empty() && manifest.persist_state);
    }

    #[test]
    fn the_documented_examples_are_valid() {
        let outputs = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/guide/outputs.md"),
        )
        .unwrap();
        let example = outputs.split("```json\n").nth(1).unwrap();
        let example = example.split("```").next().unwrap();
        let manifest = load(&format!(r#"{{ "name": "x", {example} }}"#), None).unwrap();
        assert_eq!(manifest.outputs.len(), 5);
    }

    #[test]
    fn errors_say_what_is_wrong_and_where() {
        let dir = tempfile::tempdir().unwrap();
        let missing = Manifest::load(dir.path()).unwrap_err().to_string();
        assert!(missing.contains("iridian.json: not found"), "{missing}");

        for (manifest, expected) in [
            ("{\n  \"name\": \"x\"\n  \"entry\": 1\n}", "line 3"),
            ("[]", "must contain an object"),
            ("{}", "missing field `name`"),
            (
                r#"{ "name": "x", "framerate": 1 }"#,
                "unknown field `framerate`, expected one of",
            ),
            (r#"{ "name": 5 }"#, "name: invalid type"),
            (
                r#"{ "name": "x", "frameRate": 500 }"#,
                "frameRate: must be between 1 and 200, not 500",
            ),
            (
                r#"{ "name": "x", "entry": "../main.ts" }"#,
                "entry: must be a path inside the project",
            ),
            (
                r#"{ "name": "x", "outputs": [{ "type": "dmx" }] }"#,
                "outputs[0].type: unknown variant `dmx`, expected one of `artnet`, `sacn`",
            ),
            (
                r#"{ "name": "x", "outputs": [{ "type": "sacn", "universe": 1 }, { "type": "artnet", "universe": 1, "hots": "" }] }"#,
                "outputs[1]: unknown field `hots`, expected one of",
            ),
        ] {
            let error = load_error(manifest);
            assert!(error.starts_with("iridian.json: "), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn local_overrides_are_merged_on_top() {
        let manifest = r#"{ "name": "x", "frameRate": 30, "inputs": { "x": 1, "midi": { "a": "A", "b": { "match": "B" }, "c": "C" } },
            "outputs": [{ "type": "artnet", "universe": 1 }, { "type": "sacn", "universe": 2 }] }"#;
        let local = r#"{ "frameRate": null, "inputs": { "midi": { "a": null, "b": { "match": "X" } } },
            "outputs": [{ "type": "sacn", "universe": 5 }] }"#;
        let manifest = load(manifest, Some(local)).unwrap();
        assert_eq!(manifest.frame_rate, 44.0);
        assert_eq!(
            serde_json::from_value::<InputsConfig>(
                serde_json::json!({ "midi": { "b": { "match": "X" }, "c": "C" } })
            )
            .unwrap(),
            manifest.inputs,
        );
        assert_eq!(manifest.outputs.len(), 1);
    }

    #[test]
    fn outputs_can_be_edited() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(MANIFEST_FILE);
        let edit = |index, old: Option<Value>, new| {
            Manifest::edit_output(dir.path(), index, old.as_ref(), new)
        };
        let a = || serde_json::json!({ "type": "sacn", "universe": 1 });
        let b = || serde_json::json!({ "type": "artnet", "universes": "1-4", "host": "127.0.0.1" });
        fs::write(&path, r#"{ "name": "x", "entry": "src/a.ts" }"#).unwrap();
        edit(0, None, Some(a())).unwrap();
        edit(0, Some(a()), Some(b())).unwrap();
        // Keys stay in the order they were written.
        let expected = r#"{
  "name": "x",
  "entry": "src/a.ts",
  "outputs": [
    {
      "type": "artnet",
      "universes": "1-4",
      "host": "127.0.0.1"
    }
  ]
}
"#;
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        let changed = edit(0, Some(a()), None).unwrap_err().to_string();
        assert!(changed.contains("meanwhile"), "{changed}");
        let invalid = edit(0, Some(b()), Some(serde_json::json!({ "type": "sacn" })));
        assert!(invalid.unwrap_err().message.starts_with("outputs[0]"));
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);

        edit(0, Some(b()), None).unwrap();
        assert!(Manifest::load(dir.path()).unwrap().outputs.is_empty());

        fs::create_dir(dir.path().join(".iridian")).unwrap();
        fs::write(dir.path().join(LOCAL_FILE), r#"{ "outputs": [] }"#).unwrap();
        assert_eq!(edit(0, None, Some(a())).unwrap_err().file, LOCAL_FILE);
    }

    #[test]
    fn an_analysis_provider_is_a_command() {
        let manifest = load(
            r#"{ "name": "x", "analysis": { "provider": "python3 a.py {file}" } }"#,
            None,
        )
        .unwrap();
        let provider = manifest.analysis.provider.unwrap();
        assert_eq!(
            provider,
            ProviderCommand::Shell("python3 a.py {file}".into())
        );
        let manifest = load(
            r#"{ "name": "x", "analysis": { "provider": ["a", "{file}"] } }"#,
            None,
        )
        .unwrap();
        assert_eq!(manifest.analysis.provider.unwrap().describe(), "a {file}");
        assert_eq!(
            load(r#"{ "name": "x" }"#, None).unwrap().analysis.provider,
            None
        );
    }

    #[test]
    fn errors_in_overrides_name_that_file() {
        for local in ["{", r#"{ "frameRate": 0 }"#] {
            let error = load(r#"{ "name": "x" }"#, Some(local)).unwrap_err();
            assert_eq!(error.file, LOCAL_FILE);
        }
    }

    /// Run with `UPDATE_SCHEMA=1` to update the file.
    #[test]
    fn the_published_schema_is_up_to_date() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/sdk/iridian.schema.json");
        let schema = json_schema();
        if std::env::var_os("UPDATE_SCHEMA").is_some() {
            let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
            fs::write(&path, text).unwrap();
        }
        let published: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(published, schema, "run the tests with UPDATE_SCHEMA=1");
    }
}
