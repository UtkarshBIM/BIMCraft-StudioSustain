//! CAD drawings brought into a project: Revit's Import CAD and Link CAD. A project holds each drawing once, as a [`Cad`]: the
//! DXF it was read from, kept whole (deflated, in base64) so a file holds what the user brought in and reads it again as this
//! build does, and the drawing [`crate::dxf`] reads of it. A `CadImport` element places one on a level, in every plan of it or
//! in one view only. A linked one remembers its file, and `reload_cad` (and opening the project) reads it again.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use crate::curves::Curve;
use crate::dxf::{self, Color, Dxf, Entity, Shape};
use crate::geom::P2;
use crate::pen::Pen;
use crate::render::Rgb;

/// What reads a DWG drawing for a session: the DXF the file at a path becomes, and notes on what the read left out, or why it
/// can't be read. The core reads no DWG of its own; the apps hand their `Session` one (`bimcraft-dwg`, which reads it in a
/// child process), and a session without one says to save the drawing as DXF.
pub type DwgReader = Arc<dyn Fn(&std::path::Path) -> Result<(Vec<u8>, Vec<String>), String> + Send + Sync>;

/// Drawings one project may hold.
pub const MAX_CADS: usize = 64;
/// What a project's drawings may hold among them, bytes of DXF.
pub const MAX_HELD: usize = 512 << 20;
/// Entities a drawing needs before any of it counts as far from the rest: a sparse one is all bulk.
const BULK_FROM: usize = 20;
/// How many times the middle of a drawing's span an entity may lie beyond it before it's far from the rest.
const FAR: f64 = 20.0;

/// Where an import draws, Revit's Draw Layer: under the model (the background, as it comes in) or over it (the foreground).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DrawLayer {
    #[default]
    Background,
    Foreground,
}

impl DrawLayer {
    pub fn from_name(name: &str) -> Option<DrawLayer> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "background" | "back" => DrawLayer::Background,
            "foreground" | "front" => DrawLayer::Foreground,
            _ => return None,
        })
    }
}

/// How an import's colours are drawn: as the drawing has them, inverted (light on dark becomes dark on light), or all in the
/// view's ink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    #[default]
    Preserve,
    Invert,
    Black,
}

impl Colors {
    pub fn from_name(name: &str) -> Option<Colors> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "preserve" => Colors::Preserve,
            "invert" => Colors::Invert,
            "black" | "black and white" | "black_and_white" => Colors::Black,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Colors::Preserve => "preserve",
            Colors::Invert => "invert",
            Colors::Black => "black",
        }
    }
}

/// A drawing as a project holds it. Cheap to clone: the drawing is shared.
#[derive(Clone)]
pub struct Cad {
    /// The file's name, for people to know it by.
    source: String,
    /// Where it was read from, when it's linked: `reload_cad`, and opening the project, read it again from there.
    path: Option<String>,
    bytes: Arc<Vec<u8>>,
    dxf: Arc<Dxf>,
    /// The box round its bulk, drawing units: all of it but what lies far from the rest.
    bulk: Option<[P2; 2]>,
    /// How many of its entities lie far from the rest.
    far: usize,
    /// What a project file holds of it, made the first time it's saved.
    packed: Arc<OnceLock<CadFile>>,
}

impl std::fmt::Debug for Cad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cad({:?}, {} entities)", self.source, self.dxf.entities.len())
    }
}

impl PartialEq for Cad {
    fn eq(&self, other: &Cad) -> bool {
        self.source == other.source && self.path == other.path && (Arc::ptr_eq(&self.bytes, &other.bytes) || self.bytes == other.bytes)
    }
}

impl Cad {
    /// The drawing a DXF file's `bytes` hold, known by `source`, linked to `path` if it's given; or why it can't be held.
    pub fn new(source: &str, path: Option<String>, bytes: Vec<u8>) -> Result<Cad, String> {
        let dxf = dxf::read(&bytes)?;
        if dxf.entities.is_empty() {
            return Err("it draws nothing, in model space or in paper space".into());
        }
        let (bulk, far) = bulk(&dxf);
        Ok(Cad {
            source: source.chars().take(crate::model::MAX_TEXT).collect(),
            path: path.map(|p| p.chars().take(4096).collect()),
            bytes: Arc::new(bytes),
            dxf: Arc::new(dxf),
            bulk,
            far,
            packed: Arc::default(),
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// The file it's linked to, if it is.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// The same drawing, linked to `path` or not.
    pub fn linked(mut self, path: Option<String>) -> Cad {
        self.path = path;
        self.packed = Arc::default();
        self
    }

    pub fn dxf(&self) -> &Dxf {
        &self.dxf
    }

    /// Bytes of DXF it holds.
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Whether `bytes` are what it was read from.
    pub fn same_bytes(&self, bytes: &[u8]) -> bool {
        self.bytes.as_slice() == bytes
    }

    /// The box round its bulk, drawing units: what centring it and fitting a view to it go by.
    pub fn bulk(&self) -> Option<[P2; 2]> {
        self.bulk
    }

    /// How many of its entities lie far from the rest: the stray lines that make a drawing's extents huge.
    pub fn far(&self) -> usize {
        self.far
    }

    fn file(&self) -> &CadFile {
        self.packed.get_or_init(|| CadFile {
            source: self.source.clone(),
            path: self.path.clone(),
            dxf: crate::commands::base64(&crate::cloud::deflate(&self.bytes)),
        })
    }

    /// The colour an entity is drawn in when `colors` says how, or none for the view's ink: a colour by layer is its layer's,
    /// by block outside a block the ink's, index 7 the ink.
    pub fn color(&self, e: &Entity, colors: Colors) -> Option<Rgb> {
        let own = match e.color {
            Color::ByLayer => self.dxf.layer(&e.layer).map_or(Color::Index(7), |l| l.color),
            c => c,
        };
        let rgb = own.rgb()?;
        match colors {
            Colors::Preserve => Some(rgb),
            Colors::Invert => Some(Rgb(255 - rgb.0, 255 - rgb.1, 255 - rgb.2)),
            Colors::Black => None,
        }
    }

    /// The pen an entity is drawn with: its weight's, else its layer's, else the finest.
    pub fn pen(&self, e: &Entity) -> Pen {
        e.weight.or_else(|| self.dxf.layer(&e.layer).and_then(|l| l.weight)).filter(|w| *w > 0.0).map_or(Pen::FINE, Pen::nearest)
    }

    /// An entity's dash and gap, drawing units, when its linetype (its own, else its layer's) has dashes; times `ltscale`.
    pub fn dash(&self, e: &Entity) -> Option<[f64; 2]> {
        let name = e.linetype.as_deref().or_else(|| self.dxf.layer(&e.layer).map(|l| l.linetype.as_str()))?;
        let lt = self.dxf.linetypes.iter().find(|l| l.name.eq_ignore_ascii_case(name))?;
        let dash = lt.dashes.iter().copied().find(|d| *d > 0.0);
        let gap = lt.dashes.iter().copied().find(|d| *d < 0.0)?.abs();
        let k = self.dxf.ltscale;
        // A dot is drawn as a short dash.
        Some([dash.unwrap_or(gap / 4.0) * k, gap * k])
    }

    /// Whether an entity is drawn when the layers `hidden` are.
    pub fn shows(&self, e: &Entity, hidden: &BTreeSet<String>) -> bool {
        !hidden.contains(&e.layer)
    }
}

/// What a shape draws as lines, drawing units: each run of points, and whether it closes. A circle or an arc is points on it; a
/// point and a text draw none.
pub fn paths(shape: &Shape) -> Vec<(Vec<P2>, bool)> {
    match shape {
        Shape::Line(a, b) => vec![(vec![*a, *b], false)],
        Shape::Polyline { pts, closed } => vec![(pts.clone(), *closed)],
        Shape::Circle { c, r } => {
            let mut pts = dxf::arc_points(*c, *r, 0.0, 360.0);
            pts.pop();
            vec![(pts, true)]
        }
        Shape::Arc { c, r, start, end } => vec![(dxf::arc_points(*c, *r, *start, end - start), false)],
        Shape::Fill { rings, .. } => rings.iter().map(|r| (r.clone(), true)).collect(),
        Shape::Point(_) | Shape::Text { .. } => Vec::new(),
    }
}

/// What kind of entity a shape came from, as Query names it.
pub fn kind(shape: &Shape) -> &'static str {
    match shape {
        Shape::Line(..) => "line",
        Shape::Polyline { .. } => "polyline",
        Shape::Circle { .. } => "circle",
        Shape::Arc { .. } => "arc",
        Shape::Point(_) => "point",
        Shape::Text { .. } => "text",
        Shape::Fill { .. } => "hatch",
    }
}

/// How far a shape is from `p`, drawing units: from its lines, a point or a text's point; 0 inside a fill.
fn distance(shape: &Shape, p: P2) -> f64 {
    match shape {
        Shape::Point(q) | Shape::Text { at: q, .. } => q.dist(p),
        Shape::Fill { rings, .. } if rings.iter().filter(|r| crate::geom::contains(r, p)).count() % 2 == 1 => 0.0,
        _ => paths(shape)
            .iter()
            .flat_map(|(pts, closed)| {
                let close = (*closed).then(|| pts.last().copied().zip(pts.first().copied())).flatten();
                pts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).chain(close).collect::<Vec<_>>()
            })
            .map(|(a, b)| crate::geom::dist_to_segment(p, a, b))
            .fold(f64::INFINITY, f64::min),
    }
}

/// The entity of a placed drawing nearest `at` in plan within `reach` mm, of those it shows, and how far it is, mm.
pub fn nearest<'c>(cad: &'c Cad, ci: &crate::model::CadImport, at: P2, reach: f64) -> Option<(&'c Entity, f64)> {
    let q = crate::model::cad_unplace(ci, at);
    let reach = reach / ci.scale;
    cad.dxf()
        .entities
        .iter()
        .filter(|e| cad.shows(e, &ci.hidden))
        .filter(|e| {
            let [lo, hi] = e.shape.bounds();
            q.0 >= lo.0 - reach && q.0 <= hi.0 + reach && q.1 >= lo.1 - reach && q.1 <= hi.1 + reach
        })
        .map(|e| (e, distance(&e.shape, q)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, d)| (e, d * ci.scale))
}

/// A curve of a drawing placed as `ci` is.
fn placed(c: &Curve, ci: &crate::model::CadImport) -> Curve {
    let place = crate::model::cad_place(ci);
    c.scaled(P2(0.0, 0.0), ci.scale).map(|p| place(p * (1.0 / ci.scale)))
}

/// What Pick Lines may take of an entity, drawing units, each with how far it is from `q`: a line, an arc or a circle as itself;
/// a polyline's segments, each a line or an arc; an ellipse, a spline. Of a run of short chords as an arc is drawn in a drawing
/// flattened, the arc they lie on ([`arc_of`]). Points and text have none.
fn curves(e: &dxf::Entity) -> Vec<Curve> {
    let on = |c: P2, r: f64, deg: f64| {
        let (s, k) = deg.to_radians().sin_cos();
        c + P2(r * k, r * s)
    };
    if !e.curves.is_empty() {
        return e.curves.clone();
    }
    match &e.shape {
        Shape::Line(a, b) => vec![Curve::line(*a, *b)],
        Shape::Circle { c, r } => vec![Curve::Circle { centre: *c, radius: *r }],
        Shape::Arc { c, r, start, end } => {
            let sweep = (end - start).rem_euclid(360.0);
            if sweep < 1e-9 {
                vec![Curve::Circle { centre: *c, radius: *r }]
            } else {
                vec![Curve::arc(on(*c, *r, *start), on(*c, *r, *end), sweep)]
            }
        }
        Shape::Polyline { .. } | Shape::Fill { .. } => {
            paths(&e.shape).into_iter().flat_map(|(pts, closed)| unflattened(pts, closed)).collect()
        }
        Shape::Point(_) | Shape::Text { .. } => Vec::new(),
    }
}

/// How many chords in a row it takes to be read as an arc: fewer, and they are corners.
const ARC_CHORDS: usize = 4;
/// The most, degrees, an arc's chords turn from one to the next: a hexagon's sides (60) and an octagon's (45) are sides.
const ARC_TURN: f64 = 31.0;

/// The segments through `pts`, with each run of [`ARC_CHORDS`] or more equal chords that keep turning by the same angle as the
/// one arc they were flattened from: a circle, when they go all the way round.
fn unflattened(mut pts: Vec<P2>, closed: bool) -> Vec<Curve> {
    pts.dedup();
    if closed && pts.len() > 2 && pts.first() != pts.last() {
        pts.extend(pts.first().copied());
    }
    let turn = |i: usize| -> Option<f64> {
        let (a, b, c) = (*pts.get(i)?, *pts.get(i + 1)?, *pts.get(i + 2)?);
        let (u, v) = (b - a, c - b);
        let t = u.cross(v).atan2(u.dot(v)).to_degrees();
        let even = (u.length() - v.length()).abs() <= 0.02 * u.length();
        (even && t.abs() > 0.05 && t.abs() <= ARC_TURN).then_some(t)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while let (Some(&a), Some(&b)) = (pts.get(i), pts.get(i + 1)) {
        let mut n = 1;
        if let Some(first) = turn(i) {
            while turn(i + n - 1).is_some_and(|t| (t - first).abs() <= 0.04 * first.abs().max(1.0)) {
                n += 1;
            }
            if n >= ARC_CHORDS
                && let Some(&end) = pts.get(i + n)
            {
                let sweep = first * n as f64;
                if end.dist(a) <= 1e-6 * (1.0 + a.length()) && (sweep.abs() - 360.0).abs() < 10.0 {
                    // The chords' corners are on it.
                    let radius = a.dist(b) / (2.0 * (first.to_radians().abs() / 2.0).sin());
                    let sum = pts.get(i..i + n).unwrap_or_default().iter().fold(P2(0.0, 0.0), |s, p| s + *p);
                    out.push(Curve::Circle { centre: sum * (1.0 / n as f64), radius });
                    i += n;
                    continue;
                }
                if sweep.abs() < 355.0 {
                    out.push(Curve::arc(a, end, sweep));
                    i += n;
                    continue;
                }
            }
        }
        out.push(Curve::line(a, b));
        i += 1;
    }
    out
}

/// The entity of a placed drawing nearest `at` in plan, of those it shows, within `reach` mm: its curves, drawing units, and
/// which of them is nearest.
fn nearest_entity(cad: &Cad, ci: &crate::model::CadImport, at: P2, reach: f64) -> Option<(usize, Vec<Curve>, usize)> {
    let q = crate::model::cad_unplace(ci, at);
    let within = reach / ci.scale;
    let mut best: Option<(f64, usize, Vec<Curve>, usize)> = None;
    for (n, e) in cad.dxf().entities.iter().enumerate().filter(|(_, e)| cad.shows(e, &ci.hidden)) {
        let [lo, hi] = e.shape.bounds();
        if q.0 < lo.0 - within || q.0 > hi.0 + within || q.1 < lo.1 - within || q.1 > hi.1 + within {
            continue;
        }
        let near = best.as_ref().map_or(within, |b| b.0);
        // What is drawn of it says whether it is worth making its curves.
        if distance(&e.shape, q) > near && !matches!(e.shape, Shape::Fill { .. }) {
            continue;
        }
        let all = curves(e);
        let found = all.iter().enumerate().map(|(i, c)| (c.dist(q), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        // Its own curve, not its chords, so a hair further than what is drawn is as near.
        if let Some((d, i)) = found
            && (d <= near || (best.is_none() && d <= 1.5 * within))
        {
            best = Some((d, n, all, i));
        }
    }
    best.map(|(_, n, all, i)| (n, all, i))
}

/// The line of a placed drawing nearest `at` in plan, of those it shows, within `reach` mm: what Pick Lines draws along, in
/// the model's millimetres. A line, an arc, a circle, an ellipse or a spline comes as itself; a polyline or a hatch's boundary as
/// its segment nearest `at`, a line or an arc. Points and text have no line to pick.
pub fn nearest_line(cad: &Cad, ci: &crate::model::CadImport, at: P2, reach: f64) -> Option<Curve> {
    let (_, all, i) = nearest_entity(cad, ci, at, reach)?;
    all.get(i).map(|c| placed(c, ci))
}

/// The most curves Tab takes together.
const MAX_CHAIN: usize = 2_000;
/// How close two ends meet to be one line's going on, mm in the model.
const CHAIN_GAP: f64 = 1.0;

/// The line [`nearest_line`] finds with all that goes on from it, end to end, as Tab takes them in Revit: a polyline whole, and
/// lines, arcs and splines drawn one by one, on past each end while just one more starts there. In order, each running on from
/// the one before.
pub fn chain_at(cad: &Cad, ci: &crate::model::CadImport, at: P2, reach: f64) -> Vec<Curve> {
    let Some((n, all, i)) = nearest_entity(cad, ci, at, reach) else { return Vec::new() };
    let Some(seed) = all.get(i) else { return Vec::new() };
    if seed.is_closed() {
        return vec![placed(seed, ci)];
    }
    let gap = (CHAIN_GAP / ci.scale).max(1e-9);
    let cell = |p: P2| ((p.0 / gap).floor() as i64, (p.1 / gap).floor() as i64);
    // Every open curve shown, by its ends.
    let mut lines: Vec<Curve> = Vec::new();
    let mut ends: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut start = 0;
    for (k, e) in cad.dxf().entities.iter().enumerate().filter(|(_, e)| cad.shows(e, &ci.hidden)) {
        if matches!(e.shape, Shape::Fill { .. }) && k != n {
            continue;
        }
        for (j, c) in curves(e).into_iter().enumerate().filter(|(_, c)| !c.is_closed() && c.start().dist(c.end()) > 0.0) {
            if (k, j) == (n, i) {
                start = lines.len();
            }
            for p in [c.start(), c.end()] {
                ends.entry(cell(p)).or_default().push(lines.len());
            }
            lines.push(c);
        }
    }
    let mut used = std::collections::HashSet::from([start]);
    // On from `p`: the one other line with an end there, run from it; none where there is no other, or a choice.
    let mut on = |p: P2| -> Option<Curve> {
        let (x, y) = cell(p);
        let mut found: Vec<usize> = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|k| ends.get(&k))
            .flatten()
            .copied()
            .filter(|l| lines.get(*l).is_some_and(|c| c.start().dist(p) <= gap || c.end().dist(p) <= gap))
            .collect();
        found.sort_unstable();
        found.dedup();
        found.retain(|l| !used.contains(l));
        let [one] = found.as_slice() else { return None };
        used.insert(*one);
        let c = lines.get(*one)?;
        Some(if c.start().dist(p) <= gap { c.clone() } else { c.reversed() })
    };
    let mut chain = std::collections::VecDeque::from([seed.clone()]);
    while chain.len() < MAX_CHAIN
        && let Some(next) = chain.back().and_then(|c| on(c.end()))
    {
        chain.push_back(next);
    }
    while chain.len() < MAX_CHAIN
        && let Some(before) = chain.front().and_then(|c| on(c.start()))
    {
        chain.push_front(before.reversed());
    }
    chain.iter().map(|c| placed(c, ci)).collect()
}

/// How many of a drawing's entities have an elevation, and their range, mm (drawing units times `scale`), all together and
/// by layer: what tells an agent a drawing is a contour map. With none, only `{"count": 0}`.
pub fn elevations(cad: &Cad, scale: f64) -> serde_json::Value {
    use std::collections::BTreeMap;
    let mm = |z: f64| crate::commands::hundredth(z * scale);
    let mut all: Option<(usize, f64, f64)> = None;
    let mut layers: BTreeMap<&str, (usize, f64, f64)> = BTreeMap::new();
    let add = |(n, a, b): (usize, f64, f64), (lo, hi): (f64, f64)| (n + 1, a.min(lo), b.max(hi));
    for e in &cad.dxf().entities {
        let Some(range) = e.z.as_ref().and_then(dxf::Z::range) else { continue };
        let first = (0, range.0, range.1);
        all = Some(add(all.unwrap_or(first), range));
        let layer = layers.entry(&e.layer).or_insert(first);
        *layer = add(*layer, range);
    }
    let Some((count, lo, hi)) = all else { return serde_json::json!({"count": 0}) };
    let by_layer: serde_json::Map<String, serde_json::Value> = layers
        .into_iter()
        .map(|(name, (n, a, b))| (name.to_string(), serde_json::json!({"count": n, "min": mm(a), "max": mm(b)})))
        .collect();
    serde_json::json!({"count": count, "min": mm(lo), "max": mm(hi), "layers": by_layer})
}

/// The box round a drawing's bulk, and how many of its entities lie far from it: past [`FAR`] times the span of the middle
/// of its entities (the 2nd to the 98th of each hundred, along each axis) beyond it.
fn bulk(d: &Dxf) -> (Option<[P2; 2]>, usize) {
    let boxes: Vec<[P2; 2]> = d.entities.iter().map(|e| e.shape.bounds()).collect();
    if boxes.len() < BULK_FROM {
        return (dxf::union(boxes), 0);
    }
    let mid = |b: &[P2; 2]| (b[0] + b[1]) * 0.5;
    let mut xs: Vec<f64> = boxes.iter().map(|b| mid(b).0).collect();
    let mut ys: Vec<f64> = boxes.iter().map(|b| mid(b).1).collect();
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let at = |v: &[f64], q: usize| v.get((v.len() - 1) * q / 100).copied().unwrap_or(0.0);
    let (lo, hi) = (P2(at(&xs, 2), at(&ys, 2)), P2(at(&xs, 98), at(&ys, 98)));
    let reach = ((hi.0 - lo.0).max(hi.1 - lo.1) * FAR).max(1.0);
    let (lo, hi) = (lo - P2(reach, reach), hi + P2(reach, reach));
    let near = |b: &[P2; 2]| b[0].0 <= hi.0 && b[1].0 >= lo.0 && b[0].1 <= hi.1 && b[1].1 >= lo.1;
    let far = boxes.iter().filter(|b| !near(b)).count();
    (dxf::union(boxes.into_iter().filter(near)), far)
}

/// How a drawing goes in a project file: its DXF deflated (zlib) and in base64.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CadFile {
    source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    dxf: String,
}

impl Serialize for Cad {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.file().serialize(s)
    }
}

impl Cad {
    /// A drawing as a file holds it, unpacking no more than `most` bytes.
    fn from_file(f: CadFile, most: usize) -> Result<Cad, String> {
        let bytes = crate::cloud::inflate_of("a CAD drawing", &f.dxf, most.min(dxf::MAX_BYTES))?;
        let cad = Cad::new(&f.source, f.path.clone(), bytes).map_err(|e| format!("CAD drawing `{}`: {e}", f.source))?;
        let _ = cad.packed.set(f);
        Ok(cad)
    }
}

impl<'de> Deserialize<'de> for Cad {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Cad, D::Error> {
        Cad::from_file(CadFile::deserialize(d)?, dxf::MAX_BYTES).map_err(serde::de::Error::custom)
    }
}

/// A project file's drawings (`Model::cads`), read no further than a project may hold: the entry past [`MAX_CADS`] is refused
/// before it's unpacked, and each is unpacked to no more than what the others leave of [`MAX_HELD`].
pub(crate) fn deserialize_cads<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::collections::BTreeMap<String, Cad>, D::Error> {
    use serde::de::{Error, MapAccess, Visitor};
    struct Cads;
    impl<'de> Visitor<'de> for Cads {
        type Value = std::collections::BTreeMap<String, Cad>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of CAD drawings")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            let (mut cads, mut held) = (Self::Value::new(), 0_usize);
            while let Some(name) = a.next_key::<String>()? {
                if cads.len() >= MAX_CADS {
                    return Err(A::Error::custom(format!("the file holds more than {MAX_CADS} CAD drawings, all a project may hold")));
                }
                let left = MAX_HELD.saturating_sub(held);
                let cad = Cad::from_file(a.next_value()?, left).map_err(A::Error::custom)?;
                held += cad.len();
                cads.insert(name, cad);
            }
            Ok(cads)
        }
    }
    d.deserialize_map(Cads)
}
