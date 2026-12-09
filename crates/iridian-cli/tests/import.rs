//! Imports fixtures and uses them in projects.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use iridian_show::TypeChecker;

struct Project(tempfile::TempDir);

impl Project {
    fn new(main: &str) -> Self {
        let project = Self(tempfile::tempdir().unwrap());
        project.write("iridian.json", r#"{ "name": "x" }"#);
        project.write("src/main.ts", main);
        project
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn write(&self, file: &str, text: &str) -> PathBuf {
        let path = self.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path().join(file)).unwrap()
    }

    fn import(&self, file: &Path, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_iridian"));
        command.arg("import").arg(file);
        command.arg("--project").arg(self.path()).args(args);
        command.output().unwrap()
    }

    /// What the project outputs.
    fn run(&self) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_iridian"));
        command.arg("run").arg(self.path());
        let output = command.args(["--offline", "--until", "100ms"]);
        let output = output.output().unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout).into()
    }

    /// The type errors of its code.
    fn check(&self) -> Vec<String> {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/resources");
        let checker = TypeChecker::find(&resources)
            .expect("the compiler is missing: run `pnpm install` and `pnpm -r build`");
        checker.set_up(self.path()).unwrap();
        let problems = checker.check(self.path(), || false).unwrap();
        problems.iter().map(ToString::to_string).collect()
    }
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).unwrap()
}

const PAR: &str = r#"{
    "name": "Par 1", "manufacturer": "Acme", "shape": "par",
    "modes": {
        "1ch": [{ "name": "Dimmer", "attribute": "dimmer" }],
        "2ch": [{ "name": "Dimmer", "attribute": "dimmer" }, { "name": "Zoom", "attribute": "zoom" }]
    }
}"#;

#[test]
fn imported_fixtures_are_typed() {
    let project = Project::new(
        "import { fixture } from '@iridian-dmx/sdk'
import { Par1 } from '@fixtures/json/acme/par-1'
const a = fixture(Par1, { id: 'a', patch: '1.1', mode: '2ch' })
a.dimmer.set(1)
a.zoom.set(50)
const b = fixture(Par1, { id: 'b', patch: '1.11', mode: '1ch' })
// @ts-expect-error This mode has none.
void b.zoom
// @ts-expect-error
void (() => fixture(Par1, { id: 'c', patch: '1.21', mode: '3ch' }))
",
    );
    let file = project.write("par.json", PAR);
    let output = project.import(&file, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "fixtures/json/acme/par-1.ts\n");
    assert_eq!(project.check(), [""; 0]);
    assert!(project.run().contains("255"), "{}", project.run());
}

#[test]
fn edits_are_not_overwritten_unseen() {
    let project = Project::new("");
    let file = project.write("par.json", PAR);
    assert!(project.import(&file, &[]).status.success());
    assert!(project.import(&file, &[]).status.success());
    let code = "fixtures/json/acme/par-1.ts";
    let original = project.read(code);
    let edited = original.replace("'Dimmer'", "'Intensity'");
    project.write(code, &edited);

    let output = project.import(&file, &[]);
    assert!(!output.status.success());
    let diff = text(&output.stdout);
    assert!(diff.contains("'Intensity'") && diff.contains("'Dimmer'"));
    assert_eq!(project.read(code), edited);

    assert!(project.import(&file, &["--overwrite"]).status.success());
    assert_eq!(project.read(code), original);
}

#[test]
fn no_code_gets_in() {
    let project = Project::new(
        "import * as all from '@fixtures/json/throw-new-error/throw-new-error'
import { fixture } from '@iridian-dmx/sdk'
const [definition, ...more] = Object.values(all)
if (!definition || more.length > 0) throw new Error('more than one export')
const modes = Object.keys(definition.modes)
console.log(modes.length)
if (modes.length !== 8) throw new Error('modes are missing')
const a = fixture(definition as any, { id: 'a', patch: '1.1', mode: '__proto__' }) as any
a.dimmer.set(1)
",
    );
    let attempts = [
        "__proto__",
        "constructor",
        "'; throw new Error(); '",
        "\\'; throw new Error(); //",
        "\n}); throw new Error(); ({ //",
        "\u{2028}throw new Error()\u{2029}",
        "*/ throw new Error() /*",
        "${(() => { throw new Error() })()}`",
    ];
    let channels = serde_json::json!([{
        "name": attempts[2],
        "attribute": "dimmer",
        "ranges": [{ "range": [0, 1], "value": attempts[3] }, { "range": [2, 255], "value": [0, 1] }],
    }]);
    let modes = attempts.map(|name| (name.to_owned(), channels.clone()));
    let wheels = attempts.map(|name| (name.to_owned(), serde_json::json!([{ "name": name }])));
    let json = serde_json::json!({
        "name": "\"'; throw new Error(); //",
        "manufacturer": "../../'\nthrow new Error()",
        "shape": "par",
        "wheels": serde_json::Map::from_iter(wheels),
        "modes": serde_json::Map::from_iter(modes),
    });
    let file = project.write("bad.json", &json.to_string());
    let output = project.import(&file, &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "fixtures/json/throw-new-error/throw-new-error.ts\n"
    );
    assert!(project.run().contains("255"), "{}", project.run());
    assert_eq!(project.check(), [""; 0]);
}

#[test]
fn what_cannot_be_imported_is_explained() {
    let project = Project::new("");
    for (file, content, error) in [
        ("a.txt", "", "This kind of file cannot be imported"),
        ("a.json", "{", "EOF"),
        ("b.json", "{}", "missing field"),
        ("c.json", &PAR.replace("zoom", "doom"), "doom"),
    ] {
        let file = project.write(file, content);
        let output = project.import(&file, &[]);
        assert!(!output.status.success());
        let message = text(&output.stderr);
        assert!(message.contains(error), "{message}");
    }
    assert!(!project.path().join("fixtures").exists());
}
