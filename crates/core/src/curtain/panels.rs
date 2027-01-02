//! Curtain panels that aren't flat ([`PanelForm`]): a sheet with holes, folded, raised to a point or cut into blades, and a family the
//! user modelled, stretched to each cell. Whichever it is, a panel fills the box its cell leaves it: as wide and as high as the
//! cell, and as deep as its type's `thickness`, so what a flat panel keeps clear of, it does. A cell a shaped wall or a turned
//! pattern cuts keeps what of the form lies inside it.
//!
//! A panel's triangles are made when something draws it, and once ([`Modelled`]); what they come to is known before, so that
//! a wall of too many draws its panels flat rather than fill the memory.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use super::{MAX_SIZE, Shape};
use crate::csg;
use crate::family::{self, Val};
use crate::geom::{self, P2};
use crate::library::Kind;
use crate::model::Model;
use crate::view3d::P3;

type Tri = [P3; 3];

/// Folds, blades or holes across one panel, at most.
const MAX_REPEATS: usize = 400;
/// Holes in one panel, at most.
const MAX_HOLES: usize = 2000;
/// Triangles one wall's formed panels may have together.
const MAX_WALL: usize = 250_000;
/// The least hole, pitch and spacing, mm.
const LEAST: f64 = 2.0;
/// How near a panel's edge a hole may come, mm.
const EDGE: f64 = 0.5;

/// What a curtain panel is made as, where it isn't flat. Sizes in mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "form", rename_all = "lowercase", deny_unknown_fields)]
pub enum PanelForm {
    /// A family's type, its front to the exterior, its `Width` and `Height` set to the cell's where it has them and stretched
    /// to the cell where it hasn't.
    Family {
        family: String,
        #[serde(rename = "type")]
        type_name: String,
    },
    /// Holes `hole` across in rows, `spacing` apart along and `rise` apart up: round, or `square`; `length` up, slots.
    Perforated {
        #[serde(default = "hole")]
        hole: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<f64>,
        #[serde(default = "spacing")]
        spacing: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rise: Option<f64>,
        /// What is left whole round the panel's edge.
        #[serde(default = "hole")]
        margin: f64,
        #[serde(default)]
        square: bool,
        /// Every other row half a spacing along.
        #[serde(default)]
        staggered: bool,
    },
    /// A `sheet` mm sheet folded every `pitch`, `flat` of each fold flat (0: pleats; more: a corrugated sheet's ribs). The
    /// folds run up the panel, or along it.
    Folded {
        #[serde(default = "pitch")]
        pitch: f64,
        #[serde(default)]
        flat: f64,
        #[serde(default = "sheet")]
        sheet: f64,
        #[serde(default = "yes")]
        upright: bool,
    },
    /// A sheet raised to a point over the panel's middle.
    Pyramid {
        #[serde(default = "sheet")]
        sheet: f64,
    },
    /// Blades `sheet` thick every `spacing`, falling `angle` degrees toward the exterior; `upright`, fins turned that much.
    Louvred {
        #[serde(default = "spacing")]
        spacing: f64,
        #[serde(default = "sheet")]
        sheet: f64,
        #[serde(default = "angle")]
        angle: f64,
        #[serde(default)]
        upright: bool,
    },
}

fn hole() -> f64 {
    40.0
}
fn spacing() -> f64 {
    100.0
}
fn pitch() -> f64 {
    200.0
}
fn sheet() -> f64 {
    3.0
}
fn angle() -> f64 {
    30.0
}
fn yes() -> bool {
    true
}

/// The forms `type` takes by name, each with what its sizes start as.
pub const FORMS: [&str; 4] = ["perforated", "folded", "pyramid", "louvred"];

impl PanelForm {
    /// The form of this name, its sizes what they start as.
    pub fn named(name: &str) -> Option<PanelForm> {
        FORMS.contains(&name).then(|| serde_json::from_value(serde_json::json!({ "form": name })).ok()).flatten()
    }

    /// Its name, as [`FORMS`] has it.
    pub fn name(&self) -> &'static str {
        match self {
            PanelForm::Family { .. } => "family",
            PanelForm::Perforated { .. } => "perforated",
            PanelForm::Folded { .. } => "folded",
            PanelForm::Pyramid { .. } => "pyramid",
            PanelForm::Louvred { .. } => "louvred",
        }
    }

    /// What a type made of it is thick, where nothing says: a flat sheet's own gauge, a folded one's folds, a family's own depth.
    pub fn depth(&self, m: &Model) -> Option<f64> {
        match self {
            PanelForm::Family { .. } => {
                let (lo, hi) = extent(&pieces(m, self, None)?)?;
                Some(((hi[1] - lo[1]) * 100.0).round() / 100.0).filter(|d| *d > 0.0)
            }
            PanelForm::Perforated { .. } => Some(3.0),
            PanelForm::Folded { .. } => Some(60.0),
            PanelForm::Pyramid { .. } => Some(150.0),
            PanelForm::Louvred { .. } => Some(75.0),
        }
    }

    /// What's wrong with it in a panel `thickness` mm thick, saying what to fix.
    pub(crate) fn check(&self, m: &Model, thickness: f64) -> Result<(), String> {
        let within = |what: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("its form's `{what}` {v}; it is from {lo} to {hi}")) }
        };
        let gauge = |v: f64| within("sheet", v, 0.1, MAX_SIZE).and_then(|()| within("sheet", v, 0.1, thickness));
        match self {
            PanelForm::Family { family, type_name } => {
                let Some(f) = m.families.get(family) else {
                    return Err(format!("the project has no family `{family}`: load or model it first"));
                };
                if f.category.is_annotation() {
                    return Err(format!("`{family}` is an annotation family: a panel's has a shape in 3D"));
                }
                if !f.types.contains_key(type_name) {
                    let names: Vec<&str> = f.types.keys().map(String::as_str).collect();
                    return Err(format!("family `{family}` has no type `{type_name}` (it has: {})", names.join(", ")));
                }
                Ok(())
            }
            PanelForm::Perforated { hole, length, spacing, rise, margin, .. } => {
                let (length, rise) = (length.unwrap_or(*hole), rise.unwrap_or(spacing + length.unwrap_or(*hole) - hole));
                within("hole", *hole, LEAST, MAX_SIZE)?;
                within("length", length, *hole, MAX_SIZE)?;
                within("spacing", *spacing, LEAST, MAX_SIZE)?;
                within("rise", rise, LEAST, MAX_SIZE)?;
                within("margin", *margin, 0.0, MAX_SIZE)?;
                if *spacing < hole + 1.0 || rise < length + 1.0 {
                    return Err(format!(
                        "its holes, {hole} by {length} mm, touch {spacing} mm apart along and {rise} mm up: leave 1 mm or more between"
                    ));
                }
                Ok(())
            }
            PanelForm::Folded { pitch, flat, sheet, .. } => {
                within("pitch", *pitch, LEAST, MAX_SIZE)?;
                within("flat", *flat, 0.0, 0.9)?;
                gauge(*sheet)
            }
            PanelForm::Pyramid { sheet } => gauge(*sheet),
            PanelForm::Louvred { spacing, sheet, angle, .. } => {
                within("spacing", *spacing, LEAST, MAX_SIZE)?;
                within("angle", *angle, 0.0, 80.0)?;
                gauge(*sheet)
            }
        }
    }

    /// The family and the type it names.
    pub(crate) fn names_mut(&mut self, f: &mut dyn FnMut(&Kind, &mut String)) {
        if let PanelForm::Family { family, type_name } = self {
            crate::library::family_and_type(family, type_name, f);
        }
    }
}

/// A family form's solids in the family's own axes, its width and height `cell`'s where it has such parameters: kept with the
/// project's copies. None where it isn't a family's or the family makes nothing.
fn pieces(m: &Model, form: &PanelForm, cell: Option<[f64; 2]>) -> Option<Arc<Vec<family::Piece>>> {
    let PanelForm::Family { family, type_name } = form else { return None };
    let f = m.families.get(family)?;
    let mut seeds = BTreeMap::new();
    for (name, v) in [family::WIDTH, family::HEIGHT].into_iter().zip(cell.into_iter().flatten()) {
        let word = m.language.word(name);
        if let Some(p) = f.parameters.iter().find(|p| (p.name == name || p.name == word) && p.formula.is_none()) {
            seeds.insert(p.name.clone(), Val::Number(v));
        }
    }
    let of = |seeds: &BTreeMap<String, Val>| {
        let values = f.values_seeded(type_name, &BTreeMap::new(), family::DEFAULT_WALL, seeds).ok()?;
        f.pieces(&values).ok().filter(|p| p.iter().any(|p| !p.tris.is_empty()))
    };
    let key = (family.clone(), type_name.clone(), false, format!("curtain panel {seeds:?}"));
    // A size its formulas can't take: as its type has it, stretched.
    let made = m.derived.shape(&m.families, &key, || of(&seeds).or_else(|| of(&BTreeMap::new())).unwrap_or_default());
    (!made.is_empty()).then_some(made)
}

/// The corners of the box round `pieces`, where it has any size.
fn extent(pieces: &[family::Piece]) -> Option<(P3, P3)> {
    let mut points = pieces.iter().flat_map(|p| p.tris.iter().flatten()).filter(|p| p.iter().all(|v| v.is_finite()));
    let first = *points.next()?;
    let (lo, hi) = points.fold((first, first), |(lo, hi), p| {
        (std::array::from_fn(|k| f64::min(lo[k], p[k])), std::array::from_fn(|k| f64::max(hi[k], p[k])))
    });
    (0..3).all(|k| hi[k] - lo[k] > 1e-6).then_some((lo, hi))
}

/// Triangles of one material, "" being the panel's type's.
pub type Group = (String, Vec<Tri>);

/// What a panel's shape is made as: its form, and its triangles once something asked for them.
#[derive(Clone, Debug, Default)]
pub struct Modelled {
    form: Option<PanelForm>,
    pieces: Arc<Vec<family::Piece>>,
    made: OnceLock<Vec<Group>>,
}

impl PartialEq for Modelled {
    fn eq(&self, o: &Modelled) -> bool {
        self.form == o.form && (Arc::ptr_eq(&self.pieces, &o.pieces) || self.pieces == o.pieces)
    }
}

impl Modelled {
    /// Its triangles by material, from `s`'s centre as (along, across, up): none where its form leaves nothing of it.
    pub(super) fn groups(&self, s: &Shape) -> &[Group] {
        self.made.get_or_init(|| build(self, s).into_iter().filter(|(_, t)| !t.is_empty()).collect())
    }

    /// What tells its shape from another of its size.
    pub(crate) fn key(&self) -> String {
        format!("{:?}", self.form)
    }
}

/// Gives `shapes`' panels their types' forms, each shape as many parts as `count` says. The types of a wall with more in them
/// than it draws, which stay flat.
pub(super) fn give(m: &Model, shapes: &mut [Shape], count: &[usize]) -> Vec<String> {
    let mut total = 0_usize;
    let mut flat: Vec<String> = Vec::new();
    for (i, s) in shapes.iter_mut().enumerate().filter(|(_, s)| s.kind == super::PartKind::Panel) {
        let Some(form) = m.types.curtain_panel.get(&s.type_name).and_then(|t| t.form.as_ref()) else { continue };
        let made = match form {
            PanelForm::Family { .. } => pieces(m, form, Some([s.size[0], s.size[1]])),
            _ => Some(Arc::default()),
        };
        let Some(made) = made else { continue };
        let n =
            cost(form, s.size, &made).and_then(|n| n.checked_mul(count.get(i).copied().unwrap_or(1))).and_then(|n| total.checked_add(n));
        match n.filter(|n| *n <= MAX_WALL) {
            Some(n) => {
                total = n;
                s.modelled = Some(Arc::new(Modelled { form: Some(form.clone()), pieces: made, made: OnceLock::new() }));
            }
            None if !flat.contains(&s.type_name) => flat.push(s.type_name.clone()),
            None => {}
        }
    }
    // A wall's panels of a type are alike: none of it formed where some can't be.
    for s in shapes.iter_mut().filter(|s| flat.contains(&s.type_name)) {
        s.modelled = None;
    }
    flat
}

/// How many triangles a panel of `size` takes, about; none past what one panel may.
fn cost(form: &PanelForm, size: [f64; 3], pieces: &[family::Piece]) -> Option<usize> {
    let whole = [-size[0] / 2.0, size[0] / 2.0, -size[1] / 2.0, size[1] / 2.0];
    Some(match form {
        PanelForm::Family { .. } => pieces.iter().map(|p| p.tris.len()).sum(),
        PanelForm::Perforated { .. } => {
            let (rows, columns, ..) = holes_in(form, whole)?;
            let n = rows.checked_mul(columns).filter(|n| *n <= MAX_HOLES)?;
            12 + n * (4 * sides(form, n) + 4)
        }
        PanelForm::Folded { pitch, upright, .. } => 32 * repeats(size[usize::from(!upright)], *pitch),
        PanelForm::Pyramid { .. } => 16,
        PanelForm::Louvred { spacing, upright, .. } => 12 * repeats(size[usize::from(!upright)], *spacing),
    })
}

/// How many steps of about `step` fill `length`.
fn repeats(length: f64, step: f64) -> usize {
    ((length / step).round() as usize).clamp(1, MAX_REPEATS)
}

/// The sides a round hole is drawn with, fewer where there are many.
fn sides(form: &PanelForm, holes: usize) -> usize {
    match form {
        PanelForm::Perforated { square: true, .. } => 4,
        _ if holes <= 100 => 16,
        _ if holes <= 400 => 12,
        _ if holes <= 1000 => 8,
        _ => 6,
    }
}

/// The rows and columns of holes a perforated panel `[u0, u1, v0, v1]` takes, and how far apart they are up and along.
fn holes_in(form: &PanelForm, [u0, u1, v0, v1]: [f64; 4]) -> Option<(usize, usize, f64, f64)> {
    let PanelForm::Perforated { hole, length, spacing, rise, margin, .. } = form else { return None };
    let length = length.unwrap_or(*hole);
    let rise = rise.unwrap_or(spacing + length - hole);
    let fit = |room: f64, size: f64, step: f64| {
        let left = room - 2.0 * margin.max(EDGE) - size;
        if left < 0.0 { 0 } else { (left / step + 1e-9).floor() as usize + 1 }
    };
    Some((fit(v1 - v0, length, rise), fit(u1 - u0, *hole, *spacing), rise, *spacing))
}

/// The box `[u0, u1, v0, v1]` on the wall's face round a shape: round its face, where it is cut.
fn bounds(s: &Shape) -> [f64; 4] {
    let half = [s.size[0] / 2.0, s.size[1] / 2.0];
    match &s.face {
        None => [-half[0], half[0], -half[1], half[1]],
        Some(face) => face.iter().fold([f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY], |b, c| {
            [b[0].min(c[0]), b[1].max(c[0]), b[2].min(c[1]), b[3].max(c[1])]
        }),
    }
}

fn build(x: &Modelled, s: &Shape) -> Vec<Group> {
    let Some(form) = &x.form else { return Vec::new() };
    let b = bounds(s);
    let half = s.size[2] / 2.0;
    if b.iter().any(|v| !v.is_finite()) {
        return Vec::new();
    }
    let own = |t: Vec<Tri>| vec![(String::new(), t)];
    let made = match form {
        PanelForm::Family { .. } => stretched(&x.pieces, b, half),
        PanelForm::Perforated { .. } => return own(perforated(form, s, b)),
        PanelForm::Folded { pitch, flat, sheet, upright } => own(folded(*pitch, *flat, *sheet, *upright, b, half)),
        PanelForm::Pyramid { sheet } => match raised(s, *sheet, half) {
            Some(t) => return own(t),
            None => own(point(&rect(b), *sheet, half)),
        },
        PanelForm::Louvred { spacing, sheet, angle, upright } => own(louvred(*spacing, *sheet, *angle, *upright, b, half)),
    };
    if s.face.is_none() {
        return made;
    }
    // What of it lies inside the cell: cut with the cell's own prism, a little deeper than the panel.
    let cell = Shape { modelled: None, size: [s.size[0], s.size[1], s.size[2] + 2.0], ..s.clone() }.tris();
    let mut meter = csg::Meter::default();
    made.into_iter().map(|(name, t)| Some((name, csg::intersect(&t, &cell, &mut meter).ok()?))).collect::<Option<_>>().unwrap_or_default()
}

fn rect([u0, u1, v0, v1]: [f64; 4]) -> Vec<P2> {
    vec![P2(u0, v0), P2(u1, v0), P2(u1, v1), P2(u0, v1)]
}

/// A family's solids stretched to fill the box: its front, its own -y, to the exterior.
fn stretched(pieces: &[family::Piece], [u0, u1, v0, v1]: [f64; 4], half: f64) -> Vec<Group> {
    let Some((lo, hi)) = extent(pieces) else { return Vec::new() };
    let to = |v: f64, k: usize, from: f64, to: f64| from + (v - lo[k]) / (hi[k] - lo[k]) * (to - from);
    // Turned half round: seen from outside, its left is the wall's right.
    let at = |p: P3| [to(p[0], 0, u1, u0), to(p[1], 1, half, -half), to(p[2], 2, v0, v1)];
    let mut out: Vec<Group> = Vec::new();
    for p in pieces {
        let tris = p.tris.iter().filter(|t| t.iter().flatten().all(|v| v.is_finite())).map(|t| t.map(at));
        match out.iter_mut().find(|(n, _)| *n == p.material) {
            Some((_, all)) => all.extend(tris),
            None => out.push((p.material.clone(), tris.collect())),
        }
    }
    out
}

/// The panel's own prism with holes through it: those that stand their margin clear of its edges.
fn perforated(form: &PanelForm, s: &Shape, b: [f64; 4]) -> Vec<Tri> {
    let PanelForm::Perforated { hole, length, margin, square, staggered, .. } = form else { return Vec::new() };
    let Some((rows, columns, rise, spacing)) = holes_in(form, b) else { return Vec::new() };
    if rows.saturating_mul(columns) > 2 * MAX_HOLES {
        return Vec::new();
    }
    let length = length.unwrap_or(*hole);
    let n = sides(form, rows.saturating_mul(columns));
    // A hole about its centre, grown by `by`: clockwise, as a face's holes are.
    let ring = |by: f64| -> Vec<P2> {
        let r = hole / 2.0 + by;
        if *square {
            let h = length / 2.0 + by;
            return vec![P2(-r, -h), P2(-r, h), P2(r, h), P2(r, -h)];
        }
        let straight = (length - hole) / 2.0;
        (0..n)
            .map(|i| {
                let (sin, cos) = (-std::f64::consts::TAU * (i as f64 + 0.5) / n as f64).sin_cos();
                P2(r * cos, r * sin + if sin > 0.0 { straight } else { -straight })
            })
            .collect()
    };
    let (cut, clear) = (ring(0.0), ring(margin.max(EDGE) - 0.01));
    let pairs = |r: &[P2]| r.iter().map(|c| [c.0, c.1]).collect::<Vec<[f64; 2]>>();
    let outline: Vec<P2> = s.face.as_ref().map_or_else(|| rect(b), |f| f.iter().map(|c| P2(c[0], c[1])).collect());
    let taken: Vec<Vec<P2>> = s.holes.iter().map(|h| h.iter().map(|c| P2(c[0], c[1])).collect()).collect();
    let whole = s.face.is_none();
    let stands = |c: P2| {
        whole || {
            let round: Vec<P2> = clear.iter().map(|q| *q + c).collect();
            round.iter().all(|q| geom::contains(&outline, *q) && !taken.iter().any(|h| geom::contains(h, *q)))
                && !outline.iter().chain(taken.iter().flatten()).any(|q| geom::contains(&round, *q))
        }
    };
    let middle = P2((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0);
    let mut holes = s.holes.clone();
    for r in 0..rows {
        let along = if *staggered && r % 2 == 1 { columns.saturating_sub(1) } else { columns };
        for k in 0..along {
            let c = middle + P2((k as f64 - (along as f64 - 1.0) / 2.0) * spacing, (r as f64 - (rows as f64 - 1.0) / 2.0) * rise);
            if stands(c) {
                holes.push(pairs(&cut.iter().map(|q| *q + c).collect::<Vec<_>>()));
            }
        }
    }
    Shape { modelled: None, face: Some(pairs(&outline)), holes, ..s.clone() }.tris()
}

/// What lies between two lines of as many points, `lo` and `hi`, each (run, across) with `hi` outside, pulled from `e0` to `e1`:
/// up the face (`upright`), its run along the wall; or along the wall, its run up it.
fn pulled(out: &mut Vec<Tri>, lo: &[P2], hi: &[P2], [e0, e1]: [f64; 2], upright: bool) {
    let at = |p: P2, e: f64| if upright { [p.0, p.1, e] } else { [e, p.1, p.0] };
    let first = out.len();
    let mut quad = |a: P3, b: P3, c: P3, d: P3| out.extend([[a, b, c], [a, c, d]]);
    for (l, h) in lo.windows(2).zip(hi.windows(2)) {
        quad(at(l[0], e1), at(l[1], e1), at(h[1], e1), at(h[0], e1));
        quad(at(l[0], e0), at(h[0], e0), at(h[1], e0), at(l[1], e0));
        quad(at(l[0], e0), at(l[1], e0), at(l[1], e1), at(l[0], e1));
        quad(at(h[1], e0), at(h[0], e0), at(h[0], e1), at(h[1], e1));
    }
    if let (Some(l), Some(h)) = (lo.first(), hi.first()) {
        quad(at(*h, e0), at(*l, e0), at(*l, e1), at(*h, e1));
    }
    if let (Some(l), Some(h)) = (lo.last(), hi.last()) {
        quad(at(*l, e0), at(*h, e0), at(*h, e1), at(*l, e1));
    }
    if !upright {
        // Its run up the face turns it over.
        out.iter_mut().skip(first).for_each(|t| t.swap(1, 2));
    }
}

/// The run and the pull of a form that repeats: along the wall and up it, or the other way.
fn ways([u0, u1, v0, v1]: [f64; 4], upright: bool) -> ([f64; 2], [f64; 2]) {
    if upright { ([u0, u1], [v0, v1]) } else { ([v0, v1], [u0, u1]) }
}

fn folded(pitch: f64, flat: f64, sheet: f64, upright: bool, b: [f64; 4], half: f64) -> Vec<Tri> {
    let ([a, z], pull) = ways(b, upright);
    let n = repeats(z - a, pitch);
    let p = (z - a) / n as f64;
    let sheet = sheet.min(half);
    let (crest, valley) = (half, sheet - half);
    let mut line = Vec::with_capacity(4 * n + 1);
    for i in 0..n {
        let s = a + p * i as f64;
        line.push(P2(s, crest));
        if flat > 0.0 {
            line.push(P2(s + flat * p / 2.0, crest));
        }
        line.push(P2(s + p / 2.0, valley));
        if flat > 0.0 {
            line.push(P2(s + (1.0 + flat) * p / 2.0, valley));
        }
    }
    line.push(P2(z, crest));
    let under: Vec<P2> = line.iter().map(|q| P2(q.0, q.1 - sheet)).collect();
    let mut out = Vec::with_capacity(8 * line.len() + 4);
    pulled(&mut out, &under, &line, pull, upright);
    out
}

fn louvred(spacing: f64, sheet: f64, angle: f64, upright: bool, b: [f64; 4], half: f64) -> Vec<Tri> {
    let ([a, z], pull) = ways(b, upright);
    let sheet = sheet.min((z - a) / 2.0);
    // What a blade falls from its inner edge to its outer one.
    let fall = (2.0 * half * angle.to_radians().tan()).min(z - a - sheet).max(0.0);
    let n = repeats(z - a, spacing);
    let step = if n > 1 { (z - a - sheet - fall) / (n as f64 - 1.0) } else { 0.0 };
    // Blades a steep fall leaves no room between are fewer.
    let (n, step) = if n > 1 && step < sheet * 1.2 { (1, 0.0) } else { (n, step) };
    let start = if n > 1 { a + fall } else { (a + z + fall - sheet) / 2.0 };
    let mut out = Vec::with_capacity(12 * n);
    for i in 0..n {
        let s = start + step * i as f64;
        pulled(&mut out, &[P2(s, -half), P2(s + sheet, -half)], &[P2(s - fall, half), P2(s - fall + sheet, half)], pull, upright);
    }
    out
}

/// A cell's own outline raised to a point over its middle, where every edge sees that.
fn raised(s: &Shape, sheet: f64, half: f64) -> Option<Vec<Tri>> {
    if !s.holes.is_empty() {
        return None;
    }
    let ring: Vec<P2> = s.face.as_ref().map_or_else(|| rect(bounds(s)), |f| f.iter().map(|c| P2(c[0], c[1])).collect());
    let c = geom::centroid(&ring);
    let sees = ring.len() >= 3 && geom::ring_edges(&ring).all(|(a, b)| (b - a).cross(c - a) > 1e-6);
    sees.then(|| point(&ring, sheet, half))
}

fn point(ring: &[P2], sheet: f64, half: f64) -> Vec<Tri> {
    let c = geom::centroid(ring);
    let sheet = sheet.min(half);
    let at = |p: P2, across: f64| [p.0, across, p.1];
    let mut out = Vec::with_capacity(ring.len() * 4);
    for (a, b) in geom::ring_edges(ring) {
        out.push([at(a, sheet - half), at(c, half), at(b, sheet - half)]);
        out.push([at(a, -half), at(b, -half), at(c, half - sheet)]);
        out.push([at(a, -half), at(a, sheet - half), at(b, sheet - half)]);
        out.push([at(a, -half), at(b, sheet - half), at(b, -half)]);
    }
    out
}

/// What a wall too many of whose panels' triangles there are is said to have, before the types.
pub const TOO_MANY: &str = "has more holes, folds or faces in its panels than it draws, so these panel types are drawn flat; space them \
                            further apart or make the panels larger";
