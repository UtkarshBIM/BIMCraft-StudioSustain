//! Colour plans, Revit's colour fill schemes: a plan's rooms, or the areas it shows, each filled by what one of its fields
//! says (its name, its department, how big it is), and the legend that says which colour is which.
//!
//! A view holds its [`ColourScheme`] in its graphics (`Graphics::colours`), so two plans of one level may be coloured two ways
//! and a view template may colour every plan that follows it. A value with no colour chosen takes the next of [`PALETTE`] that
//! none of the chosen has, in the order of the project's values, so it is one colour on every level.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ids::{Guid, Id, Key};
use crate::model::{Element, MAX_TEXT, Model};
use crate::rooms::Rooms;
use crate::schedule::{self, Kind};

/// The most colours a scheme chooses, and the most sizes it parts values at.
pub const MAX_COLOURS: usize = 2000;
pub const MAX_BANDS: usize = 50;

/// The colours values take in turn: soft enough to letter over, each far from those beside it.
pub const PALETTE: [[u8; 3]; 16] = [
    [166, 206, 227],
    [253, 205, 143],
    [178, 223, 168],
    [251, 180, 174],
    [203, 190, 226],
    [255, 242, 158],
    [153, 214, 205],
    [244, 190, 220],
    [214, 196, 166],
    [176, 196, 240],
    [205, 230, 130],
    [240, 170, 130],
    [200, 210, 215],
    [150, 200, 150],
    [225, 160, 190],
    [185, 175, 140],
];

/// What a plan colours its rooms or areas by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColourScheme {
    /// The field it goes by, as a schedule of rooms (or areas) names it: `Name`, `Level`, `Area`, a project parameter's name.
    pub by: String,
    /// The colours chosen, by what the field says (a band's by its label).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub colours: BTreeMap<String, [u8; 3]>,
    /// For a field that holds a number, where one band ends and the next starts, rising, as a schedule holds it (m², mm); none,
    /// a colour for each value.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<f64>,
}

impl ColourScheme {
    pub fn check(&self, m: &Model, of: &str) -> Result<(), String> {
        let fields = schedule::fields(m, of);
        let Some((_, kind)) = fields.iter().find(|(n, _)| *n == self.by) else {
            let names: Vec<&str> = fields.iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!("it colours by `{}`, no field of {of}s; there are: {}", self.by, names.join(", ")));
        };
        if self.colours.len() > MAX_COLOURS || self.bands.len() > MAX_BANDS {
            return Err(format!("a colour scheme holds up to {MAX_COLOURS} colours and {MAX_BANDS} bands"));
        }
        if let Some(n) = self.colours.keys().find(|n| n.chars().count() > MAX_TEXT) {
            return Err(format!("the value `{n}` is longer than {MAX_TEXT} characters"));
        }
        if !self.bands.is_empty() && matches!(kind, Kind::Text | Kind::YesNo) {
            return Err(format!("`{}` holds {}, which has no bands", self.by, schedule::holding(*kind)));
        }
        if self.bands.iter().any(|b| !b.is_finite()) || self.bands.windows(2).any(|w| w[0] >= w[1]) {
            return Err("a colour scheme's bands are numbers, each more than the one before".into());
        }
        Ok(())
    }

    /// The band `v` is in, from 0, and what it is called.
    fn band(&self, m: &Model, kind: Kind, v: f64) -> (usize, String) {
        let at = self.bands.iter().position(|b| v < *b).unwrap_or(self.bands.len());
        let said =
            |k: usize| self.bands.get(k).map_or_else(String::new, |b| schedule::shown_to(m.units, m.decimals, kind, &Value::from(*b)));
        let label = match at {
            0 => format!("< {}", said(0)),
            k if k == self.bands.len() => format!("≥ {}", said(k - 1)),
            k => format!("{} – {}", said(k - 1), said(k)),
        };
        (at, label)
    }
}

/// What a value is, for its place among the others: a band, a number or text.
#[derive(Clone, Debug, PartialEq)]
struct Place(f64, String);

impl Eq for Place {}
impl PartialOrd for Place {
    fn partial_cmp(&self, o: &Place) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Place {
    fn cmp(&self, o: &Place) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0).then_with(|| crate::titleblock::natural(&self.1, &o.1))
    }
}

/// What the plan `view` colours: its scheme, and the category it is of with the area scheme shown, if areas are.
pub struct Colouring<'a> {
    scheme: std::borrow::Cow<'a, ColourScheme>,
    areas: Option<String>,
}

/// The colours of what a level has, by id, and the legend: each value with its colour.
pub type Coloured = (BTreeMap<Id, [u8; 3]>, Vec<(String, [u8; 3])>);

impl<'a> Colouring<'a> {
    /// View `view`'s, where it has one.
    pub fn of(m: &'a Model, view: impl Key) -> Option<Colouring<'a>> {
        let g = crate::graphics::graphics_of(m, view)?.resolved(m);
        let areas = g.area_scheme.clone();
        let scheme = match g {
            std::borrow::Cow::Borrowed(g) => std::borrow::Cow::Borrowed(g.colours.as_ref()?),
            std::borrow::Cow::Owned(g) => std::borrow::Cow::Owned(g.colours?),
        };
        Some(Colouring { scheme, areas })
    }

    /// The scheme itself.
    pub fn scheme(&self) -> &ColourScheme {
        &self.scheme
    }

    /// The category it colours.
    pub fn category(&self) -> &'static str {
        if self.areas.is_some() { crate::areas::CATEGORY } else { "room" }
    }

    fn takes(&self, e: &Element) -> bool {
        match (e, &self.areas) {
            (Element::Area(a), Some(s)) => a.scheme == *s,
            (Element::Room(_), None) => true,
            _ => false,
        }
    }

    fn place(&self, m: &Model, id: Id, rooms: &Rooms) -> Option<Place> {
        let (kind, v) = schedule::field_value_with(m, id, &self.scheme.by, rooms)?;
        let number = v.as_f64();
        if let Some(n) = number.filter(|_| !self.scheme.bands.is_empty()) {
            let (k, label) = self.scheme.band(m, kind, n);
            return Some(Place(k as f64, label));
        }
        let said = schedule::shown_to(m.units, m.decimals, kind, &v);
        (!said.trim().is_empty()).then(|| Place(number.unwrap_or(0.0), said))
    }

    /// The colours of the rooms or areas `level` has, by id, and the legend: each value there with its colour, in order.
    pub fn on(&self, m: &Model, level: Guid, rooms: &Rooms) -> Coloured {
        let ids = m.rare(self.category());
        let here = |id: &Id| m.elements.get(*id).is_some_and(|e| self.takes(e) && m.level_of(e).is_some_and(|l| m.same(l, level)));
        let mine: BTreeMap<Id, Place> = ids.iter().filter(|id| here(id)).filter_map(|id| Some((*id, self.place(m, *id, rooms)?))).collect();
        let chosen = &self.scheme.colours;
        let mut colours: BTreeMap<String, [u8; 3]> = chosen.clone();
        // One here has no colour of its own: the whole project's values say which it takes.
        if mine.values().any(|p| !chosen.contains_key(&p.1)) {
            let all: BTreeSet<Place> = ids
                .iter()
                .filter(|id| m.elements.get(**id).is_some_and(|e| self.takes(e)))
                .filter_map(|id| mine.get(id).cloned().or_else(|| self.place(m, *id, rooms)))
                .collect();
            let taken: BTreeSet<[u8; 3]> = chosen.values().copied().collect();
            let mut free: Vec<[u8; 3]> = PALETTE.iter().filter(|c| !taken.contains(*c)).copied().collect();
            if free.is_empty() {
                free = PALETTE.to_vec();
            }
            let mut next = free.iter().cycle();
            for p in all {
                if !colours.contains_key(&p.1)
                    && let Some(c) = next.next()
                {
                    colours.insert(p.1, *c);
                }
            }
        }
        let legend: BTreeSet<&Place> = mine.values().collect();
        let legend = legend.into_iter().filter_map(|p| Some((p.1.clone(), *colours.get(&p.1)?))).collect();
        (mine.iter().filter_map(|(id, p)| Some((*id, *colours.get(&p.1)?))).collect(), legend)
    }
}

/// The rows of view `view`'s colour legend: each value on its level with its colour, in order; none where it colours nothing.
pub fn legend(m: &Model, view: Guid) -> Vec<(String, [u8; 3])> {
    let (Some(c), Some(level)) = (Colouring::of(m, view), m.plan_level(view)) else { return Vec::new() };
    c.on(m, m.guid(level), &Rooms::new(m)).1
}
