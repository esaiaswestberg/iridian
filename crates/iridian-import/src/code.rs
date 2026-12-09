//! Turns fixture definitions into TypeScript.
//!
//! What is in a definition may come from anywhere, so everything that ends up in the code is either a
//! literal or a comment, and nothing in it can end one of these early. The same definition always makes
//! the same code, in the style of Prettier with lines of up to 100 characters, so that versions of it
//! are easy to compare.

use iridian_fixtures::{DefinitionError, FixtureDefinition};
use serde_json::{Map, Value};

const WIDTH: usize = 100;

/// A module that exports a definition. `about` is put above it, as comments.
pub fn generate(definition: &FixtureDefinition, about: &[String]) -> Result<String, GenerateError> {
    let mut value = serde_json::to_value(definition)?;
    sort_modes(&mut value);
    // What cannot be used, or would not survive the trip, is better noticed now.
    let read = FixtureDefinition::from_json(&value.to_string())?;
    if read != *definition {
        return Err(GenerateError::Ambiguous);
    }
    let mut code = String::new();
    for paragraph in about {
        comment(&mut code, paragraph);
    }
    if !about.is_empty() {
        code.push('\n');
    }
    code.push_str("import { defineFixture } from '@iridian-dmx/sdk'\n\n");
    let start = format!(
        "export const {} = defineFixture(",
        export_name(&definition.name)
    );
    code.push_str(&start);
    code.push_str(&expanded(&value, 0));
    code.push_str(")\n");
    Ok(code)
}

#[derive(Debug, thiserror::Error)]
pub enum GenerateError {
    #[error(transparent)]
    Invalid(#[from] DefinitionError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("The fixture definition cannot be written as code")]
    Ambiguous,
}

/// What a definition is exported as, such as `MacAura`.
pub fn export_name(name: &str) -> String {
    let words = words(name);
    let capitalized = words.iter().map(|word| {
        let (first, rest) = word.split_at(1);
        first.to_ascii_uppercase() + rest
    });
    let mut result: String = capitalized.collect();
    if result.is_empty() {
        result.push_str("Fixture");
    }
    if result.starts_with(|c: char| c.is_ascii_digit()) {
        result.insert(0, '_');
    }
    result
}

/// A name for a file or a folder, such as `mac-aura`.
pub fn file_name(name: &str) -> String {
    let mut result = words(name).join("-").to_ascii_lowercase();
    // File systems usually have a limit of 255 bytes.
    result.truncate(80);
    match result.trim_end_matches('-') {
        "" => "unnamed".into(),
        name => name.into(),
    }
}

/// The parts of a name that consist of ASCII letters and digits.
fn words(name: &str) -> Vec<String> {
    let mut text = String::new();
    for c in name.chars() {
        match plain(c) {
            Some(plain) => text.push_str(plain),
            None => text.push(c),
        }
    }
    let words = text.split(|c: char| !c.is_ascii_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(Into::into).collect()
}

/// What to write instead of a letter that is not ASCII but common in names.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'å' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Å' => "A",
        'ä' | 'æ' => "ae",
        'Ä' | 'Æ' => "Ae",
        'ç' | 'č' | 'ć' => "c",
        'Ç' | 'Č' => "C",
        'è' | 'é' | 'ê' | 'ë' | 'ě' => "e",
        'È' | 'É' | 'Ê' | 'Ë' => "E",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' => "o",
        'ö' | 'ø' | 'œ' => "oe",
        'Ö' | 'Ø' => "Oe",
        'ř' => "r",
        'š' | 'ś' => "s",
        'Š' => "S",
        'ß' => "ss",
        'ù' | 'ú' | 'û' | 'ů' => "u",
        'ü' => "ue",
        'Ü' => "Ue",
        'ý' => "y",
        'ž' | 'ź' => "z",
        'Ž' => "Z",
        '²' => "2",
        '³' => "3",
        '+' => " plus ",
        '\'' | '’' => "",
        _ => return None,
    })
}

/// Those with the fewest channels first.
fn sort_modes(definition: &mut Value) {
    if let Some(Value::Object(modes)) = definition.get_mut("modes") {
        let mut sorted: Vec<_> = std::mem::take(modes).into_iter().collect();
        sorted.sort_by_key(|(name, channels)| {
            (channels.as_array().map_or(0, Vec::len), name.clone())
        });
        *modes = Map::from_iter(sorted);
    }
}

/// Adds lines of `//` comments.
fn comment(code: &mut String, paragraph: &str) {
    let clean = paragraph.replace(|c: char| c.is_whitespace() || is_invisible(c), " ");
    let mut line = String::from("//");
    for word in clean.split(' ').filter(|word| !word.is_empty()) {
        if line.len() > 2 && line.chars().count() + 1 + word.chars().count() > WIDTH {
            code.push_str(&line);
            code.push('\n');
            line.truncate(2);
        }
        line.push(' ');
        line.push_str(word);
    }
    code.push_str(&line);
    code.push('\n');
}

/// Whether a character has an effect on the text around it, such as to end the line or to turn around
/// the direction of reading.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// On one line if there is room for it. `before` is what comes before it on that line, without the
/// indentation, and something short follows.
fn print(value: &Value, indent: usize, before: usize) -> String {
    if !must_break(value) {
        let text = inline(value);
        if indent + before + text.chars().count() < WIDTH {
            return text;
        }
    }
    expanded(value, indent)
}

/// Lists of things that consist of several things have a line for each, however short they are.
fn must_break(value: &Value) -> bool {
    match value {
        Value::Array(items) => {
            let several = |item: &Value| match item {
                Value::Array(items) => items.len() > 1,
                Value::Object(entries) => entries.len() > 1,
                _ => false,
            };
            items.len() > 1 && items.iter().all(several) || items.iter().any(must_break)
        }
        Value::Object(entries) => entries.values().any(must_break),
        _ => false,
    }
}

fn inline(value: &Value) -> String {
    match value {
        Value::String(text) => string(text),
        Value::Number(number) => match number.as_f64() {
            Some(float) => float.to_string(),
            None => number.to_string(),
        },
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(inline).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(entries) if entries.is_empty() => "{}".into(),
        Value::Object(entries) => {
            let entries = entries.iter();
            let entries: Vec<_> = entries
                .map(|(name, value)| format!("{}: {}", key(name), inline(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
        Value::Bool(_) | Value::Null => value.to_string(),
    }
}

/// With a line for each thing in it.
fn expanded(value: &Value, indent: usize) -> String {
    let inner = indent + 2;
    let (open, close, lines): (_, _, Vec<_>) = match value {
        Value::Array(items) => {
            let lines = items.iter().map(|item| print(item, inner, 0));
            ('[', ']', lines.collect())
        }
        Value::Object(entries) => {
            let lines = entries.iter().map(|(name, value)| {
                let key = key(name) + ": ";
                let value = match value {
                    // Text that is too long for one line gets another.
                    Value::String(text)
                        if inner + key.chars().count() + string(text).chars().count() >= WIDTH =>
                    {
                        let key = key.trim_end();
                        return format!("{key}\n{:1$}{2}", "", inner + 2, string(text));
                    }
                    value => print(value, inner, key.chars().count()),
                };
                key + &value
            });
            ('{', '}', lines.collect())
        }
        _ => return inline(value),
    };
    let mut text = String::from(open);
    text.push('\n');
    for line in lines {
        text.push_str(&format!("{:inner$}{line},\n", ""));
    }
    text.push_str(&format!("{:indent$}{close}", ""));
    text
}

fn key(name: &str) -> String {
    let start = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    match name {
        // Otherwise, it would not be a property like others.
        "__proto__" => "['__proto__']".into(),
        _ if start && name.chars().all(word) => name.into(),
        _ => string(name),
    }
}

fn string(text: &str) -> String {
    let count = |quote| text.matches(quote).count();
    let quote = if count('\'') > count('"') { '"' } else { '\'' };
    let mut result = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => result.push_str("\\\\"),
            c if c == quote => result.extend(['\\', c]),
            '\n' => result.push_str("\\n"),
            c if is_invisible(c) => result.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => result.push(c),
        }
    }
    result.push(quote);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(json: &str) -> FixtureDefinition {
        FixtureDefinition::from_json(json).unwrap()
    }

    #[test]
    fn code_is_easy_to_read() {
        let spot = definition(
            r##"{
                "name": "Spot 250", "manufacturer": "Généric's", "shape": "moving-head",
                "physical": { "dimensions": [0.3, 0.5, 0.25], "weight": 12.0, "beamAngle": [8, 45] },
                "wheels": { "Colour wheel": [{ "name": "Open" }, { "name": "Red", "color": "#FF0000" }] },
                "cells": { "positions": [[0, 0, 0.125], [0, 0, -0.125]] },
                "modes": {
                    "10ch": [
                        { "name": "Pan", "attribute": "pan", "fine": "Pan fine", "default": 128 },
                        { "name": "Pan fine" },
                        { "name": "Red", "attribute": "color.red", "cell": 1 },
                        { "name": "Colour", "attribute": "color.wheel", "wheel": "Colour wheel", "ranges": [
                            { "range": [0, 9], "value": "Open" }, { "range": [10, 255], "value": "Red" }
                        ] }
                    ],
                    "2ch": [{ "name": "Dimmer", "attribute": "dimmer" }]
                }
            }"##,
        );
        let about = ["From somewhere.".to_owned()];
        let code = generate(&spot, &about).unwrap();
        let expected = r#"// From somewhere.

import { defineFixture } from '@iridian-dmx/sdk'

export const Spot250 = defineFixture({
  name: 'Spot 250',
  manufacturer: "Généric's",
  shape: 'moving-head',
  physical: { dimensions: [0.3, 0.5, 0.25], weight: 12, beamAngle: [8, 45] },
  wheels: { 'Colour wheel': [{ name: 'Open' }, { name: 'Red', color: '#ff0000' }] },
  cells: {
    positions: [
      [0, 0, 0.125],
      [0, 0, -0.125],
    ],
  },
  modes: {
    '2ch': [{ name: 'Dimmer', attribute: 'dimmer' }],
    '10ch': [
      { name: 'Pan', attribute: 'pan', fine: 'Pan fine', default: 128 },
      { name: 'Pan fine' },
      { name: 'Red', attribute: 'color.red', cell: 1 },
      {
        name: 'Colour',
        attribute: 'color.wheel',
        wheel: 'Colour wheel',
        ranges: [
          { range: [0, 9], value: 'Open' },
          { range: [10, 255], value: 'Red' },
        ],
      },
    ],
  },
})
"#;
        assert_eq!(code, expected);
    }

    #[test]
    fn nothing_escapes_from_strings_and_comments() {
        assert_eq!(string(r"a\'b"), r#""a\\'b""#);
        assert_eq!(string("'\""), r#"'\'"'"#);
        let text = "${x}`\n\r\u{2028}\u{202e}";
        let hidden = ["000d", "2028", "202e"].map(|code| format!("\\u{code}"));
        assert_eq!(string(text), format!("'${{x}}`\\n{}'", hidden.concat()));
        assert_eq!(key("__proto__"), "['__proto__']");
        assert_eq!(key("a-b"), "'a-b'");
        assert_eq!(key("1"), "'1'");
        let mut code = String::new();
        comment(
            &mut code,
            "a\nalert()\r\u{2028}b\u{2029}c\u{85}d\u{b}e */ x",
        );
        assert_eq!(code, "// a alert() b c d e */ x\n");
    }

    #[test]
    fn names_become_ones_for_code_and_files() {
        for (name, export, file) in [
            ("MAC Aura XB", "MACAuraXB", "mac-aura-xb"),
            ("7x10W \"Wash\"", "_7x10WWash", "7x10w-wash"),
            ("Größe Ø", "GroesseOe", "groesse-oe"),
            ("../../etc/passwd", "EtcPasswd", "etc-passwd"),
            ("日本", "Fixture", "unnamed"),
            ("", "Fixture", "unnamed"),
        ] {
            assert_eq!(export_name(name), export);
            assert_eq!(file_name(name), file);
        }
        assert_eq!(file_name(&"a".repeat(500)).len(), 80);
    }

    #[test]
    fn numbers_that_are_not_numbers_are_refused() {
        let mut par = definition(
            r#"{ "name": "P", "manufacturer": "", "shape": "par", "modes": { "m": [{ "name": "x" }] } }"#,
        );
        par.physical.weight = Some(f64::NAN);
        assert!(generate(&par, &[]).is_err());
        par.physical.weight = Some(-1.0);
        assert!(generate(&par, &[]).is_err());
    }
}
