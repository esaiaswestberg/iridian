//! Type errors in a running show. What is sent goes to loopback.

mod common;

use std::{fs, path::Path, time::Duration};

use common::Rig;
use iridian_script::LogLevel;
use iridian_show::{SessionOptions, TypeChecker};

fn options() -> SessionOptions {
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/resources");
    let checker = TypeChecker::find(&resources)
        .expect("the compiler is missing: run `pnpm install` and `pnpm -r build`");
    SessionOptions {
        type_checker: Some(checker),
        ..SessionOptions::default()
    }
}

#[test]
fn type_errors_are_warnings() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = rig.open_with(options());
    rig.wait("output", |values| values[0] == 255);
    // This one runs. There is another in a file that is not used.
    rig.save_file("src/other.ts", "export const n: number = 'text'");
    rig.save(
        "const main = surface('Main')
const pick = main.select('Pick', { at: [0, 0], options: ['a', 'b'] })
if ((pick.value as 'a' | 'b') === 'c') console.log('never')
a.dimmer.set(0.2)",
    );
    rig.wait("the code to run anyway", |values| values[0] == 51);
    rig.wait("warnings", |_| rig.messages(LogLevel::Warn).len() == 2);
    let warnings = rig.messages(LogLevel::Warn);
    assert!(
        warnings[0].starts_with("src/main.ts:5:5: This comparison appears to be unintentional"),
        "{warnings:?}"
    );
    assert_eq!(
        warnings[1],
        "src/other.ts:1:14: Type 'string' is not assignable to type 'number'."
    );
    assert_eq!(session.script().type_errors, 2);
    assert_eq!(session.type_errors().len(), 2);

    // It is not mentioned again when it moves.
    rig.save_file("src/other.ts", "\n\nexport const n: number = 'text'");
    rig.save("a.dimmer.set(1)");
    rig.wait("new code", |values| values[0] == 255);
    rig.wait("one to be gone", |_| session.script().type_errors == 1);
    assert_eq!(rig.messages(LogLevel::Warn).len(), 2);
    assert_eq!(session.type_errors()[0].location.as_ref().unwrap().line, 3);

    fs::remove_file(rig.path().join("src/other.ts")).unwrap();
    rig.wait("all to be gone", |_| session.script().type_errors == 0);
    rig.wait("the good news", |_| {
        let messages = rig.messages(LogLevel::Info);
        messages.contains(&"There are no more type errors".into())
    });
}

#[test]
fn projects_get_what_editors_need() {
    let rig = Rig::new("a.dimmer.set(1)");
    let session = rig.open_with(options());
    rig.wait("output", |values| values[0] == 255);
    drop(session);
    let config = fs::read_to_string(rig.path().join("tsconfig.json")).unwrap();
    assert!(config.contains("./.iridian/tsconfig.json"));
    assert!(rig.path().join(".iridian/types/sdk/index.d.ts").exists());

    // One that is there already stays as it is.
    let mine = r#"{ "compilerOptions": { "module": "ESNext", "moduleResolution": "Bundler" }, "include": ["src"] }"#;
    rig.save_file("tsconfig.json", mine);
    let _session = rig.open_with(options());
    rig.wait("help", |_| {
        let warnings = rig.messages(LogLevel::Warn);
        warnings
            .iter()
            .any(|message| message.contains("\"extends\""))
    });
    let config = fs::read_to_string(rig.path().join("tsconfig.json")).unwrap();
    assert_eq!(config, mine);
}

#[test]
fn checking_types_does_not_delay_the_output() {
    let rig = Rig::new("a.dimmer.set(1)");
    let _session = rig.open_with(options());
    rig.wait("output", |values| values[0] == 255);
    for i in 0..10 {
        rig.save(&format!("a.dimmer.set(1); export const n: string = {i}"));
        rig.watch(Duration::from_millis(300));
    }
    assert!(!rig.messages(LogLevel::Warn).is_empty());
}
