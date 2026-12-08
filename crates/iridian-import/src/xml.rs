//! Reads XML that may come from anywhere. There are limits to how large it can be, and entities other
//! than the five that XML has are refused, so nothing can be fetched or blown up with them.

use quick_xml::{Reader, events::BytesStart, events::Event};

const MAX_SIZE: usize = 30_000_000;
const MAX_DEPTH: usize = 64;
const MAX_ATTRIBUTES: usize = 1000;
const MAX_ELEMENTS: usize = 1_000_000;

/// An element with everything in it. Namespaces are ignored.
#[derive(Debug, Default)]
pub struct Element {
    pub name: String,
    attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// Directly in it.
    pub text: String,
}

impl Element {
    /// Parses a document. Errors are for people.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_SIZE {
            return Err("the XML is too large".into());
        }
        let text = decode(bytes).ok_or("the XML is not text")?;
        let mut reader = Reader::from_str(&text);
        // The elements that have not ended yet. The first one is around the document.
        let mut open = vec![Element::default()];
        let mut count = 0;
        loop {
            let position = reader.buffer_position();
            let event = reader
                .read_event()
                .map_err(|e| format!("the XML is damaged at byte {position}: {e}"))?;
            match event {
                Event::Start(start) | Event::Empty(start) if count >= MAX_ELEMENTS => {
                    drop(start);
                    return Err("the XML has too many elements".into());
                }
                Event::Start(start) => {
                    count += 1;
                    if open.len() > MAX_DEPTH {
                        return Err("the XML is nested too deeply".into());
                    }
                    open.push(Self::new(&start)?);
                }
                Event::Empty(start) => {
                    count += 1;
                    let element = Self::new(&start)?;
                    open.last_mut().expect("one is left").children.push(element);
                }
                Event::End(_) => {
                    let element = open.pop().expect("it is checked that elements match");
                    open.last_mut()
                        .ok_or("the XML is damaged")?
                        .children
                        .push(element);
                }
                Event::Text(text) => {
                    open.last_mut().expect("one is left").text.push_str(&text);
                }
                Event::CData(text) => {
                    open.last_mut().expect("one is left").text.push_str(&text);
                }
                Event::GeneralRef(entity) => {
                    let text = resolve(&entity)?;
                    open.last_mut().expect("one is left").text.push_str(&text);
                }
                Event::DocType(doctype) => {
                    if doctype.contains('[') {
                        return Err("the XML declares entities, which is not allowed".into());
                    }
                }
                Event::Eof => break,
                Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
            }
        }
        let mut document = match (open.pop(), open.is_empty()) {
            (Some(document), true) => document,
            _ => return Err("the XML ends too early".into()),
        };
        document.children.pop().ok_or("there is no XML".into())
    }

    fn new(start: &BytesStart) -> Result<Self, String> {
        let name = start.local_name().as_ref().to_owned();
        let mut attributes = Vec::new();
        for attribute in start.attributes().with_checks(false).take(MAX_ATTRIBUTES) {
            let attribute = attribute.map_err(|e| format!("the XML is damaged: {e}"))?;
            let key = attribute.key.local_name().as_ref().to_owned();
            attributes.push((key, unescape(&attribute.value)?));
        }
        Ok(Self {
            name,
            attributes,
            ..Self::default()
        })
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        let mut attributes = self.attributes.iter();
        let found = attributes.find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }

    /// A finite number.
    pub fn number(&self, name: &str) -> Option<f64> {
        let number: f64 = self.attribute(name)?.trim().parse().ok()?;
        number.is_finite().then_some(number)
    }

    /// The elements in it with a name.
    pub fn all<'a>(&'a self, name: &'a str) -> impl DoubleEndedIterator<Item = &'a Element> {
        self.children.iter().filter(move |child| child.name == name)
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The text of an element in it.
    pub fn text_of(&self, name: &str) -> Option<&str> {
        self.child(name).map(|child| child.text.trim())
    }
}

/// UTF-8, or UTF-16 if it says so.
fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |read: fn([u8; 2]) -> u16, bytes: &[u8]| {
        let (units, _) = bytes.as_chunks::<2>();
        let units: Vec<_> = units.iter().map(|unit| read(*unit)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        [0xff, 0xfe, rest @ ..] => wide(u16::from_le_bytes, rest),
        [0xfe, 0xff, rest @ ..] => wide(u16::from_be_bytes, rest),
        _ => Some(match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            // Some files are Latin-1, whatever they say.
            Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
        }),
    }
}

fn resolve(entity: &str) -> Result<String, String> {
    let known = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => {
            let code = entity
                .strip_prefix('#')
                .and_then(|code| match code.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => code.parse().ok(),
                });
            let c = code.and_then(char::from_u32);
            return c.map(String::from).ok_or_else(|| {
                format!("the XML uses the entity '{entity}', which is not allowed")
            });
        }
    };
    Ok(known.into())
}

fn unescape(text: &str) -> Result<String, String> {
    let mut result = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        result.push_str(before);
        let (entity, after) = after.split_once(';').ok_or("the XML has a stray '&'")?;
        result.push_str(&resolve(entity)?);
        rest = after;
    }
    result.push_str(rest);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_become_elements() {
        let xml = "\u{feff}<?xml version='1.0'?><!DOCTYPE A><!-- x --><a:A xmlns:a='u' x='&lt;&#x41;&amp;'>
            t<B n='1.5'/>&quot;<![CDATA[<]]><B n='nan'>deep</B></a:A>";
        let a = Element::parse(xml.as_bytes()).unwrap();
        assert_eq!((&*a.name, a.attribute("x")), ("A", Some("<A&")));
        assert_eq!(a.text.trim(), "t\"<");
        let numbers: Vec<_> = a.all("B").map(|b| b.number("n")).collect();
        assert_eq!(numbers, [Some(1.5), None]);
        assert_eq!(a.children[1].text, "deep");
    }

    #[test]
    fn bad_documents_are_refused() {
        let laughs = "<!DOCTYPE l [<!ENTITY a 'ha'><!ENTITY b '&a;&a;&a;'>]><l>&b;</l>";
        let file = "<!DOCTYPE l [<!ENTITY x SYSTEM 'file:///etc/passwd'>]><l>&x;</l>";
        let deep = "<a>".repeat(100_000);
        for xml in [
            laughs,
            file,
            &deep,
            "",
            "<a>",
            "<a></b>",
            "</a>",
            "<a",
            "<a>&b;</a>",
            "<a x='&y;'/>",
            "<a x=1/>",
            "\0\0\0",
            "PK\x03\x04",
            "<a x='&#xffffffff;'/>",
        ] {
            let error = Element::parse(xml.as_bytes()).unwrap_err();
            assert!(error.len() < 200, "{error}");
        }
    }

    #[test]
    fn any_encoding_will_do() {
        let wide: Vec<u8> = "\u{feff}<a>ö</a>"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(Element::parse(&wide).unwrap().text, "ö");
        assert_eq!(Element::parse(b"<a>\xf6</a>").unwrap().text, "ö");
    }
}
