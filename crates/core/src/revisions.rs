//! Revisions, Revit's Sheet Issues/Revisions: each with a number, a date and what changed, in order of issue.
//!
//! A revision is a library entry ([`crate::library::Kind::Revision`]), named by its number ("1", "B"). A revision cloud says
//! which it marks (`DetailLine::revision`); one that names no revision of the project keeps what was typed. A sheet's revisions
//! are those of the clouds on it and on the views placed on it, with those it lists itself (`Sheet::revisions`), and it prints
//! them in a table over its title box, or where its title block says ([`RevisionTable`]).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::ids::{Guid, Key};
use crate::model::{Element, MAX_TEXT, Model};

/// The most revisions a project holds.
pub const MAX_REVISIONS: usize = 1000;
/// The most rows a title block's revision table shows.
pub const MAX_ROWS: usize = 50;

/// A revision, by its number in the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Revision {
    /// Its place among them, from 1.
    pub order: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Issued, no cloud is added to it and it isn't changed until it is taken back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub issued: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issued_to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issued_by: String,
}

impl Revision {
    pub fn check(&self, number: &str) -> Result<(), String> {
        if number.trim().is_empty() || number.chars().count() > 32 {
            return Err(format!("a revision's number is 1 to 32 characters, not `{number}`"));
        }
        for (what, t) in
            [("date", &self.date), ("description", &self.description), ("issued_to", &self.issued_to), ("issued_by", &self.issued_by)]
        {
            if t.chars().count() > MAX_TEXT {
                return Err(format!("revision {number}: its {what} is longer than {MAX_TEXT} characters"));
            }
        }
        Ok(())
    }
}

/// Where a title block prints its sheet's revisions: a table `width` wide from `at`, its bottom left corner (its top left where
/// it runs `down`), mm from the title block's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionTable {
    pub at: P2,
    pub width: f64,
    /// The most it shows, the latest ones.
    #[serde(default = "five")]
    pub rows: usize,
    /// Its rows run down from its headings, rather than up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub down: bool,
}

fn five() -> usize {
    5
}

impl RevisionTable {
    pub fn check(&self) -> Result<(), String> {
        let fits = |v: f64| v.is_finite() && v.abs() <= crate::titleblock::MAX_SIZE;
        if !fits(self.at.0) || !fits(self.at.1) || !fits(self.width) || self.width < 40.0 {
            return Err(format!("its revision table stands within {} mm and is at least 40 mm wide", crate::titleblock::MAX_SIZE));
        }
        if !(1..=MAX_ROWS).contains(&self.rows) {
            return Err(format!("its revision table shows 1 to {MAX_ROWS} revisions, not {}", self.rows));
        }
        Ok(())
    }
}

/// The project's revisions, in order.
pub fn list(m: &Model) -> Vec<(&str, &Revision)> {
    let mut out: Vec<(&str, &Revision)> = m.revisions.iter().map(|(n, r)| (n.as_str(), r)).collect();
    out.sort_by(|a, b| a.1.order.cmp(&b.1.order).then_with(|| crate::titleblock::natural(a.0, b.0)));
    out
}

/// The number after `last`: 1 after none, 4 after 3, C after B, P02 after P01.
pub fn after(last: Option<&str>) -> String {
    let Some(last) = last.map(str::trim).filter(|l| !l.is_empty()) else { return "1".into() };
    let digits = last.len() - last.chars().rev().take_while(char::is_ascii_digit).count();
    if let Ok(n) = last[digits..].parse::<u64>()
        && let Some(next) = n.checked_add(1)
    {
        return format!("{}{next:0width$}", &last[..digits], width = last.len() - digits);
    }
    // Letters, as columns of a sheet go: Z then AA.
    let mut letters: Vec<char> = last.chars().collect();
    for k in (0..letters.len()).rev() {
        match letters[k] {
            'Z' => letters[k] = 'A',
            'z' => letters[k] = 'a',
            c @ ('A'..='Y' | 'a'..='y') => {
                letters[k] = char::from((c as u8) + 1);
                return letters.into_iter().collect();
            }
            _ => return format!("{last} 2"),
        }
    }
    let first = letters.first().copied().unwrap_or('A');
    std::iter::once(first).chain(letters).collect()
}

/// The revisions sheet `id` carries, by number in order: of the clouds on it and on the views on it, and those it lists.
pub fn on_sheet(m: &Model, id: impl Key) -> Vec<(&str, &Revision)> {
    let guid = m.guid(id);
    let Some(sheet) = m.sheet(guid) else { return Vec::new() };
    if m.revisions.is_empty() {
        return Vec::new();
    }
    let views = views_on(m, guid);
    let marked: BTreeSet<&str> = clouds(m).filter(|(_, l)| views.contains(&l.view)).filter_map(|(_, l)| l.revision.as_deref()).collect();
    list(m).into_iter().filter(|(n, _)| marked.contains(n) || sheet.revisions.iter().any(|r| r == n)).collect()
}

/// Sheet `sheet` and the views placed on it.
pub fn views_on(m: &Model, sheet: Guid) -> BTreeSet<Guid> {
    m.on_sheet(sheet)
        .into_iter()
        .filter_map(|v| match m.elements.get(v) {
            Some(Element::Viewport(vp)) => Some(vp.view),
            _ => None,
        })
        .chain(std::iter::once(sheet))
        .collect()
}

/// The project's revision clouds.
pub fn clouds(m: &Model) -> impl Iterator<Item = (crate::ids::Id, &crate::lines::DetailLine)> {
    m.elements.iter().filter_map(|(id, e)| match e {
        Element::DetailLine(l) if l.cloud.is_some() => Some((*id, l)),
        _ => None,
    })
}
