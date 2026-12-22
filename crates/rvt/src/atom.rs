// Portions of this file are ported from rvt-rs (https://github.com/DrunkOnJava/rvt-rs), Apache-2.0,
// Copyright 2026 Griffin Long, at commit b6086d41b9758fd9b92f42f0a47b8345b9c58056: src/part_atom.rs (which elements of the
// Atom entry hold the title, the OmniClass term and the categories) and src/project_information.rs (the one-entry ZIP a
// project keeps the same entry in, and that its entry name is never read out).
// Changed: rewritten for BIMCraft with a small scanner of its own instead of quick-xml, hard limits on size, nesting and
// tags, and no copy of the raw XML kept.
//! The Atom entry: a family's `PartAtom` stream, or a project's `ProjectInformation` (a ZIP holding the same entry).
//!
//! It holds the document's title, the save time, the product version and, for a family, its categories and OmniClass code
//! (`23.40.20.14.17` is furniture). The ZIP entry's own name is a temporary path that embeds the saving user's Windows
//! folder, so it is skipped and never returned.

use std::io::Read;

use crate::error::{Error, Result};

/// The most XML read, and how deep it may nest, and how many tags are looked at.
pub const MAX_ATOM: usize = 1 << 20;
const MAX_DEPTH: usize = 64;
const MAX_TAGS: usize = 100_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Atom {
    /// The entry's own `<title>`: the document's name.
    pub title: Option<String>,
    pub updated: Option<String>,
    /// `<A:product-version>`, the release the entry was written by.
    pub product_version: Option<String>,
    /// The first category term that is a dotted number.
    pub omniclass: Option<String>,
    /// Every category's term, in order.
    pub categories: Vec<String>,
    /// A family's types (`<A:family>`'s `<A:part>`s), each with its parameters' values as the file shows them.
    pub types: Vec<PartType>,
    /// A family's own parameters' values (`<A:features>`), the same for every type.
    pub features: Vec<PartParam>,
}

/// One of a family's types in its Atom entry: its name and its parameters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartType {
    pub name: String,
    pub params: Vec<PartParam>,
}

/// A parameter's value in an Atom entry, as Revit shows it (`0' - 1 11/16"`, `125 V`, `Yes`): its name (`displayName`, else
/// the tag's), whether it is `custom`, `shared` or `system`, what kind (`typeOfParameter`: `Length`, `Number`, `Yes/No`…,
/// empty where none is said) and its units where the entry says them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartParam {
    pub name: String,
    pub origin: String,
    pub kind: String,
    pub units: String,
    pub value: String,
}

/// The most types and parameters one entry is read for.
const MAX_TYPES: usize = 5_000;
const MAX_PARAMS: usize = 2_000;

impl Atom {
    pub fn parse(xml: &[u8]) -> Result<Self> {
        let bad = |why: &str| Error::Format(format!("the Atom entry {why}"));
        if xml.len() > MAX_ATOM {
            return Err(bad(&format!("is {} bytes, over the limit of {MAX_ATOM}", xml.len())));
        }
        let xml = std::str::from_utf8(xml).map_err(|_| bad("is not UTF-8"))?;
        let mut atom = Atom::default();
        let mut stack: Vec<&str> = Vec::new();
        // Each open element's tag, its attributes with it.
        let mut bodies: Vec<&str> = Vec::new();
        let mut text = String::new();
        let mut rest = xml;
        let mut tags = 0;
        while let Some(open) = rest.find('<') {
            text.push_str(&rest[..open]);
            rest = &rest[open..];
            let (skip_to, kind) = if rest.starts_with("<!--") {
                ("-->", None)
            } else if rest.starts_with("<![CDATA[") {
                ("]]>", None)
            } else if rest.starts_with("<?") {
                ("?>", None)
            } else if rest.starts_with("<!") {
                (">", None)
            } else {
                (">", Some(()))
            };
            let close = rest.find(skip_to).ok_or_else(|| bad("is cut short in the middle of markup"))?;
            let body = &rest[1..close];
            rest = &rest[close + skip_to.len()..];
            if kind.is_none() {
                continue;
            }
            tags += 1;
            if tags > MAX_TAGS {
                return Err(bad("has too many tags"));
            }
            if let Some(name) = body.strip_prefix('/') {
                let name = name.trim();
                if stack.pop() != Some(name) {
                    return Err(bad(&format!("closes `{name}` where it is not open")));
                }
                let body = bodies.pop().unwrap_or_default();
                atom.part_ended(&stack, name, body, &decode(text.trim()));
                atom.element_ended(&stack, name, &decode(text.trim()));
                text.clear();
                continue;
            }
            let empty = body.ends_with('/');
            let body = body.trim_end_matches('/');
            let name = body.split_whitespace().next().unwrap_or("");
            if name == "category"
                && let Some(term) = attribute(body, "term")
            {
                atom.category(&term);
            }
            text.clear();
            if !empty {
                if stack.len() >= MAX_DEPTH {
                    return Err(bad(&format!("nests deeper than {MAX_DEPTH} levels")));
                }
                stack.push(name);
                bodies.push(body);
                if name == "A:part" && stack.len() >= 2 && stack[stack.len() - 2] == "A:family" && atom.types.len() < MAX_TYPES {
                    atom.types.push(PartType::default());
                }
            }
        }
        if !stack.is_empty() {
            return Err(bad("is cut short: an element is never closed"));
        }
        Ok(atom)
    }

    /// An element ended with `text` inside it, under the elements in `parents`.
    fn element_ended(&mut self, parents: &[&str], name: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        let local = name.rsplit(':').next().unwrap_or(name);
        let plain = !name.contains(':');
        match (local, parents) {
            ("title", [entry]) if plain && *entry == "entry" => {
                self.title.get_or_insert_with(|| text.to_string());
            }
            ("updated", [entry]) if plain && *entry == "entry" => {
                self.updated.get_or_insert_with(|| text.to_string());
            }
            ("product-version", _) => {
                self.product_version.get_or_insert_with(|| text.to_string());
            }
            ("term", [.., "category"]) => self.category(text),
            _ => {}
        }
    }

    /// An element of a family's types or features ended: a type's name, or a parameter's value.
    fn part_ended(&mut self, parents: &[&str], name: &str, body: &str, text: &str) {
        let param = || PartParam {
            name: attribute(body, "displayName").unwrap_or_else(|| name.replace('_', " ")),
            origin: attribute(body, "type").unwrap_or_default(),
            kind: attribute(body, "typeOfParameter").unwrap_or_default(),
            units: attribute(body, "units").unwrap_or_default(),
            value: text.chars().take(1000).collect(),
        };
        match parents {
            [.., "A:family", "A:part"] => {
                let Some(t) = self.types.last_mut() else { return };
                if name == "title" {
                    t.name = text.chars().take(200).collect();
                } else if !name.contains(':') && t.params.len() < MAX_PARAMS {
                    t.params.push(param());
                }
            }
            [.., "A:features", "A:feature", "A:group"] if !name.contains(':') && self.features.len() < MAX_PARAMS => {
                self.features.push(param())
            }
            _ => {}
        }
    }

    fn category(&mut self, term: &str) {
        if term.contains('.') && term.chars().all(|c| c.is_ascii_digit() || c == '.') {
            self.omniclass.get_or_insert_with(|| term.to_string());
        }
        self.categories.push(term.to_string());
    }
}

/// `name="value"` inside a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!("{name}="))?;
    let rest = &tag[at + name.len() + 1..];
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let end = rest[1..].find(quote)?;
    Some(decode(&rest[1..1 + end]))
}

/// The five entities and numeric references.
fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').filter(|&semi| semi <= 10).and_then(|semi| {
            let name = &rest[1..semi];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            }?;
            Some((ch, semi + 1))
        });
        match decoded {
            Some((ch, used)) => {
                out.push(ch);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The first entry of the ZIP a project keeps in `ProjectInformation`, parsed as an Atom entry. `max_inflated` caps the
/// entry's size once inflated.
pub fn project_information(bytes: &[u8], max_inflated: usize) -> Result<Atom> {
    let bad = |why: &str| Error::Format(format!("ProjectInformation {why}"));
    let number = |at: usize, len: usize| -> Option<usize> {
        let b = bytes.get(at..at + len)?;
        Some(b.iter().rev().fold(0usize, |n, &x| n << 8 | usize::from(x)))
    };
    if bytes.get(..4) != Some(b"PK\x03\x04") {
        return Err(bad("is not a ZIP archive"));
    }
    let (method, size) = (number(8, 2), number(18, 4));
    let (name_len, extra_len) = (number(26, 2), number(28, 2));
    let (Some(method), Some(size), Some(name_len), Some(extra_len)) = (method, size, name_len, extra_len) else {
        return Err(bad("is cut short in its first entry's header"));
    };
    // The entry's name is skipped, never read.
    let data = bytes.get(30 + name_len + extra_len..).ok_or_else(|| bad("has no data after its first entry's header"))?;
    let limit = max_inflated.min(MAX_ATOM);
    let body = match method {
        0 => {
            let stored = data.get(..size).ok_or_else(|| bad("is cut short in its stored entry"))?;
            if stored.len() > limit {
                return Err(bad(&format!("holds an entry over the limit of {limit} bytes")));
            }
            stored.to_vec()
        }
        8 => {
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(data)
                .take(limit as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| bad(&format!("does not inflate: {e}")))?;
            if out.len() > limit {
                return Err(bad(&format!("holds an entry that inflates past the limit of {limit} bytes")));
            }
            out
        }
        other => return Err(bad(&format!("uses compression method {other}, which this reader does not know"))),
    };
    Atom::parse(&body)
}

impl crate::Revit {
    /// The document's Atom entry, from `PartAtom` (a family) or `ProjectInformation` (a project); none if the file has neither.
    pub fn document_atom(&mut self) -> Result<Option<Atom>> {
        if self.stream_len("PartAtom").is_some() {
            return Atom::parse(&self.read_stream("PartAtom")?).map(Some);
        }
        if self.stream_len("ProjectInformation").is_some() {
            let stored = self.read_stream("ProjectInformation")?;
            return project_information(&stored, MAX_ATOM).map(Some);
        }
        Ok(None)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod part_tests {
    use super::Atom;

    /// An entry written for this test, in the shape a family's has: its features, and two types with their values.
    const ENTRY: &str = r#"<entry xmlns="http://www.w3.org/2005/Atom" xmlns:A="urn:schemas-autodesk-com:partatom"><title>Valve</title>
<category><term>Pipe Accessories</term><scheme>adsk:revit:grouping</scheme></category>
<A:features><A:feature><A:title>Family Parameters</A:title><A:group><A:title>Other</A:title>
<Body_Colour displayName="Body Colour" type="custom" typeOfParameter="Text">Red</Body_Colour></A:group></A:feature></A:features>
<A:family type="user"><A:variationCount>2</A:variationCount>
<A:part type="user"><title>DN 50</title><Nominal_Diameter displayName="Nominal Diameter" type="custom" typeOfParameter="Length">50 mm</Nominal_Diameter><Voltage type="shared" typeOfParameter="Electrical Potential" units="V">24 V</Voltage></A:part>
<A:part type="user"><title>DN 100</title><Nominal_Diameter displayName="Nominal Diameter" type="custom" typeOfParameter="Length">0' - 4"</Nominal_Diameter></A:part>
</A:family></entry>"#;

    #[test]
    fn a_familys_types_and_their_values_are_read_with_its_features() {
        let a = Atom::parse(ENTRY.as_bytes()).unwrap();
        assert_eq!(a.types.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["DN 50", "DN 100"]);
        let first = &a.types[0].params;
        assert_eq!((first[0].name.as_str(), first[0].kind.as_str(), first[0].value.as_str()), ("Nominal Diameter", "Length", "50 mm"));
        // No displayName: the tag's name, its underscores spaces.
        assert_eq!((first[1].name.as_str(), first[1].origin.as_str(), first[1].units.as_str()), ("Voltage", "shared", "V"));
        assert_eq!(a.features.len(), 1);
        assert_eq!(a.features[0].value, "Red");
        assert!(a.categories.iter().any(|c| c == "Pipe Accessories"));
    }
}
