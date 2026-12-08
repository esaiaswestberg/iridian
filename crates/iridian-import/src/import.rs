//! Fixtures from other programs' libraries, on their way into a project.

use std::{fmt, fs, io, path::Path};

use iridian_fixtures::{DefinitionError, FixtureDefinition};
use iridian_project::files::{self, Saved};

use crate::{
    code::{self, GenerateError},
    ofl, qlc,
};

/// Where a fixture comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Library {
    /// A definition in Iridian's own format, as JSON.
    Json,
    /// The Open Fixture Library.
    Ofl,
    /// QLC+.
    Qlc,
}

impl Library {
    /// The folder for its fixtures.
    fn folder(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Ofl => "ofl",
            Self::Qlc => "qlc",
        }
    }
}

/// A fixture that has been converted.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub library: Library,
    pub definition: FixtureDefinition,
    /// Where exactly it comes from, and its licence, if that is known.
    pub origin: Vec<String>,
    /// What could not be converted.
    pub notes: Vec<String>,
}

/// What is known from where a file of the Open Fixture Library is.
struct OflKeys {
    manufacturer: String,
    name: String,
    fixture: String,
}

impl OflKeys {
    /// In a copy of the library, there is a file with the names of manufacturers.
    fn find(path: &Path) -> Option<Self> {
        let path = path.canonicalize().ok()?;
        let folder = path.parent()?;
        let names = fs::read_to_string(folder.with_file_name("manufacturers.json")).ok()?;
        let names: serde_json::Value = serde_json::from_str(&names).ok()?;
        let manufacturer = folder.file_name()?.to_str()?.to_owned();
        let name = names.get(&manufacturer)?.get("name")?.as_str()?.to_owned();
        Some(Self {
            manufacturer,
            name,
            fixture: path.file_stem()?.to_str()?.to_owned(),
        })
    }

    fn origin(&self) -> ofl::Origin<'_> {
        ofl::Origin {
            manufacturer: &self.name,
            keys: Some((&self.manufacturer, &self.fixture)),
        }
    }
}

/// So many notes are in the code. They are all shown when importing.
const MAX_NOTES: usize = 30;

/// Larger files are something else. Those with 3D models have a few megabytes.
const MAX_SIZE: u64 = 100_000_000;

/// Why a file could not be imported.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("Could not read the file: {0}")]
    Read(#[from] io::Error),
    #[error("The file is too large")]
    TooLarge,
    #[error("This kind of file cannot be imported")]
    Unsupported,
    #[error("The file is damaged, or something else than it seems to be: {0}")]
    Damaged(String),
    #[error("This is just another name for {0}. Import that instead")]
    Redirect(String),
    #[error(transparent)]
    Invalid(#[from] DefinitionError),
    #[error(transparent)]
    Generate(#[from] GenerateError),
}

impl Import {
    /// Reads a file of any kind that is supported.
    pub fn read(path: &Path) -> Result<Self, ImportError> {
        let length = fs::metadata(path)?.len();
        if length > MAX_SIZE {
            return Err(ImportError::TooLarge);
        }
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        match &*extension.to_lowercase() {
            "json" => Self::from_json(&fs::read_to_string(path)?, path),
            "qxf" => qlc::convert(&fs::read(path)?),
            _ => Err(ImportError::Unsupported),
        }
    }

    fn from_json(json: &str, path: &Path) -> Result<Self, ImportError> {
        let value = serde_json::from_str(json).map_err(|e| ImportError::Damaged(e.to_string()))?;
        if ofl::is_ofl(&value) {
            let keys = OflKeys::find(path);
            return ofl::convert(json, keys.as_ref().map(OflKeys::origin));
        }
        Ok(Self {
            library: Library::Json,
            definition: FixtureDefinition::from_json(json)?,
            origin: vec![],
            notes: vec![],
        })
    }

    /// Where its code goes, from the project's folder.
    pub fn path(&self) -> String {
        let folder = self.library.folder();
        let manufacturer = code::file_name(&self.definition.manufacturer);
        let name = code::file_name(&self.definition.name);
        format!("fixtures/{folder}/{manufacturer}/{name}.ts")
    }

    /// Its code.
    pub fn code(&self) -> Result<String, GenerateError> {
        let mut about = self.origin.clone();
        if !self.notes.is_empty() {
            about.push(String::new());
            about.push("Not converted:".into());
            let notes = self.notes.iter().take(MAX_NOTES);
            about.extend(notes.map(|note| format!("- {note}")));
            if let Some(more @ 1..) = self.notes.len().checked_sub(MAX_NOTES) {
                about.push(format!("- and {more} more"));
            }
        }
        code::generate(&self.definition, &about)
    }
}

/// The code that importing something would write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// From the project's folder.
    pub path: String,
    /// What is there so far.
    pub before: Option<String>,
    pub after: String,
}

impl Plan {
    /// Only looks at the project, which must be a canonical path.
    pub fn new(project: &Path, import: &Import) -> Result<Self, PlanError> {
        let path = import.path();
        let before = match files::read(project, &path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(PlanError::Read(path, e)),
        };
        let after = import.code()?;
        Ok(Self {
            path,
            before,
            after,
        })
    }

    /// Whether there is a file that would be replaced by something else.
    pub fn overwrites(&self) -> bool {
        self.before.as_ref().is_some_and(|text| *text != self.after)
    }

    /// Writes the code, unless the file has changed since. So what is lost has been seen in the diff.
    pub fn write(&self, project: &Path) -> io::Result<Saved> {
        if self.before.as_ref() == Some(&self.after) {
            return Ok(Saved::Saved);
        }
        files::write(project, &self.path, self.before.as_deref(), &self.after)
    }

    /// How the file would change.
    pub fn diff(&self) -> impl fmt::Display {
        let before = self.before.as_deref().unwrap_or_default();
        let diff = similar::TextDiff::from_lines(before, &self.after);
        diff.unified_diff()
            .header(&self.path, &self.path)
            .to_string()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error(transparent)]
    Generate(#[from] GenerateError),
    #[error("Could not read {0}: {1}")]
    Read(String, io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import() -> Import {
        let json = r#"{ "name": "P 1", "manufacturer": "M/../x", "shape": "par", "modes": { "1": [{ "name": "x" }] } }"#;
        Import {
            library: Library::Json,
            definition: FixtureDefinition::from_json(json).unwrap(),
            origin: vec!["From a test".into()],
            notes: (0..32).map(|n| format!("Note {n}")).collect(),
        }
    }

    #[test]
    fn importing_again_changes_nothing_by_itself() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap();
        let plan = Plan::new(&project, &import()).unwrap();
        assert_eq!(plan.path, "fixtures/json/m-x/p-1.ts");
        assert!(!plan.overwrites());
        assert_eq!(plan.write(&project).unwrap(), Saved::Saved);
        assert!(plan.after.contains("// - Note 29\n// - and 2 more\n"));

        let file = project.join(&plan.path);
        let again = Plan::new(&project, &import()).unwrap();
        assert!(!again.overwrites());
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(again.write(&project).unwrap(), Saved::Saved);
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), before);

        fs::write(&file, plan.after.replace("'P 1'", "'Mine'")).unwrap();
        // Not what has been seen.
        assert_eq!(again.write(&project).unwrap(), Saved::Saved);
        assert_eq!(plan.write(&project).unwrap(), Saved::Conflict);
        let edited = Plan::new(&project, &import()).unwrap();
        assert!(edited.overwrites());
        let diff = edited.diff().to_string();
        assert!(
            diff.contains("-  name: 'Mine',\n+  name: 'P 1',\n"),
            "{diff}"
        );
        assert!(fs::read_to_string(&file).unwrap().contains("Mine"));
        assert_eq!(edited.write(&project).unwrap(), Saved::Saved);
        assert_eq!(fs::read_to_string(&file).unwrap(), plan.after);
    }
}
