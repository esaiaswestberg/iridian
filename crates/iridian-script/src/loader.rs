//! Loads modules and turns TypeScript into JavaScript.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

use deno_ast::{MediaType, ParseDiagnostic, diagnostics::Diagnostic};
use deno_core::{
    ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader, ModuleSource,
    ModuleSourceCode, ModuleSpecifier, ModuleType, ResolutionKind, error::ModuleLoaderError,
};
use deno_error::JsErrorBox;

use iridian_core::Location;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    ScriptError, builtin,
    error::{locate, relative},
    resolve::resolve,
};

/// JavaScript by module, with the source it was made from. Share it between loads to make reloading
/// fast.
#[derive(Clone, Default)]
pub struct TranspileCache(Arc<Mutex<HashMap<String, Transpiled>>>);

struct Transpiled {
    source: String,
    javascript: String,
}

/// All code that a script consists of, as it was when it was loaded. It can be loaded again even if
/// the files have changed since.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    /// The source of each module of the project, by URL.
    modules: HashMap<String, String>,
    /// What imports refer to, by the module that they are in.
    #[serde(with = "pairs")]
    imports: HashMap<(String, String), String>,
}

/// JSON can only have text as keys.
mod pairs {
    use super::*;

    type Imports = HashMap<(String, String), String>;

    pub fn serialize<S: Serializer>(imports: &Imports, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(imports)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Imports, D::Error> {
        let pairs = Vec::<((String, String), String)>::deserialize(deserializer)?;
        Ok(pairs.into_iter().collect())
    }
}

impl Code {
    /// The files that are part of it and inside a folder, by their paths from there.
    pub fn files(&self, folder: &Path) -> impl Iterator<Item = (String, &str)> {
        self.modules.iter().filter_map(move |(url, source)| {
            let path = ModuleSpecifier::parse(url).ok()?.to_file_path().ok()?;
            let path = path.strip_prefix(folder).ok()?.to_str()?;
            Some((path.to_owned(), source.as_str()))
        })
    }
}

pub struct Loader {
    project: PathBuf,
    cache: TranspileCache,
    /// What to load instead of the files.
    from: Option<Arc<Code>>,
    loaded: RefCell<Code>,
    /// The most recent problem, as V8 only carries its message.
    problem: RefCell<Option<ScriptError>>,
}

impl Loader {
    pub fn new(project: &Path, cache: TranspileCache, from: Option<Arc<Code>>) -> Rc<Self> {
        Rc::new(Self {
            project: project.into(),
            cache,
            from,
            loaded: RefCell::default(),
            problem: RefCell::default(),
        })
    }

    /// What has been loaded so far.
    pub fn code(&self) -> Code {
        self.loaded.borrow().clone()
    }

    pub fn take_problem(&self) -> Option<ScriptError> {
        self.problem.take()
    }

    fn fail<T>(&self, problem: ScriptError) -> Result<T, ModuleLoaderError> {
        let error = JsErrorBox::generic(problem.message.clone());
        self.problem.replace(Some(problem));
        Err(error)
    }

    fn javascript(&self, specifier: &ModuleSpecifier) -> Result<String, ModuleLoaderError> {
        let source = match builtin::source(specifier) {
            Some(source) => source.to_owned(),
            None => match self.read(specifier) {
                Ok(source) => {
                    let mut loaded = self.loaded.borrow_mut();
                    loaded.modules.insert(specifier.to_string(), source.clone());
                    source
                }
                Err(problem) => return self.fail(problem),
            },
        };
        let mut cache = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(specifier.as_str())
            && hit.source == source
        {
            return Ok(hit.javascript.clone());
        }
        let javascript = match transpile(specifier, &source) {
            Ok(javascript) => javascript,
            Err(error) => {
                drop(cache);
                return self.fail(self.describe(&error));
            }
        };
        let entry = Transpiled {
            source,
            javascript: javascript.clone(),
        };
        cache.insert(specifier.to_string(), entry);
        Ok(javascript)
    }

    fn read(&self, specifier: &ModuleSpecifier) -> Result<String, ScriptError> {
        let url = specifier.as_str();
        if let Some(source) = self.from.as_ref().and_then(|code| code.modules.get(url)) {
            return Ok(source.clone());
        }
        let path = specifier
            .to_file_path()
            .map_err(|()| ScriptError::new(format!("Cannot load {specifier}"), None))?;
        std::fs::read_to_string(&path).map_err(|e| {
            let file = relative(&self.project, &path);
            ScriptError::new(format!("Could not read {file}: {e}"), None)
        })
    }

    fn describe(&self, error: &TranspileError) -> ScriptError {
        let TranspileError::Parse(diagnostic) = error else {
            return ScriptError::new(error.to_string(), None);
        };
        let position = diagnostic.display_position();
        let location = locate(
            &self.project,
            diagnostic.specifier().as_str(),
            position.line_number as i64,
            position.column_number as i64,
        );
        ScriptError::new(format!("SyntaxError: {}", diagnostic.message()), location)
    }

    /// Finds the line that imports `imported`.
    fn import_location(&self, referrer: &ModuleSpecifier, imported: &str) -> Option<Location> {
        let source = self.read(referrer).ok()?;
        for (i, line) in source.lines().enumerate() {
            for quote in ['\'', '"', '`'] {
                if let Some(at) = line.find(&format!("{quote}{imported}{quote}")) {
                    let column = line[..at].chars().count() as i64 + 1;
                    let url = referrer.as_str();
                    return locate(&self.project, url, i as i64 + 1, column);
                }
            }
        }
        locate(&self.project, referrer.as_str(), 1, 1)
    }
}

impl ModuleLoader for Loader {
    fn resolve(
        &self,
        specifier: &str,
        referrer: &str,
        _: ResolutionKind,
    ) -> Result<ModuleSpecifier, ModuleLoaderError> {
        // Modules that Iridian itself asks for have no real referrer.
        let Ok(referrer) = ModuleSpecifier::parse(referrer) else {
            return ModuleSpecifier::parse(specifier).map_err(JsErrorBox::from_err);
        };
        let import = (referrer.to_string(), specifier.to_owned());
        let known = self
            .from
            .as_ref()
            .and_then(|code| code.imports.get(&import));
        let resolved = match known.and_then(|url| ModuleSpecifier::parse(url).ok()) {
            Some(url) => url,
            None => match resolve(&self.project, specifier, &referrer) {
                Ok(url) => url,
                Err(message) => {
                    let location = self.import_location(&referrer, specifier);
                    return self.fail(ScriptError::new(message, location));
                }
            },
        };
        let mut loaded = self.loaded.borrow_mut();
        loaded.imports.insert(import, resolved.to_string());
        Ok(resolved)
    }

    fn load(
        &self,
        specifier: &ModuleSpecifier,
        _: Option<&ModuleLoadReferrer>,
        _: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        ModuleLoadResponse::Sync(self.javascript(specifier).map(|javascript| {
            ModuleSource::new(
                ModuleType::JavaScript,
                ModuleSourceCode::String(javascript.into()),
                specifier,
                None,
            )
        }))
    }
}

#[derive(Debug, thiserror::Error)]
enum TranspileError {
    #[error(transparent)]
    Parse(#[from] ParseDiagnostic),
    #[error(transparent)]
    Emit(#[from] deno_ast::TranspileError),
}

/// Strips types. The result ends with a source map, which V8 stack traces are translated with.
fn transpile(specifier: &ModuleSpecifier, source: &str) -> Result<String, TranspileError> {
    let parsed = deno_ast::parse_module(deno_ast::ParseParams {
        specifier: specifier.clone(),
        text: source.into(),
        media_type: MediaType::from_specifier(specifier),
        capture_tokens: false,
        scope_analysis: false,
        maybe_syntax: None,
    })?;
    let emitted = parsed.transpile(
        &deno_ast::TranspileOptions::default(),
        &deno_ast::TranspileModuleOptions { module_kind: None },
        &deno_ast::EmitOptions {
            source_map: deno_ast::SourceMapOption::Inline,
            ..Default::default()
        },
    )?;
    Ok(emitted.into_source().text)
}
