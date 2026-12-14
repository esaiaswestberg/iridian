//! The docs that the server gives: the guide, the guide for AI assistants and the SDK's typings, and a
//! search through them.

use std::collections::{HashMap, HashSet};

mod pages {
    include!(concat!(env!("OUT_DIR"), "/pages.rs"));
}

/// The guide for AI assistants, which is read first.
pub const AUTHORING: &str = "iridian://docs/ai/authoring";
/// All typings, in one.
pub const TYPES: &str = "iridian://sdk/types";
/// The fixture types of the open project.
pub const FIXTURES: &str = "iridian://project/fixtures";

/// A document that can be read whole.
pub struct Document {
    pub uri: String,
    pub title: String,
    pub text: String,
}

/// A part of a document, under one heading or one declaration.
struct Section {
    /// Of its document.
    document: usize,
    heading: String,
    text: String,
    /// How often each word is in it, with words of the heading counting more.
    words: HashMap<String, f64>,
}

pub struct Docs {
    pub documents: Vec<Document>,
    sections: Vec<Section>,
    /// How many sections each word is in.
    spread: HashMap<String, usize>,
}

/// How much more a word in a heading counts.
const HEADING_WEIGHT: f64 = 3.0;
/// Sections are cut to this many characters in results.
const MAX_SECTION: usize = 6000;

impl Docs {
    /// The pages that are built in, and typings, by path.
    pub fn new(typings: &[(String, String)]) -> Self {
        let mut documents: Vec<Document> = pages::PAGES
            .iter()
            .map(|(path, text)| Document {
                uri: format!("iridian://docs/{path}"),
                title: title(text).unwrap_or(path).to_owned(),
                text: (*text).to_owned(),
            })
            .collect();
        let mut all_types = String::new();
        for (path, text) in typings {
            all_types.push_str(&format!("// {path}\n\n{text}\n\n"));
            documents.push(Document {
                uri: format!("{TYPES}/{path}"),
                title: format!("Typings of {}", package(path)),
                text: text.clone(),
            });
        }
        if !all_types.is_empty() {
            documents.push(Document {
                uri: TYPES.into(),
                title: "Typings of every package that Iridian provides".into(),
                text: all_types,
            });
        }
        let mut sections = Vec::new();
        for (i, document) in documents.iter().enumerate() {
            // The one with everything repeats the others.
            if document.uri == TYPES {
                continue;
            }
            let parts = match document.uri.starts_with(TYPES) {
                true => split_typings(&document.text),
                false => split_markdown(&document.text),
            };
            for (heading, text) in parts {
                let mut words = HashMap::new();
                for word in tokens(&text) {
                    *words.entry(word).or_insert(0.0) += 1.0;
                }
                for word in tokens(&heading) {
                    *words.entry(word).or_insert(0.0) += HEADING_WEIGHT;
                }
                sections.push(Section {
                    document: i,
                    heading,
                    text,
                    words,
                });
            }
        }
        let mut spread = HashMap::new();
        for section in &sections {
            for word in section.words.keys() {
                *spread.entry(word.clone()).or_insert(0) += 1;
            }
        }
        Self {
            documents,
            sections,
            spread,
        }
    }

    pub fn get(&self, uri: &str) -> Option<&Document> {
        let uri = uri.strip_suffix(".md").unwrap_or(uri);
        self.documents.iter().find(|document| document.uri == uri)
    }

    /// The sections that fit a query best, best first.
    pub fn search(&self, query: &str, limit: usize) -> String {
        let terms: HashSet<String> = tokens(query).collect();
        let count = self.sections.len() as f64;
        let mut scored: Vec<(f64, &Section)> = self
            .sections
            .iter()
            .map(|section| {
                let length = section.words.values().sum::<f64>().max(1.0);
                let score: f64 = terms
                    .iter()
                    .filter_map(|term| {
                        let times = section.words.get(term)?;
                        let rarity = (count / *self.spread.get(term)? as f64).ln() + 1.0;
                        // Long sections do not win by length alone.
                        Some(times / (times + 1.0 + length / 200.0) * rarity)
                    })
                    .sum();
                (score, section)
            })
            .filter(|(score, _)| *score > 0.0)
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        if scored.is_empty() {
            return format!(
                "Nothing was found for {query:?}. Try other words, or read {AUTHORING} and the typings at {TYPES}."
            );
        }
        let mut out = String::new();
        for (_, section) in scored.into_iter().take(limit.max(1)) {
            let document = &self.documents[section.document];
            let mut text = section.text.trim().to_owned();
            if text.len() > MAX_SECTION {
                let mut end = MAX_SECTION;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                text.push_str("\n…");
            }
            out.push_str(&format!(
                "--- {} ({}), {}\n\n{text}\n\n",
                document.title, document.uri, section.heading
            ));
        }
        out
    }
}

/// The first heading.
fn title(markdown: &str) -> Option<&str> {
    markdown.lines().find_map(|line| line.strip_prefix("# "))
}

/// Such as `@iridian-dmx/sdk` for `sdk/index.d.ts`.
fn package(path: &str) -> String {
    let name = path.split('/').next().unwrap_or(path);
    match path
        .strip_prefix("sdk/")
        .and_then(|rest| rest.strip_suffix(".d.ts"))
    {
        Some(module) if module != "index" => format!("@iridian-dmx/sdk/{module}"),
        _ => format!("@iridian-dmx/{name}"),
    }
}

/// Lowercase words, without the shortest.
fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.len() > 1)
        .flat_map(split_camel)
}

/// `cueStack` as `cuestack`, `cue` and `stack`, so that either finds it.
fn split_camel(word: &str) -> Vec<String> {
    let lower = word.to_lowercase();
    let mut parts = vec![lower.clone()];
    let mut start = 0;
    let chars: Vec<char> = word.chars().collect();
    for i in 1..chars.len() {
        if chars[i].is_uppercase() && chars[i - 1].is_lowercase() {
            parts.push(chars[start..i].iter().collect::<String>().to_lowercase());
            start = i;
        }
    }
    if start > 0 {
        parts.push(chars[start..].iter().collect::<String>().to_lowercase());
    }
    parts
}

/// By heading, with the headings above it, such as `Cues > Fades`.
fn split_markdown(text: &str) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let mut path: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_code = false;
    let mut flush = |path: &[String], current: &mut String| {
        if !current.trim().is_empty() {
            sections.push((path.join(" > "), std::mem::take(current)));
        }
        current.clear();
    };
    for line in text.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
        }
        let level = line.chars().take_while(|&c| c == '#').count();
        if !in_code && level > 0 && line[level..].starts_with(' ') {
            flush(&path, &mut current);
            path.truncate(level - 1);
            path.resize(level - 1, String::new());
            path.push(line[level..].trim().to_owned());
        }
        current.push_str(line);
        current.push('\n');
    }
    flush(&path, &mut current);
    sections
}

/// By declaration at the top level, each with the comment before it.
fn split_typings(text: &str) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let mut current = String::new();
    let mut in_comment = false;
    for line in text.lines() {
        let starts = !line.starts_with(' ') && !line.starts_with('\t');
        let begins_comment = starts && line.starts_with("/**");
        let begins_declaration = starts && !in_comment && line.starts_with("export ");
        let after_comment = current.trim_end().ends_with("*/");
        if (begins_comment || (begins_declaration && !after_comment)) && !current.trim().is_empty()
        {
            sections.push(std::mem::take(&mut current));
        }
        if begins_comment {
            in_comment = true;
        }
        if in_comment && line.contains("*/") {
            in_comment = false;
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        sections.push(current);
    }
    sections
        .into_iter()
        .map(|text| (declaration_name(&text), text))
        .collect()
}

/// Such as `function fixture` for a section of typings.
fn declaration_name(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| line.starts_with("export ") || line.starts_with("declare "))
        .unwrap_or("");
    let words: Vec<&str> = line
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty() && !matches!(*word, "export" | "declare" | "default"))
        .take(2)
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs() -> Docs {
        let typings = vec![(
            "sdk/index.d.ts".to_owned(),
            "/** Declares a cue stack. */\nexport declare function cueStack(name: string): CueStack;\n\n/** A fixture. */\nexport declare function fixture(): void;\n".to_owned(),
        )];
        Docs::new(&typings)
    }

    #[test]
    fn the_guides_are_built_in() {
        let docs = docs();
        assert!(docs.get("iridian://docs/guide/cues").is_some());
        assert!(docs.get("iridian://docs/guide/cues.md").is_some());
        assert!(docs.get(AUTHORING).is_some());
        assert!(docs.get(TYPES).unwrap().text.contains("// sdk/index.d.ts"));
        assert_eq!(
            docs.get("iridian://sdk/types/sdk/index.d.ts")
                .unwrap()
                .title,
            "Typings of @iridian-dmx/sdk"
        );
    }

    #[test]
    fn search_finds_sections_by_their_words() {
        let docs = docs();
        let found = docs.search("cue stack", 3);
        assert!(found.contains("cueStack"), "{found}");
        assert!(docs.search("zzzqqq", 3).starts_with("Nothing was found"));
    }

    #[test]
    fn markdown_is_split_by_heading() {
        let text =
            "# A\n\nintro\n\n## B\n\n```ts\n# not a heading\n```\n\n### C\n\nc\n\n## D\n\nd\n";
        let headings: Vec<_> = split_markdown(text).into_iter().map(|(h, _)| h).collect();
        assert_eq!(headings, ["A", "A > B", "A > B > C", "A > D"]);
    }

    #[test]
    fn typings_are_split_by_declaration() {
        let text = "/** One. */\nexport declare function one(): void;\nexport interface Two {\n  a: number\n}\n";
        let names: Vec<_> = split_typings(text).into_iter().map(|(h, _)| h).collect();
        assert_eq!(names, ["function one", "interface Two"]);
    }

    #[test]
    fn camel_case_is_found_by_its_parts() {
        assert_eq!(split_camel("cueStack"), ["cuestack", "cue", "stack"]);
        assert_eq!(split_camel("dmx"), ["dmx"]);
    }
}
