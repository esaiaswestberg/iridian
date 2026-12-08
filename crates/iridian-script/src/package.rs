//! What packages say about themselves.

use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

use semver::{Version, VersionReq};
use serde_json::Value;

/// The version of the SDK that comes with Iridian.
static SDK: LazyLock<Version> = LazyLock::new(|| {
    let manifest = include_str!("../../../packages/sdk/package.json");
    let manifest: Value = serde_json::from_str(manifest).expect("it is valid");
    let version = manifest["version"].as_str().expect("it has a version");
    version.parse().expect("it is valid")
});

/// The `package.json` of a package.
pub struct Manifest(Value);

impl Manifest {
    /// That of the package in a folder. It is empty if there is none.
    pub fn read(package: &Path) -> Self {
        let text = std::fs::read_to_string(package.join("package.json")).ok();
        Self(
            text.and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// The module with its fixtures, if it is made for Iridian.
    pub fn fixtures(&self) -> Option<&str> {
        self.get("iridian")?.get("fixtures")?.as_str()
    }

    /// Checks that it works with this version of Iridian. The error is a message for people.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let Some(wanted) = self.get("iridian").and_then(|iridian| iridian.get("sdk")) else {
            return Ok(());
        };
        let fits = wanted.as_str().and_then(|range| matches(range, &SDK));
        match fits {
            Some(true) => Ok(()),
            Some(false) => Err(format!(
                "The package '{name}' needs version {} of Iridian's SDK, but this is {}. \
                 Install another version of it, or update Iridian",
                wanted.as_str().unwrap_or_default(),
                *SDK
            )),
            None => Err(format!(
                "The package '{name}' does not say which version of Iridian's SDK it needs. \
                 In its package.json, \"iridian.sdk\" must be a range of versions, such as \"^{}\"",
                *SDK
            )),
        }
    }
}

/// Whether a version is in a range, as npm writes these. Nothing if that is not one.
fn matches(range: &str, version: &Version) -> Option<bool> {
    let mut any = false;
    for part in range.split("||") {
        // A space means that both must be true. After an operator it means nothing.
        let mut joined = String::new();
        for word in part.split_whitespace() {
            let after_operator = joined.ends_with(['<', '>', '=', '^', '~']);
            if !joined.is_empty() && !after_operator {
                joined.push(',');
            }
            joined.push_str(word);
        }
        if joined.is_empty() {
            joined.push('*');
        }
        // A bare version means exactly that one.
        let comparators = joined.split(',').map(|comparator| {
            let exact = comparator.matches('.').count() == 2
                && comparator.starts_with(|c: char| c.is_ascii_digit())
                && !comparator.contains(['x', 'X', '*']);
            match exact {
                true => format!("={comparator}"),
                false if comparator.starts_with(|c: char| c.is_ascii_digit()) => {
                    // Such as `1` or `1.2`, which are the same as `1.x` and `1.2.x`.
                    match comparator.contains(['x', 'X', '*']) {
                        true => comparator.to_owned(),
                        false => format!("{comparator}.*"),
                    }
                }
                false => comparator.to_owned(),
            }
        });
        let comparators: Vec<_> = comparators.collect();
        let requirement: VersionReq = comparators.join(",").parse().ok()?;
        any |= requirement.matches(version);
    }
    Some(any)
}

/// Finds the model of a fixture that a module defines. If its path starts with a dot, it is from that module,
/// and has to be in the same project or package. Otherwise it is from the project, as it is.
pub fn find_model(project: &Path, module: Option<&Path>, model: &str) -> Result<String, String> {
    if !model.starts_with("./") && !model.starts_with("../") {
        return Ok(model.to_owned());
    }
    let outside = || format!("The model '{model}' must be in the same project or package");
    let folder = module.and_then(Path::parent).ok_or_else(outside)?;
    let path = crate::resolve::normalize(&folder.join(model));
    let root = root_of(project, folder).ok_or_else(outside)?;
    if !path.starts_with(&root) {
        return Err(outside());
    }
    // A link may lead elsewhere. If there is no file, that is said when it is shown.
    if let (Ok(real), Ok(root)) = (path.canonicalize(), root.canonicalize())
        && !real.starts_with(root)
    {
        return Err(outside());
    }
    Ok(crate::error::relative(project, &path))
}

/// The folder of the package that a folder is in, or that of the project.
fn root_of(project: &Path, folder: &Path) -> Option<PathBuf> {
    let in_project = folder.strip_prefix(project).is_ok_and(|path| {
        path.components()
            .all(|part| part.as_os_str() != "node_modules")
    });
    if in_project {
        return Some(project.into());
    }
    let mut above = folder.ancestors();
    let root = above.find(|folder| folder.join("package.json").is_file());
    root.map(Path::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_those_of_npm() {
        let version = Version::new(1, 4, 2);
        for (range, expected) in [
            ("^1.0.0", Some(true)),
            ("^1.5", Some(false)),
            ("~1.4.0", Some(true)),
            ("1.4.2", Some(true)),
            ("1.4.1", Some(false)),
            ("1.4", Some(true)),
            ("1", Some(true)),
            ("1.x", Some(true)),
            ("2.x", Some(false)),
            ("*", Some(true)),
            ("", Some(true)),
            (">=1.2.0 <2.0.0", Some(true)),
            (">= 1.2.0 < 1.4.0", Some(false)),
            ("^0.9.0 || ^1.0.0", Some(true)),
            ("^0.9.0 || ^2.0.0", Some(false)),
            ("latest", None),
            ("workspace:*", None),
        ] {
            assert_eq!(matches(range, &version), expected, "{range}");
        }
    }

    #[test]
    fn models_are_in_the_same_project_or_package() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap().join("show");
        let package = project.join("node_modules/@acme/fixtures");
        std::fs::create_dir_all(package.join("dist")).unwrap();
        std::fs::write(package.join("package.json"), "{}").unwrap();
        let find = |module: &Path, model| find_model(&project, Some(module), model);
        let own = project.join("fixtures/acme/spot.ts");
        assert_eq!(find(&own, "assets/a.glb").unwrap(), "assets/a.glb");
        assert_eq!(find(&own, "./a.glb").unwrap(), "fixtures/acme/a.glb");
        assert_eq!(find(&own, "../../a.glb").unwrap(), "a.glb");
        find(&own, "../../../a.glb").unwrap_err();
        let other = package.join("dist/index.js");
        let expected = "node_modules/@acme/fixtures/models/a.glb";
        assert_eq!(find(&other, "../models/a.glb").unwrap(), expected);
        find(&other, "../../a.glb").unwrap_err();
        find_model(&project, None, "./a.glb").unwrap_err();
        std::os::unix::fs::symlink("/etc/hosts", package.join("dist/link.glb")).unwrap();
        find(&other, "./link.glb").unwrap_err();
    }
}
