//! Converts whole libraries, if they are there. They are too large to be part of the repository:
//!
//! ```sh
//! IRIDIAN_CORPUS=~/open-fixture-library/fixtures cargo nextest run -p iridian-import --test corpus --no-capture
//! ```
//!
//! With `IRIDIAN_CORPUS_OUT`, the code goes into a project in that folder.

use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use iridian_import::{Import, ImportError, Plan};

#[test]
fn whole_libraries_can_be_converted() {
    let Some(folder) = env::var_os("IRIDIAN_CORPUS") else {
        return;
    };
    let out = env::var_os("IRIDIAN_CORPUS_OUT").map(PathBuf::from);
    let mut files = Vec::new();
    find(Path::new(&folder), &mut files);
    assert!(!files.is_empty(), "there are no files");
    let (mut converted, mut channels) = (0, 0);
    let mut attributes: BTreeMap<String, usize> = BTreeMap::new();
    let mut raw: BTreeMap<String, usize> = BTreeMap::new();
    let mut errors = Vec::new();
    let mut slowest = (Duration::ZERO, PathBuf::new());
    let mut perfect = 0;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for path in &files {
        let start = Instant::now();
        let result = Import::read(path);
        let time = start.elapsed();
        if time > slowest.0 {
            slowest = (time, path.clone());
        }
        let import = match result {
            Ok(import) => import,
            Err(ImportError::Redirect(_)) => continue,
            Err(error) => {
                errors.push(format!("{}: {error}", path.display()));
                continue;
            }
        };
        converted += 1;
        perfect += usize::from(import.notes.is_empty());
        for note in &import.notes {
            let kind = note.split_once(": ").map_or(&**note, |(_, rest)| rest);
            let kind = kind.split([',', ':', '\'']).next().unwrap_or_default();
            *kinds.entry(kind.into()).or_default() += 1;
        }
        for mode in import.definition.modes.values() {
            for channel in mode {
                channels += 1;
                if let Some(attribute) = channel.attribute {
                    *attributes.entry(attribute.to_string()).or_default() += 1;
                } else if mode.iter().any(|c| c.fine.as_ref() == Some(&channel.name)) {
                    *attributes.entry("(fine)".into()).or_default() += 1;
                } else {
                    *raw.entry(channel.name.clone()).or_default() += 1;
                }
            }
        }
        if let Some(out) = &out {
            let plan = Plan::new(&out.canonicalize().unwrap(), &import).unwrap();
            plan.write(&out.canonicalize().unwrap()).unwrap();
        }
    }
    let used: usize = attributes.values().sum();
    println!(
        "{} files, {converted} converted, {perfect} without notes",
        files.len()
    );
    println!("{channels} channels, {used} with attributes: {attributes:?}");
    let mut raw: Vec<_> = raw.into_iter().collect();
    raw.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    raw.truncate(60);
    println!("raw: {raw:?}");
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    kinds.truncate(40);
    println!("notes: {kinds:#?}");
    println!("slowest: {slowest:?}");
    println!("errors: {errors:#?}");
    assert!(errors.len() * 100 <= files.len(), "too many errors");
}

fn find(folder: &Path, files: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        let known = [".json", ".qxf", ".gdtf"];
        if path.is_dir() {
            find(&path, files);
        } else if known.iter().any(|end| name.ends_with(end)) && name != "manufacturers.json" {
            files.push(path);
        }
    }
}
