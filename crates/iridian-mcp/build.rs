//! Builds the guide for people and the guide for AI assistants into the server.

use std::{env, fs, path::Path};

fn main() {
    let crate_dir = env::var("CARGO_MANIFEST_DIR").expect("set by Cargo");
    let crate_dir = Path::new(&crate_dir);
    let mut entries = Vec::new();
    // Name in `iridian://docs/…`, folder.
    let folders = [
        ("guide", crate_dir.join("../../docs/guide")),
        ("ai", crate_dir.join("guide")),
    ];
    for (name, folder) in folders {
        println!("cargo:rerun-if-changed={}", folder.display());
        let mut files: Vec<_> = fs::read_dir(&folder)
            .unwrap_or_else(|e| panic!("{}: {e}", folder.display()))
            .map(|entry| entry.expect("readable").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
            .collect();
        files.sort();
        for file in files {
            println!("cargo:rerun-if-changed={}", file.display());
            let stem = file
                .file_stem()
                .expect("a file")
                .to_string_lossy()
                .into_owned();
            let path = file.canonicalize().expect("it exists");
            entries.push(format!(
                "    ({:?}, include_str!({:?})),",
                format!("{name}/{stem}"),
                path
            ));
        }
    }
    let code = format!(
        "/// Each page by its path, such as `guide/cues`, and its text.\npub static PAGES: &[(&str, &str)] = &[\n{}\n];\n",
        entries.join("\n")
    );
    let out = Path::new(&env::var("OUT_DIR").expect("set by Cargo")).join("pages.rs");
    fs::write(out, code).expect("OUT_DIR is writable");
}
