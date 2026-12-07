//! Runs the program, and compares what the examples output with snapshots.
//!
//! After an intended change, update the snapshots with `INSTA_UPDATE=always cargo test`.

use std::{
    fs::{self, File},
    path::Path,
    process::{Command, Output},
};

use iridian_show::offline::Recording;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");

fn run(project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_iridian"))
        .arg("run")
        .arg(project)
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).unwrap()
}

#[test]
fn the_examples_output_what_they_should() {
    for entry in fs::read_dir(EXAMPLES).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let output = run(&path, &["--offline", "--until", "500ms"]);
            assert!(output.status.success(), "{}", text(&output.stderr));
            let name = path.file_name().unwrap().to_str().unwrap();
            insta::assert_snapshot!(name, text(&output.stdout));
        }
    }
}

#[test]
fn recordings_can_be_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("out.bin");
    let example = Path::new(EXAMPLES).join("first-light");
    let record = ["--record", file.to_str().unwrap()];
    let output = run(
        &example,
        &[&["--offline", "--until", "500ms"], &record[..]].concat(),
    );
    assert!(output.status.success());
    let recording = Recording::read(File::open(&file).unwrap()).unwrap();
    assert_eq!(recording.to_string(), text(&output.stdout));
    assert_eq!(recording.frames.len(), 23);
    let last = recording.frames.last().unwrap();
    assert_eq!(last.time.as_millis(), 500);
    assert_eq!(last.universes[0].slots[0], 128);
}

#[test]
fn errors_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["--offline"]);
    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("iridian.json: not found"));

    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("iridian.json"), r#"{ "name": "x" }"#).unwrap();
    let main = "console.warn('hi')\nthrow new Error('oops')";
    fs::write(dir.path().join("src/main.ts"), main).unwrap();
    let output = run(dir.path(), &["--offline"]);
    assert!(!output.status.success());
    assert_eq!(
        text(&output.stderr),
        "warning: src/main.ts:1:9: hi\nerror: src/main.ts:2:7: Error: oops\n"
    );
    assert_eq!(text(&output.stdout), "");

    let output = run(dir.path(), &["--offline", "--until", "1x"]);
    assert!(text(&output.stderr).contains("unknown unit"));
    assert!(!run(dir.path(), &[]).status.success());
}
