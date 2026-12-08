//! Finds the file that an import refers to.

use std::path::{Path, PathBuf};

use deno_core::ModuleSpecifier;
use serde_json::Value;

use crate::{builtin, package::Manifest};

const EXTENSIONS: [&str; 4] = ["ts", "js", "mts", "mjs"];

/// Resolves what a module imports. Errors are messages for the author.
pub fn resolve(
    project: &Path,
    specifier: &str,
    referrer: &ModuleSpecifier,
) -> Result<ModuleSpecifier, String> {
    if referrer.scheme() == builtin::SCHEME {
        return resolve_builtin(specifier, referrer);
    }
    let path = if let Some(rest) = specifier.strip_prefix("@fixtures/") {
        find_file(&project.join("fixtures").join(rest))
    } else if specifier.starts_with("./") || specifier.starts_with("../") {
        let referrer = referrer
            .to_file_path()
            .map_err(|()| format!("Cannot import '{specifier}' from {referrer}"))?;
        find_file(&referrer.parent().unwrap_or(project).join(specifier))
    } else if specifier.starts_with('/') || specifier.contains(':') {
        return Err(unsupported(specifier));
    } else {
        return resolve_package(specifier, referrer);
    };
    let path = path.ok_or_else(|| format!("Cannot find '{specifier}'"))?;
    file_url(&path)
}

/// Built-in modules import each other by relative path, without an extension.
fn resolve_builtin(specifier: &str, referrer: &ModuleSpecifier) -> Result<ModuleSpecifier, String> {
    let resolved = match builtin::package(specifier) {
        Some(url) => Some(url),
        None => referrer.join(&format!("{specifier}.ts")).ok(),
    };
    resolved
        .filter(|url| builtin::source(url).is_some())
        .ok_or_else(|| format!("Cannot find '{specifier}' in Iridian"))
}

fn unsupported(specifier: &str) -> String {
    if specifier.starts_with("node:") {
        format!("Cannot import '{specifier}': Node's modules are not available in Iridian")
    } else {
        format!("Cannot import '{specifier}': use a relative path or the name of a package")
    }
}

fn file_url(path: &Path) -> Result<ModuleSpecifier, String> {
    ModuleSpecifier::from_file_path(path)
        .map_err(|()| format!("Not an absolute path: {}", path.display()))
}

/// Finds a file from a path that may lack its extension.
fn find_file(path: &Path) -> Option<PathBuf> {
    let path = normalize(path);
    if path.is_file() {
        return Some(path);
    }
    let with_suffix = |suffix: &str| {
        let mut path = path.clone().into_os_string();
        path.push(suffix);
        PathBuf::from(path)
    };
    let added = EXTENSIONS.iter().map(|e| with_suffix(&format!(".{e}")));
    // TypeScript allows './x.js' to mean './x.ts'.
    let swapped = match path.extension().and_then(|e| e.to_str()) {
        Some("js") => Some(path.with_extension("ts")),
        Some("mjs") => Some(path.with_extension("mts")),
        _ => None,
    };
    let index = EXTENSIONS
        .iter()
        .map(|e| with_suffix(&format!("/index.{e}")));
    added.chain(swapped).chain(index).find(|p| p.is_file())
}

/// Removes `.` and `..`, so that each module has only one URL.
pub fn normalize(path: &Path) -> PathBuf {
    use std::path::Component::*;
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            CurDir => {}
            ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    result
}

/// Finds an npm package in the `node_modules` of the importing file's folder or one above it.
fn resolve_package(specifier: &str, referrer: &ModuleSpecifier) -> Result<ModuleSpecifier, String> {
    // These must match the app, so versions that are installed for their typings are never used.
    if let Some(url) = builtin::package(specifier) {
        return Ok(url);
    }
    // '@scope/name/a/b' is the package '@scope/name' and the subpath './a/b'.
    let parts = if specifier.starts_with('@') { 2 } else { 1 };
    let end = specifier
        .match_indices('/')
        .nth(parts - 1)
        .map_or(specifier.len(), |(i, _)| i);
    let (name, rest) = specifier.split_at(end);

    let referrer = referrer.to_file_path().unwrap_or_default();
    let package = referrer.ancestors().skip(1).find_map(|folder| {
        let package = folder.join("node_modules").join(name);
        package.is_dir().then_some(package)
    });
    let package = package.ok_or_else(|| {
        format!("Cannot find the package '{name}'. If it is not a typo, install it with npm")
    })?;
    // Follows links, so that a package finds its own dependencies.
    let package = package.canonicalize().unwrap_or(package);
    let manifest = Manifest::read(&package);
    manifest.check(name)?;
    let file = package_file(&package, &manifest, rest)
        .ok_or_else(|| format!("The package '{name}' has no module '{specifier}'"))?;
    file_url(&file)
}

/// The file for a subpath of a package, which is empty or starts with a slash.
fn package_file(package: &Path, manifest: &Manifest, subpath: &str) -> Option<PathBuf> {
    if subpath.is_empty()
        && let Some(fixtures) = manifest.fixtures()
    {
        let path = find_file(&package.join(fixtures))?;
        return path.starts_with(package).then_some(path);
    }
    if let Some(exports) = manifest.get("exports") {
        let target = export_target(exports, &format!(".{subpath}"))?;
        let path = normalize(&package.join(target));
        return (path.starts_with(package) && path.is_file()).then_some(path);
    }
    if !subpath.is_empty() {
        return find_file(&package.join(&subpath[1..]));
    }
    let main = ["module", "main"].iter().find_map(|key| manifest.get(key));
    let main = main.and_then(Value::as_str).unwrap_or("index");
    find_file(&package.join(main))
}

/// Looks up a subpath, such as `.` or `./a`, in a package's `exports`.
fn export_target(exports: &Value, subpath: &str) -> Option<String> {
    let map = match exports {
        Value::Object(map) if map.keys().any(|key| key.starts_with('.')) => map,
        // A single target is for the package itself.
        target if subpath == "." => return condition(target),
        _ => return None,
    };
    if let Some(target) = map.get(subpath) {
        return condition(target);
    }
    // Such as "./fixtures/*": "./dist/*.js". The most specific pattern counts.
    let matches = map.iter().filter_map(|(pattern, target)| {
        let (prefix, suffix) = pattern.split_once('*')?;
        let matched = subpath.strip_prefix(prefix)?.strip_suffix(suffix)?;
        Some((prefix.len(), target, matched))
    });
    let (_, target, matched) = matches.max_by_key(|(length, ..)| *length)?;
    Some(condition(target)?.replace('*', matched))
}

/// Chooses the variant of a package that suits Iridian: ES modules, without Node.
fn condition(target: &Value) -> Option<String> {
    match target {
        Value::String(path) => Some(path.clone()),
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "import" | "module" | "default"))
            .find_map(|(_, target)| condition(target)),
        Value::Array(targets) => targets.iter().find_map(condition),
        _ => None,
    }
}
