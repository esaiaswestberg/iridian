//! Writes the code for devices that are not patched.
//!
//! What devices say may be anything, so it only ends up in strings, in comments of one line, and in names made of
//! letters and digits.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
};

use iridian_core::Fixture;
use iridian_import::code::{export_name, file_name};

use super::{DeviceView, patch};
use crate::programmer::quote;

/// `read` reads a file of the project. Empty if all devices are patched.
pub fn generate(
    devices: &[DeviceView],
    fixtures: &[Fixture],
    read: impl Fn(&str) -> Option<String>,
) -> String {
    let sdk = BTreeSet::from(["fixture".to_owned()]);
    let mut imports = BTreeMap::from([("@iridian-dmx/sdk".to_owned(), sdk)]);
    let mut notes: Vec<String> = Vec::new();
    let mut lines = String::new();
    let mut ids: HashSet<String> = fixtures.iter().map(|f| f.id.clone()).collect();
    // What to call definitions that nobody has imported yet.
    let mut unknown: Vec<(String, &DeviceView)> = Vec::new();
    let mut done: Vec<&DeviceView> = Vec::new();

    for device in devices.iter().filter(|device| device.patch.unpatched) {
        let Some((first, last)) = device.channels() else {
            continue;
        };
        let same = done.iter().find(|other| {
            let overlaps = |(a, b): (u16, u16)| a <= last && first <= b;
            other.universe == device.universe && other.channels().is_some_and(overlaps)
        });
        if let Some(other) = same {
            let (name, other) = (comment(device.name()), comment(other.name()));
            let uid = &device.uid;
            let _ = writeln!(
                lines,
                "// {name} ({uid}) has channels of {other} too. Give it another address first."
            );
            continue;
        }
        done.push(device);

        let known = fixtures
            .iter()
            .find(|f| patch::is_kind(device, &f.definition));
        let known = known.and_then(|fixture| Some((fixture, source(fixture, &read)?)));
        let (definition, mode) = match known {
            Some((fixture, source)) => {
                let file = comment(&source.file);
                match source.module {
                    Some(module) => {
                        if module.starts_with('.') {
                            notes.push(format!("// {module} is as seen from {file}."));
                        }
                        imports.entry(module).or_default().insert(source.import);
                    }
                    None => notes.push(format!("// {} is in {file}.", source.expression)),
                }
                let mode = mode(device, fixture);
                if mode.is_none() {
                    let _ = writeln!(
                        lines,
                        "// TODO: {} has no mode with {} channels. Add one, or choose another.",
                        comment(&device.model),
                        device.footprint
                    );
                }
                (source.expression, mode)
            }
            None => {
                let same = |other: &DeviceView| {
                    (&other.manufacturer, &other.model) == (&device.manufacturer, &device.model)
                };
                let name = match unknown.iter().find(|(_, other)| same(other)) {
                    Some((name, _)) => name.clone(),
                    None => {
                        let name = export_name(&device.model);
                        let taken = |name: &String| unknown.iter().any(|(other, _)| other == name);
                        let numbered = (2..).map(|n| format!("{name}_{n}"));
                        let mut names = std::iter::once(name.clone()).chain(numbered);
                        let name = names.find(|name| !taken(name)).unwrap_or(name);
                        unknown.push((name.clone(), device));
                        name
                    }
                };
                let mode = device.mode().map(|mode| mode.name.clone());
                (name, mode)
            }
        };

        let id = new_id(device, &mut ids);
        let patch = format!("{}.{first}", device.universe);
        let _ = write!(lines, "export const {id} = fixture({definition}, {{ ");
        let _ = write!(lines, "id: {}, ", quote(&id));
        if !device.label.is_empty() {
            let _ = write!(lines, "name: {}, ", quote(&comment(&device.label)));
        }
        let _ = write!(lines, "patch: {}", quote(&patch));
        if let Some(mode) = mode.filter(|mode| !mode.is_empty()) {
            let _ = write!(lines, ", mode: {}", quote(&comment(&mode)));
        }
        lines.push_str(" })\n");
    }
    if done.is_empty() {
        return String::new();
    }

    let mut code = String::new();
    for (module, names) in imports {
        let names: Vec<_> = names.into_iter().collect();
        let names = names.join(", ");
        let _ = writeln!(code, "import {{ {names} }} from {}", quote(&module));
    }
    notes.sort();
    notes.dedup();
    for note in notes {
        code.push_str(&note);
        code.push('\n');
    }
    for (name, device) in unknown {
        let device = comment(&format!("{} {}", device.manufacturer, device.model));
        let _ = writeln!(
            code,
            "// TODO: Import the definition of the {} as {name}. The Library panel may have it.\n\
             // Its modes may have other names than on the device.",
            device.trim()
        );
    }
    code.push('\n');
    code + lines.as_str()
}

/// Text in one line, which cannot end a comment.
fn comment(text: &str) -> String {
    let ends = |c: char| c.is_control() || ['\u{2028}', '\u{2029}'].contains(&c);
    text.replace(ends, " ")
}

/// The mode of a fixture's definition that a device is in.
fn mode(device: &DeviceView, fixture: &Fixture) -> Option<String> {
    let name = device.mode().map_or("", |mode| &mode.name);
    let modes = fixture.definition.modes.iter();
    let mut fitting = modes
        .filter(|(_, channels)| channels.len() == usize::from(device.footprint))
        .map(|(mode, _)| mode)
        .collect::<Vec<_>>();
    // First the one with the same name, if there is one.
    fitting.sort_by_key(|mode| !patch::is_same(mode, name));
    fitting.first().map(|mode| mode.to_string())
}

/// An id that no fixture has, which is also the name of a constant. It ends with a digit, unlike words with a
/// meaning in TypeScript.
fn new_id(device: &DeviceView, ids: &mut HashSet<String>) -> String {
    let name = match device.label.is_empty() {
        true => &device.model,
        false => &device.label,
    };
    let mut id = String::new();
    for word in file_name(name).split('-') {
        match id.is_empty() {
            true => id.push_str(word),
            false => {
                let (first, rest) = word.split_at(word.len().min(1));
                id.push_str(&first.to_ascii_uppercase());
                id.push_str(rest);
            }
        }
    }
    if id.starts_with(|c: char| c.is_ascii_digit()) {
        id.insert_str(0, "fixture");
    }
    let own = Some(id.clone()).filter(|id| id.ends_with(|c: char| c.is_ascii_digit()));
    let separator = if own.is_some() { "_" } else { "" };
    let numbered = (1..).map(|n| format!("{id}{separator}{n}"));
    let mut candidates = own.into_iter().chain(numbered);
    let id = candidates.find(|id| !ids.contains(id));
    let id = id.expect("there are endless numbers");
    ids.insert(id.clone());
    id
}

/// Where code has the definition of a fixture from.
struct Source {
    /// Such as `ledBar(16)`.
    expression: String,
    /// What to import, such as `ledBar`. May be renamed.
    import: String,
    /// Where from, unless it is in the same file.
    module: Option<String>,
    /// The file that it is used in.
    file: String,
}

/// Finds out how the code that declares a fixture refers to its definition. This only understands simple code.
fn source(fixture: &Fixture, read: impl Fn(&str) -> Option<String>) -> Option<Source> {
    let location = fixture.declared_at.as_ref()?;
    let code = read(&location.file)?;
    let line = usize::try_from(location.line).ok()?.checked_sub(1)?;
    let rest: Vec<_> = code.lines().skip(line).take(5).collect();
    let rest = rest.join("\n");
    let (_, arguments) = rest.split_once("fixture(")?;
    let arguments = arguments.trim_start();
    let end = arguments.find(|c| !is_name(c)).unwrap_or(arguments.len());
    let (name, after) = arguments.split_at(end);
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut expression = name.to_owned();
    if let Some(inside) = after.strip_prefix('(') {
        // Only numbers, as anything else may mean nothing elsewhere.
        let (numbers, _) = inside.split_once(')')?;
        let is_number = |c: char| c.is_ascii_digit() || [' ', ',', '.'].contains(&c);
        if !numbers.chars().all(is_number) {
            return None;
        }
        let _ = write!(expression, "({numbers})");
    } else if !after.starts_with(',') {
        return None;
    }
    let imported = find_import(&code, name);
    let (import, module) = match imported {
        Some((import, module)) => (import, Some(module)),
        None => (name.to_owned(), None),
    };
    Some(Source {
        expression,
        import,
        module,
        file: location.file.clone(),
    })
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// What to import to have something called like this, and from where.
fn find_import(code: &str, name: &str) -> Option<(String, String)> {
    let mut code = format!("\n{code}");
    code.retain(|c| c != '\r');
    let mut statements = code.split("\nimport ").skip(1);
    statements.find_map(|statement| {
        let (names, rest) = statement.split_once('}')?;
        let names = names.trim_start().strip_prefix('{')?;
        let rest = rest.trim_start().strip_prefix("from")?.trim_start();
        let quote = rest.chars().next().filter(|c| ['\'', '"'].contains(c))?;
        let (module, _) = rest[1..].split_once(quote)?;
        let mut names = names.split(',').map(str::trim);
        let import = names.find(|import| {
            let own = import.split_once(" as ").map_or(*import, |(_, own)| own);
            own.trim() == name
        })?;
        Some((import.to_owned(), module.to_owned()))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        super::tests::{CODE, device},
        *,
    };
    use crate::fixtures::tests::open;

    fn check(devices: &mut [DeviceView]) -> String {
        let (_dir, session) = open(CODE);
        let fixtures = &session.show().fixtures;
        patch::compare(fixtures, devices, &BTreeSet::new());
        generate(devices, fixtures, |file| {
            assert_eq!(file, "src/main.ts");
            Some(CODE.into())
        })
    }

    #[test]
    fn definitions_that_are_in_use_are_imported() {
        let mut devices = [
            device("RGBW Par", 2, 1, 5),
            device("rgbw-par", 2, 11, 4),
            device("Moving Wash", 2, 101, 11),
            device("Moving Wash", 2, 112, 3),
            // As patched.
            device("RGBW Par", 1, 101, 4),
        ];
        devices[1].manufacturer = "Generic Lights Ltd.".into();
        devices[2].label = "Front 7".into();
        let code = check(&mut devices);
        let lines: Vec<_> = code.lines().collect();
        let expected = [
            "import { MovingWash, RgbwPar as Par } from '@iridian-dmx/fixtures-generic'",
            "import { fixture } from '@iridian-dmx/sdk'",
            "",
            "export const rgbwPar1 = fixture(Par, { id: 'rgbwPar1', patch: '2.1', mode: '5ch' })",
            "export const rgbwPar2 = fixture(Par, { id: 'rgbwPar2', patch: '2.11', mode: '4ch' })",
            "export const front7 = fixture(MovingWash, { id: 'front7', name: 'Front 7', patch: '2.101', mode: '11ch' })",
            "// TODO: Moving Wash has no mode with 3 channels. Add one, or choose another.",
            "export const movingWash1 = fixture(MovingWash, { id: 'movingWash1', patch: '2.112' })",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn others_are_left_to_do() {
        let mut devices = [
            device("Strobe 3000", 2, 1, 2),
            device("Strobe 3000", 2, 2, 2),
        ];
        devices[1].label = "Other".into();
        let code = check(&mut devices);
        let lines: Vec<_> = code.lines().collect();
        let expected = [
            "import { fixture } from '@iridian-dmx/sdk'",
            "// TODO: Import the definition of the Generic Strobe 3000 as Strobe3000. The Library panel may have it.",
            "// Its modes may have other names than on the device.",
            "",
            "export const strobe3000 = fixture(Strobe3000, { id: 'strobe3000', patch: '2.1', mode: '2ch' })",
            "// Other (7ff0:00020002) has channels of Strobe 3000 too. Give it another address first.",
        ];
        assert_eq!(lines, expected);
    }

    #[test]
    fn there_is_no_code_if_all_are_patched() {
        assert_eq!(check(&mut [device("RGBW Par", 1, 101, 4)]), "");
        assert_eq!(check(&mut []), "");
    }

    #[test]
    fn devices_cannot_add_code() {
        let evil = "x' }); evil() //\u{2028}evil()\n*/\\";
        let mut devices = [device(evil, 2, 1, 2), device(evil, 2, 2, 2)];
        devices[0].label = evil.into();
        devices[0].manufacturer = evil.into();
        devices[0].personalities[0].name = evil.into();
        let code = check(&mut devices);
        for line in code.split(['\n', '\u{2028}']) {
            let mut starts = ["import { ", "// ", "export const "].iter();
            let is_fine = line.is_empty() || starts.any(|start| line.starts_with(start));
            assert!(is_fine, "{code}");
        }
        let quoted = r"'x\' }); evil() // evil() */\\'";
        for key in ["name", "mode"] {
            assert!(code.contains(&format!("{key}: {quoted}")), "{code}");
        }
        assert!(code.contains("export const xEvilEvil1 = fixture(XEvilEvil, {"));
    }

    #[test]
    fn imports_are_found() {
        let code = "import a from 'a'
import { b, c as d } from \"./b\"
import {
  E,
} from 'e'
import 'f'";
        let find = |name| find_import(code, name);
        let found = |import: &str, module: &str| Some((import.to_owned(), module.to_owned()));
        assert_eq!(find("b"), found("b", "./b"));
        assert_eq!(find("d"), found("c as d", "./b"));
        assert_eq!(find("E"), found("E", "e"));
        assert_eq!(find("c"), None);
        assert_eq!(find("a"), None);
    }
}
