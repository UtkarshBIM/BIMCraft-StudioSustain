//! Components made from what they are for, and made again when it changes: a wall sweep along walls' faces, a slab edge, a fascia
//! and a gutter along a floor's or a roof's edges, a hanger over a run, a cap on a run's open end, a flexible duct or pipe
//! through its points, and model text. Each is a [`Component`] whose family holds its shape as a mesh, so plans, sections, 3D,
//! IFC and schedules draw it as any other; [`Made`], kept on the component, says what it is made of. [`keep`] runs after each
//! command: what a command moved, resized or deleted takes its sweeps, hangers and caps with it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Category, Family, Form, IfcClass};
use crate::geom::{self, P2};
use crate::ids::{Changed, Guid};
use crate::model::{Component, Element, Id, MAX_COORD, Model};
use crate::walls;

pub mod fixings;
pub mod forms;

pub use fixings::{JOININGS, Joining, Mesh, Sizes};
pub use forms::{Faces, Head, Side, Solid};

type P3 = [f64; 3];
type Tri = [P3; 3];

/// The most points a profile or a path takes, and the most letters a model text.
pub const MAX_PROFILE: usize = 200;
pub const MAX_LETTERS: usize = 500;
/// How much material hangs past a trapeze's load on each side, mm.
const PAST: f64 = 50.0;
/// How near two ends are to be one, mm.
const NEAR: f64 = 1.0;

/// Which edge a sweep runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Along {
    /// A wall's exterior face, and its interior one.
    Exterior,
    Interior,
    /// A floor's edges, its profile's origin on the top corner.
    Slab,
    /// A roof's edges, its profile's origin on the top corner.
    Roof,
    /// A roof's level edges alone, its eaves.
    Eaves,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hanging {
    /// A strap round the run and one rod, for a round run.
    Clevis,
    /// A channel under the run and a rod each side.
    Trapeze,
}

/// What an end of a flexible run is joined to: a run's end (0 its start, 1 its end) or a component's connector, by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub element: Guid,
    pub port: usize,
}

/// How each of an array's elements stands from the one before it; `last`, the first to the last, the rest spaced between.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Linear { by: P3 },
    Radial { about: P2, angle: f64 },
}

/// The copies `array` made, for their number and their spacing to change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Array {
    /// The elements of each, the first those repeated.
    pub items: Vec<Vec<Guid>>,
    pub step: Step,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last: bool,
}

impl Array {
    /// How far item `i` of `n` stands from the first: a shift, or an angle in its first number.
    pub fn place(&self, i: usize, n: usize) -> P3 {
        let gaps = n.saturating_sub(1).max(1);
        match &self.step {
            Step::Linear { by } => mul(*by, i as f64 / if self.last { gaps as f64 } else { 1.0 }),
            // All the way round, the last would stand on the first.
            Step::Radial { angle, .. } => {
                let over = if !self.last {
                    1
                } else if angle.abs() > 359.99 {
                    n.max(1)
                } else {
                    gaps
                };
                [angle * i as f64 / over as f64, 0.0, 0.0]
            }
        }
    }
}

/// A sweep or a reveal of a wall type, which every wall of it has: as [`Made::Sweep`] says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeSweep {
    pub profile: Vec<P2>,
    #[serde(default)]
    pub height: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_top: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interior: bool,
    #[serde(default)]
    pub out: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

/// The most sweeps a wall type has.
pub const MOST_TYPE_SWEEPS: usize = 50;

impl TypeSweep {
    /// Itself along `hosts`, as the sweep `at` of type `name`.
    pub fn along(&self, hosts: Vec<Guid>, name: &str, at: usize) -> Made {
        let t = self.clone();
        Made::Sweep {
            name: if t.cut { "Wall Reveal" } else { "Wall Sweep" }.into(),
            hosts,
            along: if t.interior { Along::Interior } else { Along::Exterior },
            edges: Vec::new(),
            profile: t.profile,
            height: t.height,
            from_top: t.from_top,
            out: t.out,
            material: t.material,
            cut: t.cut,
            of: Some((name.into(), at)),
        }
    }

    /// The sweep `made` is, for a type to have.
    pub fn from(made: &Made) -> Option<TypeSweep> {
        let Made::Sweep { along, profile, height, from_top, out, material, cut, .. } = made else { return None };
        Some(TypeSweep {
            profile: profile.clone(),
            height: *height,
            from_top: *from_top,
            interior: *along == Along::Interior,
            out: *out,
            material: material.clone(),
            cut: *cut,
        })
    }
}

/// What a component is made of, for it to be made again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Made {
    /// `profile` ([x out from the edge, y up], counter-clockwise) swept along the edges of `hosts`.
    Sweep {
        name: String,
        hosts: Vec<Guid>,
        along: Along,
        /// The edges of a floor or a roof it runs on, by number; none, all of them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edges: Vec<usize>,
        profile: Vec<P2>,
        /// Up from the walls' base (or, `from_top`, from their top), or from the slab's top edge, mm.
        #[serde(default)]
        height: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        from_top: bool,
        /// Out from the face, mm.
        #[serde(default)]
        out: f64,
        #[serde(default)]
        material: String,
        /// A reveal: a groove cut into the walls it runs along, its profile's x how far in.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        cut: bool,
        /// The wall type whose sweep it is, and which of its sweeps: one along all the walls of the type on a level.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<(String, usize)>,
    },
    Hanger {
        run: Guid,
        /// How far along the run from its start, mm.
        at: f64,
        shape: Hanging,
        /// The rods' diameter, mm.
        rod: f64,
        /// The top of its rods, mm over the project's zero; none, the underside of what is over it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<f64>,
        #[serde(default)]
        material: String,
    },
    Cap {
        run: Guid,
        end: bool,
    },
    /// The mullions of a glazed roof: bars on a grid over each of its faces, and along their edges.
    Mullions {
        hosts: Vec<Guid>,
        /// How far apart they stand along the eaves and up the slope, mm; 0, none that way.
        across: f64,
        up: f64,
        /// Each bar's width on the face and its depth through it, mm.
        width: f64,
        depth: f64,
        #[serde(default)]
        material: String,
    },
    Flex {
        /// `duct` or `pipe`.
        run: String,
        /// Its points in its own axes, mm.
        points: Vec<P3>,
        diameter: f64,
        #[serde(default)]
        ends: [Option<Joint>; 2],
        #[serde(default)]
        material: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        system: String,
    },
    Text {
        text: String,
        /// The height of its letters and how deep they are, mm.
        size: f64,
        depth: f64,
        font: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        bold: bool,
        /// Lying on its level, read from above; else upright.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flat: bool,
        #[serde(default)]
        material: String,
    },
    /// A solid drawn in the project itself, Revit's Model In-Place, or, `void`, one that cuts `hosts`.
    Form {
        name: String,
        solid: Solid,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        void: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<Guid>,
        /// What it is, for IFC: one of [`CLASSES`]; none, no class of its own.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        class: String,
        #[serde(default)]
        material: String,
    },
    /// The hole in wall `host` that wall `wall` stands in: Revit's Automatically Embed.
    Embed {
        host: Guid,
        wall: Guid,
    },
    /// What beam `by` takes out of beam `beam`, `gap` mm clear of it: Revit's Cope.
    Cope {
        beam: Guid,
        by: Guid,
        gap: f64,
    },
    /// A curtain system on the faces of `hosts`: mullions as a glazed roof's, and glass between them.
    Skin {
        hosts: Vec<Guid>,
        #[serde(default)]
        faces: Faces,
        across: f64,
        up: f64,
        width: f64,
        depth: f64,
        /// How thick its panes are, mm; 0, none.
        glass: f64,
        /// How far out from the faces its middle is, mm.
        #[serde(default)]
        out: f64,
        #[serde(default)]
        material: String,
        #[serde(default)]
        pane: String,
        #[serde(default, skip_serializing_if = "Lay::plain")]
        lay: Lay,
    },
    /// A region of a face of `host` with a finish of its own, `thickness` mm out from it: Revit's Split Face, and a sub-division of
    /// the ground.
    Patch {
        name: String,
        host: Guid,
        side: Side,
        ring: Vec<P2>,
        thickness: f64,
        #[serde(default)]
        material: String,
    },
    /// What widens a column's head under a slab.
    Capital {
        column: Guid,
        shape: Head,
        width: f64,
        depth: f64,
        height: f64,
        #[serde(default)]
        material: String,
    },
    /// Plates across a beam: at its ends, `past` mm past its section, and, `spacing` mm apart at most, stiffeners within it.
    Plates {
        beam: Guid,
        #[serde(default)]
        ends: bool,
        #[serde(default)]
        spacing: f64,
        thickness: f64,
        #[serde(default)]
        past: f64,
        #[serde(default)]
        material: String,
    },
    /// Panels with open joints on the faces of `hosts`: a rainscreen cladding, or, on `spiders`, point-fixed glass.
    Cladding {
        hosts: Vec<Guid>,
        #[serde(default)]
        faces: Faces,
        across: f64,
        up: f64,
        joint: f64,
        thickness: f64,
        /// How far out from the faces its middle is, mm.
        out: f64,
        /// How far each other row's joints are moved on, a share of a panel.
        #[serde(default)]
        stagger: f64,
        #[serde(default)]
        spiders: bool,
        #[serde(default)]
        material: String,
        /// The spiders'.
        #[serde(default)]
        metal: String,
        #[serde(default, skip_serializing_if = "Lay::plain")]
        lay: Lay,
    },
    /// A welded mesh in a slab or a wall, behind its face `side`, or, `bottom`, over a slab's underside.
    Mesh {
        host: Guid,
        side: Side,
        #[serde(default)]
        bottom: bool,
        mesh: Mesh,
        #[serde(default)]
        material: String,
    },
    /// A bolted joint at a beam's end, on the face of `support`.
    Joint {
        beam: Guid,
        end: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        support: Option<Guid>,
        joining: Joining,
        sizes: Sizes,
        #[serde(default)]
        material: String,
    },
}

/// What a form drawn in the project may be, by the name a command takes, with its IFC class and predefined type.
pub const CLASSES: [(&str, &str, &str); 14] = [
    ("generic", "IFCBUILDINGELEMENTPROXY", "NOTDEFINED"),
    ("wall", "IFCWALL", "NOTDEFINED"),
    ("floor", "IFCSLAB", "FLOOR"),
    ("roof", "IFCROOF", "NOTDEFINED"),
    ("ceiling", "IFCCOVERING", "CEILING"),
    ("column", "IFCCOLUMN", "COLUMN"),
    ("beam", "IFCBEAM", "BEAM"),
    ("footing", "IFCFOOTING", "NOTDEFINED"),
    ("member", "IFCMEMBER", "NOTDEFINED"),
    ("plate", "IFCPLATE", "NOTDEFINED"),
    ("covering", "IFCCOVERING", "CLADDING"),
    ("railing", "IFCRAILING", "NOTDEFINED"),
    ("furniture", "IFCFURNISHINGELEMENT", "NOTDEFINED"),
    ("pipe", "IFCPIPESEGMENT", "NOTDEFINED"),
];

/// A component as its [`Made`] says it is now.
struct Built {
    /// The family's name where any of its shape is the same; none, one of its own.
    name: Option<String>,
    family: Family,
    at: P3,
    angle: f64,
    tilt: Option<[P3; 2]>,
}

fn sub(a: P3, b: P3) -> P3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add(a: P3, b: P3) -> P3 {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul(a: P3, k: f64) -> P3 {
    a.map(|v| v * k)
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3) -> Option<P3> {
    let l = len(a);
    (l > 1e-9).then(|| mul(a, 1.0 / l))
}
fn hundredth(x: f64) -> f64 {
    (x * 100.0).round() / 100.0 + 0.0
}
fn number(x: f64) -> String {
    format!("{}", (x * 10.0).round() / 10.0 + 0.0)
}

/// The profiles a sweep takes by name, `w` deep out from the edge and `h` high, from its origin on the edge.
pub const PROFILES: [&str; 6] = ["rectangle", "cornice", "chair_rail", "slab_edge", "fascia", "gutter"];

/// Profile `name` made `w` by `h`, counter-clockwise; none for a name that isn't one.
pub fn profile(name: &str, w: f64, h: f64) -> Option<Vec<P2>> {
    Some(match name {
        "rectangle" => vec![P2(0.0, 0.0), P2(w, 0.0), P2(w, h), P2(0.0, h)],
        // Out in a cove and a step, its top flat: under a ceiling.
        "cornice" => {
            let mut ring = vec![P2(0.0, 0.0), P2(w * 0.15, 0.0), P2(w * 0.15, h * 0.1)];
            ring.extend((1..=6).map(|i| {
                let a = f64::from(i) * 15.0_f64.to_radians();
                P2(w * (0.15 + 0.75 * (1.0 - a.cos())), h * (0.1 + 0.75 * a.sin()))
            }));
            ring.extend([P2(w, h * 0.85), P2(w, h), P2(0.0, h)]);
            ring
        }
        // Rounded over its front.
        "chair_rail" => {
            let mut ring = vec![P2(0.0, 0.0)];
            ring.extend((0..=8).map(|i| {
                let a = (f64::from(i) * 22.5 - 90.0).to_radians();
                P2(w * (0.4 + 0.6 * a.cos()), h * (0.5 + 0.5 * a.sin()))
            }));
            ring.push(P2(0.0, h));
            ring
        }
        // Down from the top of the edge.
        "slab_edge" | "fascia" => vec![P2(0.0, -h), P2(w, -h), P2(w, 0.0), P2(0.0, 0.0)],
        // A box gutter's sheet, its back on the edge.
        "gutter" => {
            let t = (w.min(h) * 0.03).clamp(1.0, 5.0);
            vec![P2(0.0, -h), P2(w, -h), P2(w, -h * 0.1), P2(w - t, -h * 0.1), P2(w - t, -h + t), P2(t, -h + t), P2(t, 0.0), P2(0.0, 0.0)]
        }
        _ => return None,
    })
}

/// `profile` swept along `path`, its x to the right of the way the path runs and its y up, mitred at each corner: closed at its
/// ends, or round a `closed` path.
pub fn sweep(path: &[P3], closed: bool, profile: &[P2]) -> Vec<Tri> {
    let mut pts: Vec<P3> = Vec::with_capacity(path.len());
    for p in path {
        if pts.last().is_none_or(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > 0.1) {
            pts.push(*p);
        }
    }
    if closed && pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.1) {
        pts.pop();
    }
    let n = pts.len();
    if n < 2 || profile.len() < 3 {
        return Vec::new();
    }
    let closed = closed && n > 2;
    let mut profile = profile.to_vec();
    if geom::area(&profile) < 0.0 {
        profile.reverse();
    }
    // The right of each segment.
    let right = |a: P3, b: P3| {
        let d = P2(b[0] - a[0], b[1] - a[1]).unit();
        P2(d.1, -d.0)
    };
    let segs: Vec<P2> = (0..if closed { n } else { n - 1 }).map(|i| right(pts[i], pts[(i + 1) % n])).collect();
    let rings: Vec<Vec<P3>> = (0..n)
        .map(|i| {
            let before = if i > 0 {
                segs.get(i - 1)
            } else if closed {
                segs.last()
            } else {
                None
            };
            let (a, b) = match (before, segs.get(i)) {
                (Some(a), Some(b)) => (*a, *b),
                (Some(a), None) | (None, Some(a)) => (*a, *a),
                (None, None) => (P2(0.0, 0.0), P2(0.0, 0.0)),
            };
            // A corner folding back on itself isn't mitred without end.
            let k = 1.0 + a.dot(b);
            let out = if k < 0.1 { b } else { (a + b) * (1.0 / k) };
            profile.iter().map(|q| [pts[i][0] + out.0 * q.0, pts[i][1] + out.1 * q.0, pts[i][2] + q.1]).collect()
        })
        .collect();
    let m = profile.len();
    let mut out = Vec::new();
    for i in 0..segs.len() {
        let (r, s) = (&rings[i], &rings[(i + 1) % n]);
        for j in 0..m {
            let k = (j + 1) % m;
            out.push([r[k], r[j], s[j]]);
            out.push([r[k], s[j], s[k]]);
        }
    }
    if !closed {
        let face = geom::triangulate(&profile);
        for [a, b, c] in face {
            out.push([rings[0][a], rings[0][b], rings[0][c]]);
            out.push([rings[n - 1][a], rings[n - 1][c], rings[n - 1][b]]);
        }
    }
    out
}

/// A tube of `radii` (outside, one for each of `path`'s points) along `path`, closed at its ends.
fn tube(path: &[P3], radii: &[f64], sides: usize) -> Vec<Tri> {
    let n = path.len().min(radii.len());
    if n < 2 {
        return Vec::new();
    }
    let way = |i: usize| unit(sub(path[(i + 1).min(n - 1)], path[i.saturating_sub(1)])).unwrap_or([0.0, 0.0, 1.0]);
    let first = way(0);
    let mut u = unit(cross([0.0, 0.0, 1.0], first)).unwrap_or([1.0, 0.0, 0.0]);
    let mut rings: Vec<Vec<P3>> = Vec::with_capacity(n);
    for i in 0..n {
        let d = way(i);
        // Carried along without a twist.
        u = unit(sub(u, mul(d, dot(u, d)))).unwrap_or(u);
        let v = cross(d, u);
        rings.push(
            (0..sides)
                .map(|k| {
                    let a = k as f64 / sides as f64 * std::f64::consts::TAU;
                    add(path[i], add(mul(u, radii[i] * a.cos()), mul(v, radii[i] * a.sin())))
                })
                .collect(),
        );
    }
    let mut out = Vec::new();
    for w in rings.windows(2) {
        for j in 0..sides {
            let k = (j + 1) % sides;
            out.push([w[0][j], w[0][k], w[1][k]]);
            out.push([w[0][j], w[1][k], w[1][j]]);
        }
    }
    for k in 1..sides - 1 {
        out.push([rings[0][0], rings[0][k + 1], rings[0][k]]);
        out.push([rings[n - 1][0], rings[n - 1][k], rings[n - 1][k + 1]]);
    }
    out
}

/// A box between two corners.
fn block(lo: P3, hi: P3) -> Vec<Tri> {
    let c =
        |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
    [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
        .into_iter()
        .flat_map(|[a, b, d, e]| [[c(a), c(b), c(d)], [c(a), c(d), c(e)]])
        .collect()
}

/// `points` as a smooth line through them, setting off along `ways` where its ends have one: its points, at most `step` apart.
pub fn curve(points: &[P3], ways: [Option<P3>; 2], step: f64) -> Vec<P3> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let tangent = |i: usize| -> P3 {
        let own = if i == 0 {
            ways[0]
        } else if i == n - 1 {
            ways[1].map(|w| mul(w, -1.0))
        } else {
            None
        };
        own.or_else(|| unit(sub(points[(i + 1).min(n - 1)], points[i.saturating_sub(1)]))).unwrap_or([1.0, 0.0, 0.0])
    };
    let mut out = vec![points[0]];
    for i in 0..n - 1 {
        let (p, q) = (points[i], points[i + 1]);
        let l = len(sub(q, p));
        let (a, b) = (mul(tangent(i), l), mul(tangent(i + 1), l));
        let k = ((l / step.max(1.0)).ceil() as usize).clamp(4, 200);
        for j in 1..=k {
            let t = j as f64 / k as f64;
            let (t2, t3) = (t * t, t * t * t);
            let h = [2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2];
            out.push(add(add(mul(p, h[0]), mul(a, h[1])), add(mul(q, h[2]), mul(b, h[3]))));
        }
    }
    out
}

/// The underside of the lowest floor or roof over `p`, more than `clear` mm over it; none where nothing is.
pub fn overhead(m: &Model, p: P3, clear: f64) -> Option<f64> {
    let q = P2(p[0], p[1]);
    m.elements
        .values()
        .flat_map(|e| match e {
            Element::Floor(f) => m.floor_slabs(f),
            Element::Roof(r) => m.roof_slabs(r),
            _ => Vec::new(),
        })
        .filter_map(|(ring, _)| {
            let flat: Vec<P2> = ring.iter().map(|c| P2(c[0], c[1])).collect();
            geom::contains(&flat, q).then(|| walls::Plane::of(&ring).map(|plane| plane.at(q))).flatten()
        })
        .filter(|z| *z > p[2] + clear)
        .min_by(f64::total_cmp)
}

/// The top of the rods of a hanger at `p`: the underside of what is over it, else the next level, else 600 mm up.
fn hang_from(m: &Model, p: P3, clear: f64) -> f64 {
    let level = m.elements.values().filter_map(|e| match e {
        Element::Level(l) => Some(l.elevation),
        _ => None,
    });
    overhead(m, p, clear).or_else(|| level.filter(|z| *z > p[2] + clear + 50.0).min_by(f64::total_cmp)).unwrap_or(p[2] + clear + 600.0)
}

/// A family of `category` made of `tris` in `material`, its sizes as its parameters.
fn family(
    category: &str,
    kind: Option<&str>,
    ifc: (&str, &str),
    tris: Vec<Tri>,
    material: &str,
    sizes: &[(&str, f64)],
) -> Result<Family, String> {
    let r = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
    let tris: Vec<Tri> = tris.into_iter().map(|t| t.map(|p| p.map(r))).filter(|[a, b, c]| a != b && b != c && a != c).collect();
    if tris.is_empty() {
        return Err("it has no shape".into());
    }
    let parameters: Vec<Value> = sizes.iter().map(|(n, v)| json!({"name": n, "value": r(*v)})).collect();
    let mut f: Family =
        serde_json::from_value(json!({"category": category, "kind": kind, "parameters": parameters, "types": {"Standard": {}}}))
            .map_err(|e| e.to_string())?;
    if f.category == Category::Generic {
        f.ifc = Some(IfcClass { class: ifc.0.into(), predefined: Some(ifc.1.into()), object_type: None });
    }
    f.forms = vec![Form { mesh: Arc::new(tris), material: material.to_string(), ..Form::default() }];
    Ok(f)
}

/// `pts` moved `by` mm to its right, its corners where the moved lines meet.
pub(crate) fn beside(pts: &[P2], closed: bool, by: f64) -> Vec<P2> {
    let n = pts.len();
    let right = |i: usize| {
        let d = (pts[(i + 1) % n] - pts[i % n]).unit();
        P2(d.1, -d.0)
    };
    (0..n)
        .map(|i| {
            let before = if i > 0 { Some(right(i - 1)) } else { closed.then(|| right(n - 1)) };
            let after = (closed || i + 1 < n).then(|| right(i));
            let (a, b) = match (before, after) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) | (None, Some(a)) => (a, a),
                (None, None) => return pts[i],
            };
            let k = (1.0 + a.dot(b)).max(0.1);
            geom::micron(pts[i] + (a + b) * (by / k))
        })
        .collect()
}

/// In plan a sweep along a slab is its two sides and its ends: a mesh draws as the hull round it, which goes over an L's corner. Past what a
/// family's symbols may be, it stays as it was.
fn outlined(family: &mut Family, paths: &[(Vec<P3>, bool)], o: P3, profile: &[P2]) {
    let (a, b) = profile.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.0), b.max(q.0)));
    let mut lines: Vec<[P2; 2]> = Vec::new();
    for (path, closed) in paths {
        let mut flat: Vec<P2> = path.iter().map(|p| P2(p[0] - o[0], p[1] - o[1])).collect();
        flat.dedup_by(|a, b| a.dist(*b) < NEAR);
        if *closed && flat.first().zip(flat.last()).is_some_and(|(a, b)| a.dist(*b) < NEAR) {
            flat.pop();
        }
        if flat.len() < 2 {
            return;
        }
        let sides = [a, b].map(|x| beside(&flat, *closed, x));
        for side in &sides {
            lines.extend(side.windows(2).filter_map(|w| Some([*w.first()?, *w.last()?])));
            if *closed {
                lines.extend(side.last().zip(side.first()).map(|(a, b)| [*a, *b]));
            }
        }
        if !closed {
            let [near, far] = &sides;
            lines.extend(near.first().zip(far.first()).map(|(a, b)| [*a, *b]));
            lines.extend(near.last().zip(far.last()).map(|(a, b)| [*a, *b]));
        }
    }
    lines.retain(|[a, b]| a.dist(*b) > 0.1);
    let symbols: Vec<Value> = lines.iter().map(|[a, b]| json!({"line": [[a.0, a.1], [b.0, b.1]]})).collect();
    if symbols.len() <= crate::family::MAX_SYMBOLS
        && let Ok(symbols) = serde_json::from_value(json!(symbols))
    {
        family.symbols = symbols;
        for f in &mut family.forms {
            f.visibility = Some(crate::family::Visibility { plan: false, ..Default::default() });
        }
    }
}

/// `line` with the parts within `gaps` (from, to along it, mm) taken out.
fn without(line: &[P3], gaps: &[(f64, f64)]) -> Vec<Vec<P3>> {
    let mut stops = vec![0.0];
    for w in line.windows(2) {
        let last = stops.last().copied().unwrap_or(0.0);
        stops.push(last + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = stops.last().copied().unwrap_or(0.0);
    let at = |s: f64| -> P3 {
        let i = stops.iter().skip(1).position(|x| *x >= s).unwrap_or(line.len().saturating_sub(2));
        let (a, b) = (stops[i], stops[i + 1]);
        let t = if b > a { ((s - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
        add(line[i], mul(sub(line[i + 1], line[i]), t))
    };
    let mut gaps: Vec<(f64, f64)> = gaps.to_vec();
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut out, mut from) = (Vec::new(), 0.0);
    for (a, b) in gaps.into_iter().chain([(total, total)]) {
        if a - from > NEAR {
            let mut piece = vec![at(from)];
            piece.extend(stops.iter().zip(line).filter(|(s, _)| **s > from + 0.1 && **s < a - 0.1).map(|(_, p)| *p));
            piece.push(at(a));
            out.push(piece);
        }
        from = b.max(from);
    }
    out
}

/// `lines` joined end to start where they meet, each with whether it closes on itself.
fn chained(mut lines: Vec<Vec<P3>>) -> Vec<(Vec<P3>, bool)> {
    let near = |a: Option<&P3>, b: Option<&P3>| a.zip(b).is_some_and(|(a, b)| len(sub(*a, *b)) < NEAR);
    let mut out = Vec::new();
    while !lines.is_empty() {
        let mut line = lines.remove(0);
        loop {
            if let Some(i) = lines.iter().position(|l| near(line.last(), l.first())) {
                line.extend(lines.remove(i).into_iter().skip(1));
            } else if let Some(i) = lines.iter().position(|l| near(l.last(), line.first())) {
                let mut head = lines.remove(i);
                head.extend(line.into_iter().skip(1));
                line = head;
            } else {
                break;
            }
        }
        let closed = line.len() > 3 && near(line.first(), line.last());
        out.push((line, closed));
    }
    out
}

/// The line along the face of wall `id` a sweep of `profile` runs on, out to the right of the way it goes, broken at the doors and
/// windows it meets.
pub(crate) fn wall_lines(m: &Model, id: Id, exterior: bool, z: f64, reach: (f64, f64)) -> Vec<Vec<P3>> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    let lines = walls::layer_lines(m, id);
    let Some(face) = (if exterior { lines.first() } else { lines.last() }) else { return Vec::new() };
    let axis = walls::Axis::of(w);
    let off = if exterior { walls::faces(m, w).0 } else { walls::faces(m, w).1 };
    let line: Vec<P3> = face.iter().map(|p| [p.0, p.1, z]).collect();
    let (Some(first), total) = (face.first().copied(), face.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>()) else { return Vec::new() };
    let (length, start) = (axis.length(), axis.at(0.0, off));
    // Along the face from its own start, which a mitre moves.
    let scale = axis.radius().map_or(1.0, |_| total / length.max(1.0));
    let shift = if scale == 1.0 { (first - start).dot(axis.tangent(0.0)) } else { 0.0 };
    let host = walls::host_of(m, id);
    let gaps: Vec<(f64, f64)> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Door(o) | Element::Window(o) if o.host == host => walls::hole(m, w, e, o),
            _ => None,
        })
        .filter(|h| h.bottom < z + reach.1 - 0.1 && h.top > z + reach.0 + 0.1)
        .map(|h| ((h.s0 * scale - shift).max(0.0), (h.s1 * scale - shift).min(total)))
        .filter(|(a, b)| b > a)
        .collect();
    let mut out = without(&line, &gaps);
    if exterior {
        // Its exterior is on its left.
        for l in &mut out {
            l.reverse();
        }
    }
    out
}

/// The edges of ring `ring` (counter-clockwise) that `edges` names, or all, as lines whose right is out.
fn ring_lines(ring: &[P2], edges: &[usize], z: impl Fn(P2, P2) -> Vec<P3>) -> Vec<Vec<P3>> {
    geom::ring_edges(ring).enumerate().filter(|(i, _)| edges.is_empty() || edges.contains(i)).map(|(_, (a, b))| z(a, b)).collect()
}

/// The top of a roof's edge from `a` to `b`, bending where its `slopes` do.
fn roof_line(m: &Model, r: &crate::model::Roof, slopes: &[crate::model::Slope], a: P2, b: P2) -> Vec<P3> {
    let l = a.dist(b);
    let mut pts: Vec<(f64, P3)> = Vec::new();
    for (loops, plane) in slopes {
        for q in loops.iter().flatten() {
            let s = (*q - a).dot((b - a).unit());
            if geom::dist_to_segment(*q, a, b) < NEAR && !pts.iter().any(|(t, _)| (t - s).abs() < NEAR) {
                pts.push((s.clamp(0.0, l), [q.0, q.1, plane.at(*q) + m.roof_rise(r, plane)]));
            }
        }
    }
    pts.sort_by(|x, y| x.0.total_cmp(&y.0));
    if pts.len() < 2 {
        let z = m.elevation(r.level) + r.offset;
        return vec![[a.0, a.1, z], [b.0, b.1, z]];
    }
    pts.into_iter().map(|(_, p)| p).collect()
}

/// The lines a sweep along `hosts` runs on, each with whether it closes on itself.
#[allow(clippy::too_many_arguments)]
fn sweep_paths(
    m: &Model,
    hosts: &[Guid],
    along: Along,
    edges: &[usize],
    profile: &[P2],
    height: f64,
    from_top: bool,
) -> Vec<(Vec<P3>, bool)> {
    let reach = profile.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.1), b.max(q.1)));
    let mut lines = Vec::new();
    for h in hosts {
        let Some(id) = m.elements.id(*h) else { continue };
        match (m.elements.get(id), along) {
            (Some(Element::Wall(w)), Along::Exterior | Along::Interior) => {
                let z = height + if from_top { m.own_top(w) } else { m.own_base(w) };
                lines.extend(wall_lines(m, id, along == Along::Exterior, z, reach));
            }
            (Some(Element::Floor(f)), Along::Slab) => {
                let top = m.floor_top(f);
                let mut ring = f.boundary.clone();
                if geom::area(&ring) < 0.0 {
                    ring.reverse();
                }
                lines.extend(ring_lines(&ring, edges, |a, b| vec![[a.0, a.1, top.at(a) + height], [b.0, b.1, top.at(b) + height]]));
            }
            (Some(Element::Roof(r)), Along::Roof | Along::Eaves) => {
                // Its outline is its eaves, the overhang in it.
                let (ring, slopes) = (m.roof_outline(r), m.roof_faces(r).unwrap_or_default());
                let up = |mut l: Vec<P3>| {
                    l.iter_mut().for_each(|p| p[2] += height);
                    l
                };
                let all = ring_lines(&ring, edges, |a, b| up(roof_line(m, r, &slopes, a, b)));
                let level = |l: &Vec<P3>| {
                    let (lo, hi) = l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[2]), b.max(p[2])));
                    hi - lo < NEAR
                };
                lines.extend(all.into_iter().filter(|l| along == Along::Roof || !edges.is_empty() || level(l)));
            }
            _ => {}
        }
    }
    chained(lines)
}

/// Where `j` is now and the way out of what it is on.
fn joint(m: &Model, j: &Joint) -> Option<(P3, P3)> {
    match m.elements.get(j.element)? {
        Element::Component(c) => {
            let (_, at, way) = m.component_connectors(c).into_iter().nth(j.port)?;
            Some((at?, way?))
        }
        e => {
            let g = m.run_geom(e)?;
            let d = unit(sub(g.b, g.a))?;
            Some(if j.port == 0 { (g.a, mul(d, -1.0)) } else { (g.b, d) })
        }
    }
}

/// The end of a run or the connector of a component within `reach` mm of `p` in plan (and in height, where `p` has one).
pub fn joint_at(m: &Model, run: &str, p: P2, z: Option<f64>, reach: f64) -> Option<(Joint, P3)> {
    let mut best: Option<(f64, Joint, P3)> = None;
    for (id, e) in &m.elements {
        let ends: Vec<(usize, P3)> = match e {
            Element::Component(c) if c.made.is_none() => m
                .component_connectors(c)
                .into_iter()
                .enumerate()
                .filter(|(_, (k, _, _))| k.kind.run_category() == Some(run))
                .filter_map(|(i, (_, at, _))| Some((i, at?)))
                .collect(),
            e if e.category() == run => m.run_geom(e).map(|g| vec![(0, g.a), (1, g.b)]).unwrap_or_default(),
            _ => continue,
        };
        for (port, at) in ends {
            let d = P2(at[0], at[1]).dist(p) + z.map_or(0.0, |z| (z - at[2]).abs());
            if d <= reach && best.as_ref().is_none_or(|(b, ..)| d < *b) {
                best = Some((d, Joint { element: m.guid(*id), port }, at));
            }
        }
    }
    best.map(|(_, j, at)| (j, at))
}

/// The most mullions one component is made of.
const MOST_BARS: usize = 3000;

/// How the grid over a flat face lies on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lay {
    /// Turned by, degrees.
    #[serde(default, skip_serializing_if = "nought")]
    pub angle: f64,
    /// Slanting both ways, round diamonds as wide and as high as the spacings, rather than along and up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub diagrid: bool,
}

fn nought(v: &f64) -> bool {
    *v == 0.0
}

impl Lay {
    pub fn plain(&self) -> bool {
        self.angle == 0.0 && !self.diagrid
    }

    /// `x` and `y` turned by it.
    pub fn turn(&self, x: P3, y: P3) -> (P3, P3) {
        if self.angle == 0.0 {
            return (x, y);
        }
        let (sin, cos) = self.angle.to_radians().sin_cos();
        (add(mul(x, cos), mul(y, sin)), add(mul(y, cos), mul(x, -sin)))
    }
}

const CURVED: &str =
    "a turned or a slanting grid lies on flat faces, and this is curved: leave `angle` and `pattern` out, or pick another face";

/// A mullion: its middle line, on the middle of the glass, and the way out of the face.
struct Bar {
    a: P3,
    b: P3,
    out: P3,
}

impl Bar {
    /// Its solid, `o` taken off.
    fn solid(&self, o: P3, width: f64, depth: f64) -> Vec<Tri> {
        let Some(d) = unit(sub(self.b, self.a)) else { return Vec::new() };
        let (y, z) = (mul(cross(self.out, d), width / 2.0), mul(self.out, depth / 2.0));
        let c = |i: usize| {
            let end = sub(if i & 1 == 0 { self.a } else { self.b }, o);
            add(add(end, mul(y, if i & 2 == 0 { -1.0 } else { 1.0 })), mul(z, if i & 4 == 0 { -1.0 } else { 1.0 }))
        };
        [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
            .into_iter()
            .flat_map(|[p, q, r, s]| [[c(p), c(q), c(r)], [c(p), c(r), c(s)]])
            .collect()
    }
}

/// The mullions of roofs `hosts`: along the edges of each face, one where two faces meet and none where a face is only in pieces, and
/// on a grid over it, `across` mm apart along its eaves from its middle and `up` mm apart up its slope from them.
fn mullions(m: &Model, hosts: &[Guid], across: f64, up: f64, width: f64) -> Result<Vec<Bar>, String> {
    let mut faces: Vec<(Vec<Vec<P3>>, P3)> = Vec::new();
    for h in hosts {
        let Some(Element::Roof(r)) = m.elements.get(*h) else { continue };
        for (ring, thickness) in m.roof_slabs(r) {
            let ring: Vec<P3> = ring.iter().map(|q| add(*q, [0.0, 0.0, thickness / 2.0])).collect();
            // Its normal, by Newell's sum.
            let n = (0..ring.len()).fold([0.0; 3], |n, i| add(n, cross(sub(ring[i], ring[0]), sub(ring[(i + 1) % ring.len()], ring[0]))));
            let Some(n) = unit(n) else { continue };
            faces.push((vec![ring], if n[2] < 0.0 { mul(n, -1.0) } else { n }));
        }
    }
    bars(&faces, [across, up], width, None, Lay::default())
}

/// The mullions of `faces`, each the loops round it and the way out of it, as [`mullions`] lays them; `off` mm out of the faces
/// where they are a surface's, as `lay` says, whose curves and twists are then one: the facets' own edges carry none but at the spacing.
fn bars(faces: &[(Vec<Vec<P3>>, P3)], [across, up]: [f64; 2], width: f64, off: Option<f64>, lay: Lay) -> Result<Vec<Bar>, String> {
    let key = |p: P3| p.map(|v| (v / 2.0).round() as i64);
    let mut edges: BTreeMap<[[i64; 3]; 2], (P3, P3, Vec<P3>)> = BTreeMap::new();
    let smooth = if off.is_some() { forms::Smooth::of(faces, across) } else { forms::Smooth::default() };
    let off = off.unwrap_or(0.0);
    for (ring, n) in faces.iter().flat_map(|(rings, n)| rings.iter().map(move |r| (r, n))) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if len(sub(b, a)) < 10.0 {
                continue;
            }
            let (ka, kb) = (key(a), key(b));
            let k = if ka <= kb { [ka, kb] } else { [kb, ka] };
            edges.entry(k).or_insert_with(|| (a, b, Vec::new())).2.push(*n);
        }
    }
    let mut out = Vec::new();
    for (k, (a, b, ns)) in edges {
        if (ns.len() > 1 && ns.iter().all(|n| dot(*n, ns[0]) > 1.0 - 1e-9)) || smooth.bare.contains(&k) {
            continue;
        }
        let sum = ns.iter().fold([0.0; 3], |s, n| add(s, *n));
        let way = unit(sum).unwrap_or(ns[0]);
        // Where the faces, each `off` out, meet.
        let by = mul(way, off / dot(way, ns[0]).max(0.2));
        out.push(Bar { a: add(a, by), b: add(b, by), out: way });
    }
    for (i, (rings, n)) in faces.iter().enumerate() {
        let Some(ring) = rings.first() else { continue };
        // Level along the eaves; a flat one's along its longest edge.
        let longest = (0..ring.len())
            .map(|i| sub(ring[(i + 1) % ring.len()], ring[i]))
            .max_by(|a, b| len(*a).total_cmp(&len(*b)))
            .unwrap_or([1.0, 0.0, 0.0]);
        let level = if n[2] > 1.0 - 1e-9 { unit(longest) } else { unit(cross([0.0, 0.0, 1.0], *n)) };
        let Some(x) = level else { continue };
        let y = cross(*n, x);
        // The grid of the whole face, so that its pieces' run on.
        let same = |o: &(Vec<Vec<P3>>, P3)| {
            dot(o.1, *n) > 1.0 - 1e-9 && o.0.first().and_then(|r| r.first()).is_some_and(|q| dot(sub(*q, ring[0]), *n).abs() < 2.0)
        };
        let span = |w: P3| {
            faces.iter().filter(|f| same(f)).flat_map(|f| f.0.iter().flatten()).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| {
                let v = dot(*q, w);
                (lo.min(v), hi.max(v))
            })
        };
        // A curved surface's level bars go at the same heights all round it.
        let foot = smooth.foot.get(i).copied().flatten().filter(|_| y[2] > 0.1);
        let foot = foot.map(|z| z.map(|z| (z - ring[0][2]) / y[2] + dot(ring[0], y)));
        if !lay.plain() && smooth.foot.get(i).copied().flatten().is_some() {
            return Err(CURVED.into());
        }
        // The ways the lines are spaced along, and how far apart.
        let (tx, ty) = lay.turn(x, y);
        let ways = match unit([up, -across, 0.0]) {
            Some(w) if lay.diagrid && across > 0.0 && up > 0.0 => {
                let step = across * up / across.hypot(up);
                [(add(mul(tx, w[0]), mul(ty, w[1])), step), (add(mul(tx, w[0]), mul(ty, -w[1])), step)]
            }
            _ => [(tx, across), (ty, up)],
        };
        for (upright, (way, step)) in [true, false].into_iter().zip(ways) {
            if step <= 0.0 {
                continue;
            }
            // A curved surface's facet is parted by shares of its width, so its uprights run on over the next.
            if upright && foot.is_some() {
                for [a, b] in smooth.uprights(i, ring, step).into_iter().take(MOST_BARS) {
                    let by = mul(*n, off);
                    out.push(Bar { a: add(a, by), b: add(b, by), out: *n });
                }
                continue;
            }
            let (lo, hi) = span(way);
            let along = cross(*n, way);
            let step = if foot.is_some() { step / y[2] } else { step };
            let first = match foot {
                None if upright || lay.diagrid => (lo + hi) / 2.0 - ((hi - lo) / 2.0 / step).floor() * step,
                Some([foot, _]) => foot + ((lo - foot) / step).ceil() * step,
                None => lo + step,
            };
            let count = ((hi - first) / step).floor();
            if !count.is_finite() || count >= MOST_BARS as f64 {
                return Err(format!("that is more than {MOST_BARS} mullions: space them further apart"));
            }
            for k in 0..=(count.max(-1.0) + 1.0) as usize {
                let v = first + k as f64 * step;
                // None on, or against, the bar along the edge.
                let v = match foot {
                    None if v < lo + width || v > hi - width => continue,
                    None => v,
                    // On an edge between two facets, the lower one's.
                    Some([foot, head]) if v < foot + width || v > head - width || v < lo + 0.5 || v > hi + 0.5 => continue,
                    Some(_) => v.min(hi - 0.01),
                };
                // Where the line crosses the outline, in pairs.
                let mut cuts: Vec<(f64, P3)> = rings
                    .iter()
                    .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
                    .filter_map(|(at, bt)| {
                        let (p, q, s, t) = (dot(at, way), dot(bt, way), dot(at, along), dot(bt, along));
                        let k = (v - p) / (q - p);
                        ((p > v) != (q > v)).then_some((s + (t - s) * k, add(at, mul(sub(bt, at), k))))
                    })
                    .collect();
                cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
                for c in cuts.as_chunks::<2>().0 {
                    if c[1].0 - c[0].0 < 10.0 {
                        continue;
                    }
                    let by = mul(*n, off);
                    out.push(Bar { a: add(c[0].1, by), b: add(c[1].1, by), out: *n });
                }
                if out.len() > MOST_BARS {
                    return Err(format!("roof face {i} takes them past {MOST_BARS} mullions: space them further apart"));
                }
            }
        }
    }
    Ok(out)
}

impl Made {
    /// Whether it cuts element `host` rather than standing on it: a reveal along it.
    pub fn cuts(&self, host: &Guid) -> bool {
        match self {
            Made::Sweep { cut: true, hosts, .. } | Made::Form { void: true, hosts, .. } => hosts.contains(host),
            Made::Embed { host: h, .. } | Made::Cope { beam: h, .. } => h == host,
            _ => false,
        }
    }

    /// Whether it is a void: nothing of its own, only what it takes out of what it cuts.
    pub fn void(&self) -> bool {
        matches!(self, Made::Sweep { cut: true, .. } | Made::Form { void: true, .. } | Made::Embed { .. } | Made::Cope { .. })
    }

    /// The elements it is made for, which it goes with.
    pub fn hosts(&self) -> Vec<Guid> {
        match self {
            Made::Sweep { hosts, .. }
            | Made::Mullions { hosts, .. }
            | Made::Form { hosts, .. }
            | Made::Skin { hosts, .. }
            | Made::Cladding { hosts, .. } => hosts.clone(),
            Made::Hanger { run, .. } | Made::Cap { run, .. } => vec![*run],
            Made::Embed { host, wall } => vec![*host, *wall],
            Made::Cope { beam, by, .. } => vec![*beam, *by],
            Made::Patch { host, .. } | Made::Mesh { host, .. } => vec![*host],
            Made::Capital { column, .. } => vec![*column],
            Made::Plates { beam, .. } => vec![*beam],
            Made::Joint { beam, support, .. } => std::iter::once(*beam).chain(*support).collect(),
            Made::Flex { ends, .. } => ends.iter().flatten().map(|j| j.element).collect(),
            Made::Text { .. } => Vec::new(),
        }
    }

    /// Itself on the copies of what it is made for; none when they aren't all copied, and the copy keeps its shape as it is.
    pub fn on_copies(&self, to: &dyn Fn(Guid) -> Option<Guid>) -> Option<Made> {
        let mut out = self.clone();
        match &mut out {
            Made::Sweep { hosts, .. }
            | Made::Mullions { hosts, .. }
            | Made::Form { hosts, .. }
            | Made::Skin { hosts, .. }
            | Made::Cladding { hosts, .. } => {
                for h in hosts {
                    *h = to(*h)?;
                }
            }
            Made::Hanger { run, .. } | Made::Cap { run, .. } => *run = to(*run)?,
            Made::Embed { host, wall } => (*host, *wall) = (to(*host)?, to(*wall)?),
            Made::Cope { beam, by, .. } => (*beam, *by) = (to(*beam)?, to(*by)?),
            Made::Patch { host, .. } | Made::Mesh { host, .. } => *host = to(*host)?,
            Made::Capital { column, .. } => *column = to(*column)?,
            Made::Plates { beam, .. } => *beam = to(*beam)?,
            Made::Joint { beam, support, .. } => {
                *beam = to(*beam)?;
                *support = support.and_then(to);
            }
            Made::Flex { ends, .. } => {
                for e in ends {
                    *e = e.and_then(|j| to(j.element).map(|element| Joint { element, ..j }));
                }
            }
            Made::Text { .. } => {}
        }
        Some(out)
    }

    /// Itself on a copy, now at `c`, of the component it makes, copied without what it is made for: a hanger hangs the same run
    /// further along, and anything else keeps its shape, made for nothing.
    pub fn copied_alone(&self, m: &Model, c: &Component) -> Option<Made> {
        let mut out = self.clone();
        // A void cuts the same hosts where it now is, and a region of a slab or the ground lies on the same one.
        if matches!(out, Made::Form { .. } | Made::Patch { side: Side::Top, .. }) {
            return Some(out);
        }
        let Made::Hanger { run, at, .. } = &mut out else { return None };
        let g = m.elements.get(*run).and_then(|e| m.run_geom(e).map(|g| g.own()))?;
        let d = unit(sub(g.b, g.a))?;
        let level = m.elevation(c.level) + c.offset;
        *at = hundredth(dot(sub([c.at.0, c.at.1, level], g.a), d).clamp(0.0, g.length()));
        Some(out)
    }

    /// The material it is made in, where it takes one of its own.
    pub fn material_mut(&mut self) -> Option<&mut String> {
        match self {
            Made::Sweep { material, .. }
            | Made::Mullions { material, .. }
            | Made::Hanger { material, .. }
            | Made::Flex { material, .. }
            | Made::Form { material, .. }
            | Made::Skin { material, .. }
            | Made::Patch { material, .. }
            | Made::Capital { material, .. }
            | Made::Plates { material, .. }
            | Made::Cladding { material, .. }
            | Made::Mesh { material, .. }
            | Made::Joint { material, .. }
            | Made::Text { material, .. } => Some(material),
            Made::Cap { .. } | Made::Embed { .. } | Made::Cope { .. } => None,
        }
    }

    /// What it is, for a name.
    pub fn label(&self) -> &str {
        match self {
            Made::Sweep { name, .. } => name,
            Made::Hanger { .. } => "Hanger",
            Made::Cap { .. } => "Cap",
            Made::Mullions { .. } => "Mullions",
            Made::Flex { run, .. } => {
                if run == "duct" {
                    "Flex Duct"
                } else {
                    "Flex Pipe"
                }
            }
            Made::Text { .. } => "Model Text",
            Made::Form { name, .. } | Made::Patch { name, .. } => name,
            Made::Embed { .. } => "Embedded Wall Opening",
            Made::Cope { .. } => "Cope",
            Made::Skin { .. } => "Curtain System",
            Made::Capital { shape: Head::Drop, .. } => "Drop Panel",
            Made::Capital { .. } => "Column Capital",
            Made::Plates { .. } => "Beam Plates",
            Made::Cladding { spiders: true, .. } => "Spider Glazing",
            Made::Cladding { .. } => "Cladding",
            Made::Mesh { .. } => "Reinforcement Mesh",
            Made::Joint { .. } => "Steel Connection",
        }
    }

    /// Whether its numbers and lists are ones it can be made of.
    pub fn check(&self) -> Result<(), String> {
        let size = |what: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{what} is {lo} to {hi} mm, not {v}")) }
        };
        match self {
            Made::Sweep { name, hosts, profile, height, out, edges, .. } => {
                if name.is_empty() || name.len() > 100 {
                    return Err("a sweep's `name` is 1 to 100 characters".into());
                }
                if hosts.is_empty() || hosts.len() > 1000 || edges.len() > 1000 {
                    return Err("a sweep runs along 1 to 1000 elements".into());
                }
                if !(3..=MAX_PROFILE).contains(&profile.len())
                    || profile.iter().any(|q| !q.is_finite() || q.0.abs() > 5000.0 || q.1.abs() > 5000.0)
                {
                    return Err(format!("a sweep's `profile` is 3 to {MAX_PROFILE} points within 5000 mm of its origin"));
                }
                if geom::area(profile).abs() < 1.0 {
                    return Err("a sweep's `profile` has no area".into());
                }
                size("a sweep's `height`", *height, -100_000.0, 100_000.0)?;
                size("a sweep's `out`", *out, -5000.0, 5000.0)
            }
            Made::Hanger { at, rod, top, .. } => {
                size("a hanger's place along its run", *at, 0.0, MAX_COORD)?;
                size("a hanger's `rod`", *rod, 4.0, 50.0)?;
                top.map_or(Ok(()), |z| size("the `top` of a hanger's rods", z, -MAX_COORD, MAX_COORD))
            }
            Made::Cap { .. } => Ok(()),
            Made::Mullions { hosts, across, up, width, depth, .. } => {
                if hosts.is_empty() || hosts.len() > 1000 {
                    return Err("mullions stand on 1 to 1000 roofs".into());
                }
                for (what, v) in [("across", *across), ("up", *up)] {
                    if v != 0.0 {
                        size(&format!("the mullions' `{what}`"), v, 100.0, 100_000.0)?;
                    }
                }
                size("a mullion's `width`", *width, 5.0, 1000.0)?;
                size("a mullion's `depth`", *depth, 5.0, 2000.0)
            }
            Made::Flex { run, points, diameter, .. } => {
                if !matches!(run.as_str(), "duct" | "pipe") {
                    return Err(format!("a flexible run is a duct or a pipe, not `{run}`"));
                }
                if !(2..=MAX_PROFILE).contains(&points.len()) || points.iter().flatten().any(|v| !v.is_finite() || v.abs() > MAX_COORD) {
                    return Err(format!("a flexible run goes through 2 to {MAX_PROFILE} points"));
                }
                size("a flexible run's `diameter`", *diameter, 5.0, 3000.0)
            }
            Made::Text { text, size: s, depth, font, .. } => {
                if text.trim().is_empty() || text.chars().count() > MAX_LETTERS || font.len() > 200 {
                    return Err(format!("a model text is 1 to {MAX_LETTERS} letters"));
                }
                size("a model text's `size`", *s, 5.0, 10_000.0)?;
                size("a model text's `depth`", *depth, 1.0, 5000.0)
            }
            Made::Form { name, solid, hosts, class, .. } => {
                if name.trim().is_empty() || name.len() > 100 {
                    return Err("a form's `name` is 1 to 100 characters".into());
                }
                if hosts.len() > 1000 {
                    return Err("a void cuts at most 1000 elements".into());
                }
                if !class.is_empty() && !CLASSES.iter().any(|(c, ..)| c == class) {
                    let names: Vec<&str> = CLASSES.iter().map(|(c, ..)| *c).collect();
                    return Err(format!("a form's `class` is one of {}, not `{class}`", names.join(", ")));
                }
                solid.check()
            }
            Made::Embed { host, wall } => {
                if host == wall {
                    return Err("a wall doesn't stand in itself".into());
                }
                Ok(())
            }
            Made::Cope { beam, by, gap } => {
                if beam == by {
                    return Err("a beam isn't coped to itself".into());
                }
                size("a cope's `gap`", *gap, 0.0, 500.0)
            }
            Made::Skin { hosts, across, up, width, depth, glass, out, lay, .. } => {
                if hosts.is_empty() || hosts.len() > 1000 {
                    return Err("a curtain system stands on 1 to 1000 elements".into());
                }
                for (what, v) in [("across", *across), ("up", *up)] {
                    if v != 0.0 {
                        size(&format!("a curtain system's `{what}`"), v, 100.0, 100_000.0)?;
                    }
                }
                size("a grid's `angle`", lay.angle, -360.0, 360.0)?;
                if lay.diagrid && (*across == 0.0 || *up == 0.0) {
                    return Err("a diagrid's diamonds have a width and a height: give `across` and `up`".into());
                }
                size("a mullion's `width`", *width, 5.0, 1000.0)?;
                size("a mullion's `depth`", *depth, 5.0, 2000.0)?;
                size("a pane's `glass`", *glass, 0.0, 500.0)?;
                size("a curtain system's `out`", *out, -5000.0, 5000.0)
            }
            Made::Patch { name, ring, thickness, .. } => {
                if name.trim().is_empty() || name.len() > 100 {
                    return Err("a region's `name` is 1 to 100 characters".into());
                }
                if !(3..=MAX_PROFILE * 5).contains(&ring.len())
                    || ring.iter().any(|q| !q.is_finite() || q.0.abs() > MAX_COORD || q.1.abs() > MAX_COORD)
                {
                    return Err(format!("a region is 3 to {} points", MAX_PROFILE * 5));
                }
                if geom::area(ring).abs() < 1.0 {
                    return Err("a region goes round no area".into());
                }
                size("a region's `thickness`", *thickness, 0.5, 5000.0)
            }
            Made::Capital { width, depth, height, .. } => {
                size("a capital's `width`", *width, 10.0, 20_000.0)?;
                size("a capital's `depth`", *depth, 10.0, 20_000.0)?;
                size("a capital's `height`", *height, 10.0, 10_000.0)
            }
            Made::Plates { ends, spacing, thickness, past, .. } => {
                if !ends && *spacing <= 0.0 {
                    return Err("a beam's plates are at its `ends`, or `spacing` mm apart along it, or both".into());
                }
                if *spacing != 0.0 {
                    size("stiffeners' `spacing`", *spacing, 50.0, 100_000.0)?;
                }
                size("a plate's `thickness`", *thickness, 1.0, 500.0)?;
                size("how far a plate goes `past` the beam", *past, 0.0, 1000.0)
            }
            Made::Cladding { hosts, across, up, joint, thickness, out, stagger, lay, .. } => {
                if hosts.is_empty() || hosts.len() > 1000 {
                    return Err("a cladding stands on 1 to 1000 elements".into());
                }
                size("a cladding's `angle`", lay.angle, -360.0, 360.0)?;
                if lay.diagrid {
                    return Err("a cladding's panels are turned by `angle`".into());
                }
                for (what, v) in [("across", *across), ("up", *up)] {
                    if v != 0.0 {
                        size(&format!("a cladding's `{what}`"), v, 100.0, 100_000.0)?;
                    }
                }
                size("a cladding's `joint`", *joint, 0.0, 90.0)?;
                size("a cladding's `thickness`", *thickness, 0.5, 500.0)?;
                size("a cladding's `out`", *out, -5000.0, 5000.0)?;
                if stagger.is_finite() && (0.0..1.0).contains(stagger) {
                    Ok(())
                } else {
                    Err(format!("a cladding's `stagger` is a share of a panel, from 0 up to 1, not {stagger}"))
                }
            }
            Made::Mesh { mesh, .. } => {
                for i in 0..2 {
                    size("a mesh's wire", mesh.wires[i], 2.0, 60.0)?;
                    size("a mesh's `spacing`", mesh.spacing[i], 20.0, 2000.0)?;
                }
                size("a mesh's `cover`", mesh.cover, 0.0, 1000.0)?;
                if mesh.angle.is_finite() && mesh.angle.abs() <= 360.0 {
                    Ok(())
                } else {
                    Err("a mesh's `angle` is -360 to 360 degrees".into())
                }
            }
            Made::Joint { sizes, support, beam, .. } => {
                if *support == Some(*beam) {
                    return Err("a beam doesn't meet itself".into());
                }
                size("a connection's `thickness`", sizes.thickness, 1.0, 200.0)?;
                for (what, v) in [("length", sizes.length), ("width", sizes.width), ("height", sizes.height)] {
                    if v != 0.0 {
                        size(&format!("a connection's `{what}`"), v, 20.0, 10_000.0)?;
                    }
                }
                if sizes.bolt != 0.0 {
                    size("a connection's `bolt`", sizes.bolt, 5.0, 100.0)?;
                }
                if sizes.rows > 50 { Err("a connection takes at most 50 `rows` of bolts".into()) } else { Ok(()) }
            }
        }
    }

    /// The component made of it now, standing where `c` does unless what it is made for says where; an error where that is gone
    /// or leaves it no shape.
    fn build(&self, m: &Model, c: &Component) -> Result<Built, String> {
        let here = [c.at.0, c.at.1, m.elevation(c.level) + c.offset];
        match self {
            Made::Sweep { name, hosts, along, edges, profile, height, from_top, out, material, cut, .. } => {
                // A groove goes in, from a little outside the face so nothing of the face is left over it.
                let moved: Vec<P2> = profile
                    .iter()
                    .map(|q| match cut {
                        true if q.0 < 0.5 => P2(2.0, q.1),
                        true => P2(-q.0, q.1),
                        false => P2(q.0 + out, q.1),
                    })
                    .collect();
                let paths = sweep_paths(m, hosts, *along, edges, profile, *height, *from_top);
                let o = paths.first().and_then(|(p, _)| p.first()).copied().ok_or("nothing is left for the sweep to run along")?;
                let mut tris = Vec::new();
                let mut length = 0.0;
                for (path, closed) in &paths {
                    length += path.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>();
                    let local: Vec<P3> = path.iter().map(|p| sub(*p, o)).collect();
                    tris.extend(sweep(&local, *closed, &moved));
                }
                let ifc = match along {
                    Along::Slab => ("IFCSLAB", "NOTDEFINED"),
                    Along::Eaves => ("IFCPIPESEGMENT", "GUTTER"),
                    _ => ("IFCCOVERING", "MOLDING"),
                };
                let ifc = if name == "Slab Edge" { ("IFCBUILDINGELEMENTPROXY", "NOTDEFINED") } else { ifc };
                let mut family = family("generic", None, ifc, tris, material, &[("Length", length)])?;
                family.forms.iter_mut().for_each(|f| f.void = *cut);
                if *along == Along::Slab {
                    outlined(&mut family, &paths, o, &moved);
                }
                Ok(Built { name: None, family, at: o, angle: 0.0, tilt: None })
            }
            Made::Hanger { run, at, shape, rod, top, material } => {
                let g = m.elements.get(*run).and_then(|e| m.run_geom(e).map(|g| g.own())).ok_or("the run it hangs is gone")?;
                let (l, d) = (g.length(), unit(sub(g.b, g.a)).ok_or("the run it hangs has no length")?);
                if *at > l + NEAR {
                    return Err("the run it hangs no longer reaches it".into());
                }
                let p = add(g.a, mul(d, at.min(l)));
                let (w, h) = if g.round { (g.width, g.width) } else { (g.width, g.depth) };
                let up = top.unwrap_or_else(|| hang_from(m, p, h / 2.0)) - p[2];
                if up < h / 2.0 + 5.0 {
                    return Err("there's no room over the run for a hanger".into());
                }
                let up = up.round();
                let r = rod / 2.0;
                let mut tris = Vec::new();
                match shape {
                    Hanging::Clevis => {
                        // A strap 30 wide and 3 thick round the run, a lug over it.
                        let (a, b, half) = (w / 2.0, w / 2.0 + 3.0, 15.0);
                        let q = |rad: f64, i: usize, x: f64| {
                            let t = i as f64 / 24.0 * std::f64::consts::TAU;
                            [x, rad * t.cos(), rad * t.sin()]
                        };
                        for i in 0..24 {
                            let j = i + 1;
                            let quad = |a: P3, b: P3, c: P3, d: P3| [[a, b, c], [a, c, d]];
                            tris.extend(quad(q(b, i, -half), q(b, j, -half), q(b, j, half), q(b, i, half)));
                            tris.extend(quad(q(a, j, -half), q(a, i, -half), q(a, i, half), q(a, j, half)));
                            tris.extend(quad(q(a, i, half), q(b, i, half), q(b, j, half), q(a, j, half)));
                            tris.extend(quad(q(b, i, -half), q(a, i, -half), q(a, j, -half), q(b, j, -half)));
                        }
                        tris.extend(tube(&[[0.0, 0.0, b - 1.0], [0.0, 0.0, up]], &[r, r], 10));
                    }
                    Hanging::Trapeze => {
                        let (y, under) = (w / 2.0 + PAST, -h / 2.0);
                        tris.extend(block([-20.5, -y - 30.0, under - 41.0], [20.5, y + 30.0, under]));
                        for side in [-y, y] {
                            tris.extend(tube(&[[0.0, side, under - 50.0], [0.0, side, up]], &[r, r], 10));
                        }
                    }
                }
                let kind = if *shape == Hanging::Clevis { "Clevis" } else { "Trapeze" };
                let size = if g.round { number(w) } else { format!("{} x {}", number(w), number(h)) };
                let name = format!("Hanger {kind} {size} M{} H{}", number(*rod), number(up));
                let name = if material.is_empty() { name } else { format!("{name} {material}") };
                let family =
                    family("generic", None, ("IFCDISCRETEACCESSORY", "NOTDEFINED"), tris, material, &[("Rod", *rod), ("Height", up)])?;
                Ok(Built { name: Some(name), family, at: p, angle: d[1].atan2(d[0]).to_degrees(), tilt: None })
            }
            Made::Mullions { hosts, across, up, width, depth, material } => {
                let bars = mullions(m, hosts, *across, *up, *width)?;
                let o = bars.first().map(|b| b.a).ok_or("nothing is left for the mullions to stand on")?;
                let length = bars.iter().map(|b| len(sub(b.b, b.a))).sum::<f64>();
                let tris = bars.iter().flat_map(|b| b.solid(o, *width, *depth)).collect();
                let family = family("generic", None, ("IFCMEMBER", "MULLION"), tris, material, &[("Length", length)])?;
                Ok(Built { name: None, family, at: o, angle: 0.0, tilt: None })
            }
            Made::Cap { run, end } => {
                let e = m.elements.get(*run).ok_or("the run it closes is gone")?;
                let g = m.run_geom(e).ok_or("the run it closes is gone")?;
                let d = unit(sub(g.b, g.a)).ok_or("the run it closes has no length")?;
                let (p, x) = if *end { (g.b, d) } else { (g.a, mul(d, -1.0)) };
                let (what, category) = match e.category() {
                    "pipe" => ("Pipe", "pipefitting"),
                    "duct" => ("Duct", "ductfitting"),
                    "cabletray" => ("Cable Tray", "cabletrayfitting"),
                    "conduit" => ("Conduit", "conduitfitting"),
                    other => return Err(format!("a {other} takes no cap")),
                };
                let t = m.run_type(e);
                let material = t.map(|t| t.material.clone()).unwrap_or_default();
                let (tris, size, connector) = if g.round {
                    let r = g.width / 2.0;
                    let (o, l) = (r + (r * 0.12).clamp(2.0, 10.0), (r * 0.8).clamp(10.0, 80.0));
                    let tris = tube(&[[-l, 0.0, 0.0], [r * 0.15, 0.0, 0.0], [r * 0.35, 0.0, 0.0]], &[o, o, o * 0.8], 24);
                    (tris, number(g.width), json!({"size": g.width}))
                } else {
                    let (w, h) = (g.width / 2.0 + 2.0, g.depth / 2.0 + 2.0);
                    (
                        block([-30.0, -w, -h], [3.0, w, h]),
                        format!("{} x {}", number(g.width), number(g.depth)),
                        json!({"size": g.width, "height": g.depth}),
                    )
                };
                let kind = (!matches!(category, "cabletrayfitting" | "conduitfitting")).then_some("cap");
                let mut family = family(category, kind, ("", ""), tris, &material, &[("Width", g.width)])?;
                let mut k = connector;
                k["kind"] = json!(e.category());
                k["at"] = json!([0, 0, 0]);
                k["direction"] = json!([-1, 0, 0]);
                family.connectors = serde_json::from_value(json!([k])).map_err(|e| e.to_string())?;
                let z = unit(cross(x, g.across())).unwrap_or([0.0, 0.0, 1.0]);
                let z = if z[2] < 0.0 { mul(z, -1.0) } else { z };
                let level = x[2].abs() < 1e-9 && (z[2] - 1.0).abs() < 1e-9;
                let (angle, tilt) = if level { (x[1].atan2(x[0]).to_degrees(), None) } else { (0.0, Some([x, z])) };
                Ok(Built {
                    name: Some(format!("{what} Cap {size}{}", if material.is_empty() { String::new() } else { format!(" {material}") })),
                    family,
                    at: p,
                    angle,
                    tilt,
                })
            }
            Made::Flex { run, points, diameter, ends, material, .. } => {
                let placed = m.component_placement(c);
                let [ax, ay, az] = placed.axes;
                let local = |v: P3| [dot(v, ax), dot(v, ay), dot(v, az)];
                let mut pts = points.clone();
                let mut ways = [None, None];
                for (i, e) in ends.iter().enumerate() {
                    if let Some((at, way)) = e.as_ref().and_then(|j| joint(m, j)) {
                        let k = if i == 0 { 0 } else { pts.len() - 1 };
                        pts[k] = local(sub(at, placed.origin));
                        ways[i] = Some(local(way));
                    }
                }
                let line = curve(&pts, ways, (diameter / 4.0).max(20.0));
                let n = line.len();
                // Its corrugations, one turn in from the other, its ends smooth.
                let r = diameter / 2.0;
                let radii: Vec<f64> = (0..n).map(|i| if i % 2 == 1 && i + 1 < n { r * 0.94 } else { r }).collect();
                let length = line.windows(2).map(|w| len(sub(w[1], w[0]))).sum::<f64>();
                let (category, kind) = if run == "duct" { ("ductfitting", "coupling") } else { ("pipefitting", "coupling") };
                let mut family = family(
                    category,
                    Some(kind),
                    ("", ""),
                    tube(&line, &radii, 16),
                    material,
                    &[("Diameter", *diameter), ("Length", length)],
                )?;
                let end = |i: usize, j: usize| {
                    let way = unit(sub(line[i], line[j])).unwrap_or([1.0, 0.0, 0.0]).map(|v| (v * 1e6).round() / 1e6);
                    json!({"kind": run, "at": line[i].map(|v| (v * 1000.0).round() / 1000.0), "direction": way, "size": diameter})
                };
                family.connectors = serde_json::from_value(json!([end(0, 1), end(n - 1, n - 2)])).map_err(|e| e.to_string())?;
                Ok(Built { name: None, family, at: here, angle: c.angle, tilt: c.tilt })
            }
            Made::Text { text, size, depth, font, bold, flat, material } => {
                let tris = letters(text, *size, *depth, font, *bold, *flat);
                let family = family("generic", None, ("IFCBUILDINGELEMENTPROXY", "NOTDEFINED"), tris, material, &[("Depth", *depth)])?;
                Ok(Built { name: None, family, at: here, angle: c.angle, tilt: c.tilt })
            }
            Made::Form { solid, void, class, material, .. } => {
                let ifc = CLASSES.iter().find(|(k, ..)| k == class).or(CLASSES.first()).map_or(("", ""), |(_, c, p)| (*c, *p));
                let tris = solid.tris()?;
                let volume = Solid::volume(&tris);
                let mut family = family("generic", None, ifc, tris, material, &[])?;
                family.parameters.extend(numbers(&[("Volume m3", volume)]));
                if *void {
                    family.forms.iter_mut().for_each(|f| f.void = true);
                } else {
                    in_plan(&mut family, &solid.plan());
                }
                Ok(Built { name: None, family, at: here, angle: c.angle, tilt: c.tilt })
            }
            Made::Embed { host, wall } => {
                let (h, w) = (m.elements.id(*host), m.elements.id(*wall));
                let (h, w) = h.zip(w).ok_or("the wall it stands in is gone")?;
                let tris = forms::embedded(m, h, w)?;
                let o = tris.first().map(|t| t[0]).ok_or("it has no shape")?;
                let tris = tris.into_iter().map(|t| t.map(|p| sub(p, o))).collect();
                let mut family = family("generic", None, ("IFCBUILDINGELEMENTPROXY", "NOTDEFINED"), tris, "", &[])?;
                family.forms.iter_mut().for_each(|f| f.void = true);
                Ok(Built { name: None, family, at: o, angle: 0.0, tilt: None })
            }
            Made::Cope { beam, by, gap } => {
                let boxes = fixings::cope(m, *beam, *by, *gap)?;
                let o = boxes.first().and_then(|b| b.first()).map(|t| t[0]).ok_or("it has no shape")?;
                let mut out: Option<Family> = None;
                for tris in boxes {
                    let tris = tris.into_iter().map(|t| t.map(|p| sub(p, o))).collect();
                    let part = family("generic", None, ("IFCBUILDINGELEMENTPROXY", "NOTDEFINED"), tris, "", &[])?;
                    match &mut out {
                        Some(f) => f.forms.extend(part.forms),
                        None => out = Some(part),
                    }
                }
                let mut family = out.ok_or("it has no shape")?;
                family.forms.iter_mut().for_each(|f| f.void = true);
                Ok(Built { name: None, family, at: o, angle: 0.0, tilt: None })
            }
            Made::Skin { hosts, faces, across, up, width, depth, glass, out, material, pane, lay } => {
                let mut found = Vec::new();
                for h in hosts {
                    let id = m.elements.id(*h).ok_or("what it stands on is gone")?;
                    found.extend(forms::faces(m, id, *faces)?);
                }
                let found = forms::unfolded(found);
                let laid: Vec<(Vec<Vec<P3>>, P3)> = found.iter().map(|f| (f.loops.clone(), f.out)).collect();
                let bars = bars(&laid, [*across, *up], *width, Some(*out), *lay)?;
                let o = bars.first().map(|b| b.a).ok_or("there is no face there for a curtain system")?;
                let length = bars.iter().map(|b| len(sub(b.b, b.a))).sum::<f64>();
                let area: f64 = found.iter().flat_map(|f| &f.tris).map(|t| len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) / 2e6).sum();
                let tris = bars.iter().flat_map(|b| b.solid(o, *width, *depth)).collect();
                let mut made = family("generic", None, ("IFCCURTAINWALL", "NOTDEFINED"), tris, material, &[("Length", length)])?;
                if *glass > 0.0 {
                    let panes = family("generic", None, ("IFCPLATE", "CURTAIN_PANEL"), forms::panes(&found, *glass, *out, o), pane, &[])?;
                    made.forms.extend(panes.forms);
                }
                made.parameters.extend(numbers(&[("Area m2", area)]));
                Ok(Built { name: None, family: made, at: o, angle: 0.0, tilt: None })
            }
            Made::Patch { host, side, ring, thickness, material, .. } => {
                let id = m.elements.id(*host).ok_or("the face it is on is gone")?;
                let ground = matches!(m.elements.get(id), Some(Element::Toposolid(_)));
                let place = crate::groups::Placement { at: c.at, angle: c.angle, mirrored: c.mirrored };
                let on: Vec<P2> = if *side == Side::Top { ring.iter().map(|q| place.forward()(*q)).collect() } else { ring.clone() };
                let tris = forms::patch(m, id, *side, &on, *thickness)?;
                let area: f64 = geom::area(ring).abs() / 1e6;
                let ifc =
                    if ground { ("IFCSLAB", "PAVING") } else { ("IFCCOVERING", if *side == Side::Top { "FLOORING" } else { "CLADDING" }) };
                let (o, tris): (P3, Vec<Tri>) = if *side == Side::Top {
                    let z = tris.iter().flatten().map(|p| p[2]).fold(f64::INFINITY, f64::min);
                    let own = |p: P3| {
                        let q = place.backward()(P2(p[0], p[1]));
                        [q.0, q.1, p[2] - z]
                    };
                    let turn = |t: Tri| if c.mirrored { [t[0], t[2], t[1]] } else { t };
                    ([c.at.0, c.at.1, z], tris.into_iter().map(|t| turn(t.map(own))).collect())
                } else {
                    let o = tris.first().map(|t| t[0]).ok_or("it has no shape")?;
                    (o, tris.into_iter().map(|t| t.map(|p| sub(p, o))).collect())
                };
                let mut family = family("generic", None, ifc, tris, material, &[])?;
                family.parameters.extend(numbers(&[("Area m2", area)]));
                in_plan(&mut family, if *side == Side::Top { std::slice::from_ref(ring) } else { &[] });
                Ok(Built { name: None, family, at: o, angle: if *side == Side::Top { c.angle } else { 0.0 }, tilt: None })
            }
            Made::Capital { column, shape, width, depth, height, material } => {
                let e = m.elements.get(*column).ok_or("the column it is on is gone")?;
                let k = e.column().ok_or("what it is on isn't a column")?;
                let (lo, hi) = m.column_span(e);
                if hi - lo < *height {
                    return Err("the column is shorter than its capital".into());
                }
                let t = m.column_type(e).ok_or("the column it is on has no type")?;
                let (w, d) = (t.width / 2.0, if t.round { t.width } else { t.depth } / 2.0);
                let section = [P2(-w, -d), P2(w, -d), P2(w, d), P2(-w, d)];
                let round = t.round && t.profile.is_none();
                let tris = forms::head(*shape, &section, round, [*width, *depth, *height]);
                let sizes = [("Width", *width), ("Depth", *depth), ("Height", *height)];
                let ifc = if *shape == Head::Drop { ("IFCSLAB", "NOTDEFINED") } else { ("IFCCOLUMN", "NOTDEFINED") };
                let family = family("generic", None, ifc, tris, material, &sizes)?;
                Ok(Built { name: None, family, at: [k.at.0, k.at.1, hi], angle: k.angle, tilt: None })
            }
            Made::Cladding { hosts, faces, across, up, joint, thickness, out, stagger, spiders, material, metal, lay } => {
                let mut found = Vec::new();
                for h in hosts {
                    let id = m.elements.id(*h).ok_or("what it stands on is gone")?;
                    found.extend(forms::faces(m, id, *faces)?);
                }
                let found = forms::unfolded(found);
                let o = found
                    .first()
                    .and_then(|f| f.loops.first())
                    .and_then(|r| r.first())
                    .copied()
                    .ok_or("there is no face there for a cladding")?;
                let clad =
                    fixings::Clad { across: *across, up: *up, joint: *joint, thick: *thickness, off: *out, stagger: *stagger, lay: *lay };
                let clothed = fixings::cladding(&found, &clad, *spiders, o)?;
                let ifc = if *spiders { ("IFCCURTAINWALL", "NOTDEFINED") } else { ("IFCCOVERING", "CLADDING") };
                let mut made = family("generic", None, ifc, clothed.panels, material, &[("Panels", clothed.count as f64)])?;
                if !clothed.spiders.is_empty() {
                    made.forms.extend(family("generic", None, ifc, clothed.spiders, metal, &[])?.forms);
                }
                made.parameters.extend(numbers(&[("Area m2", clothed.area)]));
                Ok(Built { name: None, family: made, at: o, angle: 0.0, tilt: None })
            }
            Made::Mesh { host, side, bottom, mesh, material } => {
                let id = m.elements.id(*host).ok_or("what it reinforces is gone")?;
                let wires = fixings::mesh(&fixings::mesh_faces(m, id, *side, *bottom)?, mesh)?;
                let o = wires.first().map(|w| w.0).ok_or("there is no room there for a mesh")?;
                let tris = wires.iter().flat_map(|(a, b, d)| tube(&[sub(*a, o), sub(*b, o)], &[d / 2.0, d / 2.0], 6)).collect();
                let length: f64 = wires.iter().map(|(a, b, _)| len(sub(*b, *a))).sum();
                let weight: f64 = wires.iter().map(|(a, b, d)| crate::rebar::weight_kg(*d, len(sub(*b, *a)))).sum();
                let mut made = family("generic", None, ("IFCREINFORCINGMESH", "NOTDEFINED"), tris, material, &[("Length", length)])?;
                made.parameters.extend(numbers(&[("Weight kg", weight)]));
                Ok(Built { name: None, family: made, at: o, angle: 0.0, tilt: None })
            }
            Made::Joint { beam, end, support, joining, sizes, material } => {
                let e = m.elements.get(*beam).ok_or("the beam it is on is gone")?;
                let g = m.run_geom(e).ok_or("the beam it is on is gone")?;
                let (p, q) = if *end { (g.b, g.a) } else { (g.a, g.b) };
                let x = unit(sub(q, p)).ok_or("the beam it is on has no length")?;
                let by = support.and_then(|s| m.elements.id(s)).and_then(|s| fixings::past(m, s, p, x, 1000.0)).unwrap_or(0.0);
                if g.length() < by + sizes.thickness + 10.0 {
                    return Err("the beam is too short for its connection".into());
                }
                let h = if g.round { g.width } else { g.depth };
                let tris = fixings::joint(*joining, sizes, m.run_type(e), g.width, h);
                let family = family("generic", None, ("IFCPLATE", "NOTDEFINED"), tris, material, &[("Thickness", sizes.thickness)])?;
                let z = unit(cross(x, g.across())).unwrap_or([0.0, 0.0, 1.0]);
                let z = if z[2] < 0.0 { mul(z, -1.0) } else { z };
                let level = x[2].abs() < 1e-9 && (z[2] - 1.0).abs() < 1e-9;
                let (angle, tilt) = if level { (x[1].atan2(x[0]).to_degrees(), None) } else { (0.0, Some([x, z])) };
                Ok(Built { name: None, family, at: add(p, mul(x, by)), angle, tilt })
            }
            Made::Plates { beam, ends, spacing, thickness, past, material } => {
                let g = m.elements.get(*beam).and_then(|e| m.run_geom(e).map(|g| g.own())).ok_or("the beam it is on is gone")?;
                let (l, x) = (g.length(), unit(sub(g.b, g.a)).ok_or("the beam it is on has no length")?);
                if l < thickness * 2.0 + 10.0 {
                    return Err("the beam is too short for plates".into());
                }
                let (w, h) = (g.width / 2.0, if g.round { g.width } else { g.depth } / 2.0);
                let plate = |at: f64, by: f64| block([at, -w - by, -h - by], [at + thickness, w + by, h + by]);
                let mut tris = Vec::new();
                if *ends {
                    tris.extend(plate(0.0, *past));
                    tris.extend(plate(l - thickness, *past));
                }
                if *spacing > 0.0 {
                    let n = ((l / spacing - 1e-6).ceil() as usize).clamp(1, 2000);
                    tris.extend((1..n).flat_map(|i| plate(l * i as f64 / n as f64 - thickness / 2.0, 0.0)));
                }
                let family = family("generic", None, ("IFCPLATE", "NOTDEFINED"), tris, material, &[("Thickness", *thickness)])?;
                let z = unit(cross(x, g.across())).unwrap_or([0.0, 0.0, 1.0]);
                let z = if z[2] < 0.0 { mul(z, -1.0) } else { z };
                let level = x[2].abs() < 1e-9 && (z[2] - 1.0).abs() < 1e-9;
                let (angle, tilt) = if level { (x[1].atan2(x[0]).to_degrees(), None) } else { (0.0, Some([x, z])) };
                Ok(Built { name: None, family, at: g.a, angle, tilt })
            }
        }
    }
}

/// Parameters that hold numbers, not lengths, for a schedule to list.
fn numbers(of: &[(&str, f64)]) -> Vec<crate::family::Parameter> {
    let v: Vec<Value> =
        of.iter().map(|(n, v)| json!({"name": n, "value": (v * 1000.0).round() / 1000.0 + 0.0, "kind": "number"})).collect();
    serde_json::from_value(json!(v)).unwrap_or_default()
}

/// What a family of a mesh draws in a plan: `loops`, not the hull round it; nothing where it stands on a face.
fn in_plan(family: &mut Family, loops: &[Vec<P2>]) {
    let r = |v: f64| (v * 100.0).round() / 100.0 + 0.0;
    let symbols: Vec<Value> = loops
        .iter()
        .filter(|l| l.len() > 2)
        .flat_map(|l| {
            // One of many points, a circle's or a spline's, in lines of as many as a symbol may have, end to end.
            let line: Vec<Value> = l.iter().chain(l.first()).map(|q| json!([r(q.0), r(q.1)])).collect();
            let most = crate::family::MAX_PROFILE - 1;
            (0..line.len() - 1)
                .step_by(most)
                .map(|i| json!({"line": line.iter().skip(i).take(most + 1).collect::<Vec<_>>(), "visibility": {"coarse": true}}))
                .collect::<Vec<_>>()
        })
        .take(crate::family::MAX_SYMBOLS)
        .collect();
    if let Ok(symbols) = serde_json::from_value(json!(symbols)) {
        family.symbols = symbols;
        for f in &mut family.forms {
            f.visibility = Some(crate::family::Visibility { plan: false, ..Default::default() });
        }
    }
}

/// `text` as solid letters `size` high and `depth` deep, from the start of its first line's foot: upright, read looking along +y,
/// or `flat`, read from above.
fn letters(text: &str, size: f64, depth: f64, font: &str, bold: bool, flat: bool) -> Vec<Tri> {
    let Ok(mut t) = serde_json::from_value::<crate::text::TextType>(json!({"font": font, "bold": bold})) else { return Vec::new() };
    // Laid out at 10 mm on paper, its lines apart as a note's are.
    t.size = 10.0;
    let styles = crate::text::styles(&t, text, false, &[]);
    let drawn = crate::text::layout(&t, text, &styles).drawn();
    let k = size / 10.0;
    let foot = f64::from(
        drawn
            .fill
            .iter()
            .flatten()
            .flatten()
            .map(|p| p.1)
            .chain(drawn.strokes.iter().flat_map(|(l, _)| l.iter().map(|p| p.1)))
            .fold(f32::NEG_INFINITY, f32::max),
    );
    let place = |p: (f32, f32), back: bool| -> P3 {
        let (x, y) = (f64::from(p.0) * k, (foot - f64::from(p.1)) * k);
        if flat { [x, y, if back { 0.0 } else { depth }] } else { [x, if back { 0.0 } else { -depth }, y] }
    };
    let mut out = Vec::new();
    let mut solid = |rings: &[Vec<(f32, f32)>]| {
        for [a, b, c] in crate::text::triangles(rings) {
            // Which way round it is given, seen from the front with y up.
            let turn = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            let (b, c) = if turn > 0.0 { (c, b) } else { (b, c) };
            out.push([place(a, false), place(b, false), place(c, false)]);
            out.push([place(a, true), place(c, true), place(b, true)]);
        }
        // Its sides, the outside of the outline out: the biggest ring says which way round that is.
        let area =
            |r: &Vec<(f32, f32)>| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f32>();
        let outer = rings.iter().map(area).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(1.0);
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                let (a, b) = if outer > 0.0 { (b, a) } else { (a, b) };
                out.push([place(a, true), place(b, true), place(b, false)]);
                out.push([place(a, true), place(b, false), place(a, false)]);
            }
        }
    };
    for rings in &drawn.fill {
        solid(rings);
    }
    for (line, width) in &drawn.strokes {
        for w in line.windows(2) {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let l = dx.hypot(dy);
            if l > 1e-6 {
                let (nx, ny) = (-dy / l * width / 2.0, dx / l * width / 2.0);
                solid(&[vec![
                    (w[0].0 + nx, w[0].1 + ny),
                    (w[0].0 - nx, w[0].1 - ny),
                    (w[1].0 - nx, w[1].1 - ny),
                    (w[1].0 + nx, w[1].1 + ny),
                ]]);
            }
        }
    }
    out
}

/// A family name `base` 1, 2, … that isn't taken.
fn free_name(m: &Model, base: &str) -> String {
    let taken: BTreeSet<usize> = m.families.keys().filter_map(|k| k.strip_prefix(base)?.trim().parse().ok()).collect();
    let n = (1..).find(|n| !taken.contains(n)).unwrap_or(1);
    format!("{base} {n}")
}

/// A new component made of `made`, on `level`, at `at` turned by `angle`: its id.
pub fn put(s: &mut Session, made: Made, level: Guid, at: P3, angle: f64) -> Result<Id, String> {
    made.check()?;
    let m = &s.model;
    let c = Component {
        adaptive: None,
        family: String::new(),
        type_name: "Standard".into(),
        level,
        at: P2(at[0], at[1]),
        angle,
        offset: hundredth(at[2] - m.elevation(level)),
        mirrored: false,
        tilt: None,
        params: BTreeMap::new(),
        host: None,
        panel: None,
        made: Some(Box::new(made)),
    };
    let c = settle(s, None, c)?;
    Ok(s.model_mut().insert(Element::Component(c)))
}

/// The name of the family of round piles `d` mm across and `length` mm long, down from its origin, made where there is none.
pub fn pile(s: &mut Session, d: f64, length: f64, material: &str) -> Result<String, String> {
    let name = format!("Pile {} x {}", number(d), number(length));
    let name = if material.is_empty() { name } else { format!("{name} {material}") };
    if !s.model.families.contains_key(&name) {
        let tris = tube(&[[0.0, 0.0, -length], [0.0; 3]], &[d / 2.0, d / 2.0], 24);
        let made = family("generic", None, ("IFCPILE", "BORED"), tris, material, &[("Diameter", d), ("Length", length)])?;
        let m = s.model_mut();
        m.families.insert(name.clone(), made);
        m.adopt_materials();
    }
    Ok(name)
}

/// The name of the family of base plates `w` by `h` mm and `t` thick on the origin, with `bolts` anchor bolts `d` mm across near its
/// edge, made where there is none.
pub fn base_plate(s: &mut Session, [w, h, t]: [f64; 3], bolts: usize, d: f64, material: &str) -> Result<String, String> {
    let name = format!("Base Plate {} x {} x {}", number(w), number(h), number(t));
    let name = if bolts > 0 { format!("{name} {bolts}M{}", number(d)) } else { name };
    let name = if material.is_empty() { name } else { format!("{name} {material}") };
    if !s.model.families.contains_key(&name) {
        let mut tris = block([-w / 2.0, -h / 2.0, 0.0], [w / 2.0, h / 2.0, t]);
        let (x, y) = (w / 2.0 - 2.0 * d, h / 2.0 - 2.0 * d);
        let corners = [(-x, -y), (x, -y), (x, y), (-x, y)];
        let mids = [(0.0, -y), (x, 0.0), (0.0, y), (-x, 0.0)];
        for (x, y) in corners.into_iter().chain(mids).take(bolts) {
            tris.extend(tube(&[[x, y, -20.0 * d], [x, y, t + 2.0 * d]], &[d / 2.0, d / 2.0], 12));
            // Its nut.
            tris.extend(tube(&[[x, y, t], [x, y, t + 0.8 * d]], &[d * 0.92, d * 0.92], 6));
        }
        let sizes = [("Width", w), ("Length", h), ("Thickness", t)];
        let made = family("generic", None, ("IFCDISCRETEACCESSORY", "ANCHORPLATE"), tris, material, &sizes)?;
        let m = s.model_mut();
        m.families.insert(name.clone(), made);
        m.adopt_materials();
    }
    Ok(name)
}

/// `c` (component `id`, or a new one) made again of what it is made of, its family with it.
fn settle(s: &mut Session, id: Option<Id>, mut c: Component) -> Result<Component, String> {
    let Some(made) = c.made.clone() else { return Ok(c) };
    let b = made.build(&s.model, &c)?;
    let name = match b.name {
        Some(name) => name,
        None => {
            // One of its own: a copy's isn't the one it was copied from's.
            let shared =
                |f: &str| s.model.elements.iter().any(|(i, e)| Some(*i) != id && matches!(e, Element::Component(o) if o.family == f));
            if c.family.is_empty() || shared(&c.family) { free_name(&s.model, made.label()) } else { c.family.clone() }
        }
    };
    if s.model.families.get(&name).is_none_or(|f| f.forms != b.family.forms || f.connectors != b.family.connectors) {
        let m = s.model_mut();
        m.families.insert(name.clone(), b.family);
        m.adopt_materials();
    }
    let hosted = !matches!(*made, Made::Text { .. } | Made::Flex { .. } | Made::Form { .. } | Made::Patch { side: Side::Top, .. });
    c.family = name;
    if matches!(*made, Made::Patch { side: Side::Top, .. }) {
        c.offset = hundredth(b.at[2] - s.model.elevation(c.level));
        c.tilt = None;
    }
    if hosted {
        c.at = geom::micron(P2(b.at[0], b.at[1]));
        c.offset = hundredth(b.at[2] - s.model.elevation(c.level));
        (c.angle, c.tilt, c.mirrored) = (b.angle, b.tilt, false);
    }
    Ok(c)
}

/// Where a command moved `c` itself, from where `old` was, what it is made of takes the move: a sweep goes up or down, a hanger
/// along its run.
fn moved(m: &Model, old: &Component, c: &mut Component) {
    let dz = c.offset - old.offset;
    let by = c.at - old.at;
    let Some(made) = c.made.as_deref_mut() else { return };
    match made {
        Made::Sweep { height, .. } => *height = hundredth(*height + dz),
        Made::Hanger { run, at, .. } => {
            if let Some(g) = m.elements.get(*run).and_then(|e| m.run_geom(e).map(|g| g.own()))
                && let Some(d) = unit(sub(g.b, g.a))
            {
                *at = hundredth((*at + by.0 * d[0] + by.1 * d[1]).clamp(0.0, g.length()));
            }
        }
        // A region of a wall's face slides over it.
        Made::Patch { host, side: Side::Exterior | Side::Interior, ring, .. } => {
            if let Some(w) = m.elements.id(*host).and_then(|id| m.wall(id)) {
                let along = by.dot((w.end - w.start).unit());
                ring.iter_mut().for_each(|q| *q = geom::micron(*q + P2(along, dz)));
            }
        }
        _ => {}
    }
}

/// Each wall that stands in another goes with it where the command moved the other alone.
fn follow_hosts(s: &mut Session, before: &Arc<Model>) {
    let mut moves = Vec::new();
    for e in s.model.elements.values() {
        let Element::Component(c) = e else { continue };
        let Some(Made::Embed { host, wall }) = c.made.as_deref() else { continue };
        let ends = |m: &Model, g: &Guid| m.elements.id(*g).and_then(|id| m.wall(id)).map(|w| (w.start, w.end, w.level, w.base_offset));
        let (Some(h0), Some(h1)) = (ends(before, host), ends(&s.model, host)) else { continue };
        let (Some(w0), Some(w1)) = (ends(before, wall), ends(&s.model, wall)) else { continue };
        if h0 == h1 || w0 != w1 {
            continue;
        }
        // Along and beside the host as it stood, from its start: a host made longer leaves it where it is.
        let (u, v) = ((h0.1 - h0.0).unit(), (h1.1 - h1.0).unit());
        let still = |p: P2| geom::dist_to_segment(p, h1.0, h1.1) < NEAR;
        if still(w0.0) && still(w0.1) && h0.3 == h1.3 && h0.2 == h1.2 {
            continue;
        }
        let place = |p: P2| {
            let d = p - h0.0;
            geom::micron(h1.0 + v * d.dot(u) + v.perp() * d.dot(u.perp()))
        };
        let up = if h0.2 == h1.2 { h1.3 - h0.3 } else { 0.0 };
        moves.push((*wall, place(w0.0), place(w0.1), if w0.2 == h0.2 { h1.2 } else { w0.2 }, w0.3 + up));
    }
    for (g, start, end, level, base) in moves {
        let Some(id) = s.model.elements.id(g) else { continue };
        if let Some(Element::Wall(w)) = s.model_mut().elements.get_mut(id) {
            (w.start, w.end, w.level, w.base_offset) = (start, end, level, base);
        }
    }
}

/// Each void that opens one element alone (a niche, an opening in a beam) goes with it where the command moved that alone.
fn follow_opened(s: &mut Session, before: &Arc<Model>) {
    // Two points and a height that move as the element does.
    let frame = |m: &Model, g: Guid| -> Option<(P2, P2, f64)> {
        let id = m.elements.id(g)?;
        match m.elements.get(id)? {
            Element::Wall(w) => Some((w.start, w.end, m.own_base(w))),
            e @ (Element::Column(k) | Element::StructuralColumn(k) | Element::Footing(k)) => {
                let (sin, cos) = k.angle.to_radians().sin_cos();
                Some((k.at, k.at + P2(cos, sin) * 1000.0, m.column_span(e).0))
            }
            Element::Floor(f) => Some((*f.boundary.first()?, *f.boundary.get(1)?, m.elevation(f.level) + f.offset)),
            Element::Ceiling(f) => Some((*f.boundary.first()?, *f.boundary.get(1)?, m.elevation(f.level) + f.offset)),
            e => m.run_geom(e).map(|g| (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]), g.a[2])),
        }
    };
    let mut moves = Vec::new();
    for (id, e) in &s.model.elements {
        let Element::Component(c) = e else { continue };
        let Some(Made::Form { void: true, hosts, .. }) = c.made.as_deref() else { continue };
        let ([host], Some(Element::Component(was))) = (hosts.as_slice(), before.elements.get(*id)) else { continue };
        if (was.at, was.offset, was.angle, was.level) != (c.at, c.offset, c.angle, c.level) {
            continue;
        }
        let (Some(h0), Some(h1)) = (frame(before, *host), frame(&s.model, *host)) else { continue };
        if h0 == h1 {
            continue;
        }
        let ((d0, d1), dz) = ((h0.1 - h0.0, h1.1 - h1.0), h1.2 - h0.2);
        let turn = d0.cross(d1).atan2(d0.dot(d1));
        let turn = if turn.is_finite() && turn.abs() > 1e-6 { turn } else { 0.0 };
        // Made longer or shorter along its own line, it leaves what is in it where that is.
        let slid = geom::dist_to_segment(h0.0, h1.0, h1.1) < NEAR || geom::dist_to_segment(h1.0, h0.0, h0.1) < NEAR;
        let (from, to) = match (turn == 0.0 && slid && (d0.length() - d1.length()).abs() > NEAR, h0.1 == h1.1) {
            (true, _) => (P2(0.0, 0.0), P2(0.0, 0.0)),
            (false, true) => (h0.1, h1.1),
            _ => (h0.0, h1.0),
        };
        let d = c.at - from;
        let (sin, cos) = turn.sin_cos();
        let at = geom::micron(to + P2(d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos));
        moves.push((*id, at, c.angle + turn.to_degrees(), hundredth(c.offset + dz)));
    }
    for (id, at, angle, offset) in moves {
        if let Some(Element::Component(c)) = s.model_mut().elements.get_mut(id) {
            (c.at, c.angle, c.offset) = (at, angle, offset);
        }
    }
}

/// The sweeps of the wall types run along the walls of each on every level: made, taken off and given their walls as the command left
/// them. One the user changed or deleted is changed or deleted in its type.
fn sync_types(s: &mut Session, before: &Arc<Model>) -> Result<(), String> {
    let has = |m: &Model| m.types.wall.values().any(|t| !t.sweeps.is_empty());
    if !has(&s.model) && !has(before) {
        return Ok(());
    }
    type Key = (String, usize, Guid);
    // Each type's walls on each level, the first thousand of them.
    let walls_of = |m: &Model| {
        let mut by: BTreeMap<(String, Guid), Vec<Guid>> = BTreeMap::new();
        for (id, e) in &m.elements {
            let Element::Wall(w) = e else { continue };
            if m.types.wall.get(&w.type_name).is_some_and(|t| !t.sweeps.is_empty() && t.curtain.is_none()) {
                by.entry((w.type_name.clone(), w.level)).or_default().push(m.guid(*id));
            }
        }
        by.values_mut().for_each(|v| v.truncate(1000));
        by
    };
    let placed = |m: &Model| -> Vec<(Key, Id, Made)> {
        let of = |(id, e): (&Id, &Element)| match e {
            Element::Component(c) => match c.made.as_deref() {
                Some(made @ Made::Sweep { of: Some((t, i)), .. }) => Some(((t.clone(), *i, c.level), *id, made.clone())),
                _ => None,
            },
            _ => None,
        };
        m.elements.iter().filter_map(of).collect()
    };
    let (was, mut now) = (placed(before), placed(&s.model));
    // What the user did to one of them is done to its type, if the command left the type alone.
    let mut dropped: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut changed: BTreeMap<(String, usize), TypeSweep> = BTreeMap::new();
    for ((t, i, _), id, old) in &was {
        let same = s.model.types.wall.get(t).zip(before.types.wall.get(t)).is_some_and(|(a, b)| a.sweeps == b.sweeps);
        if !same {
            continue;
        }
        match now.iter().find(|(_, n, _)| n == id) {
            Some((_, _, new)) => {
                if let (Some(a), Some(b)) = (TypeSweep::from(old), TypeSweep::from(new))
                    && a != b
                {
                    changed.insert((t.clone(), *i), b);
                }
            }
            None => {
                let stands = |g: &Guid| matches!(s.model.elements.get(*g), Some(Element::Wall(w)) if w.type_name == *t);
                if old.hosts().iter().any(stands) {
                    dropped.insert((t.clone(), *i));
                }
            }
        }
    }
    if !dropped.is_empty() || !changed.is_empty() {
        let types = &mut s.model_mut().types.wall;
        for ((t, i), new) in changed {
            if let Some(slot) = types.get_mut(&t).and_then(|t| t.sweeps.get_mut(i)) {
                *slot = new;
            }
        }
        for (t, i) in dropped.iter().rev() {
            if let Some(t) = types.get_mut(t).filter(|t| *i < t.sweeps.len()) {
                t.sweeps.remove(*i);
            }
        }
        now = placed(&s.model);
    }
    let mut want: BTreeMap<Key, Made> = BTreeMap::new();
    for ((t, level), hosts) in walls_of(&s.model) {
        let sweeps = s.model.types.wall.get(&t).map(|t| t.sweeps.as_slice()).unwrap_or_default();
        for (i, sweep) in sweeps.iter().enumerate() {
            want.insert((t.clone(), i, level), sweep.along(hosts.clone(), &t, i));
        }
    }
    let mut spare = Vec::new();
    for (key, id, made) in now {
        match want.remove(&key) {
            Some(w) if w == made => {}
            Some(w) => {
                if let Some(Element::Component(c)) = s.model_mut().elements.get_mut(id) {
                    c.made = Some(Box::new(w));
                }
            }
            None => spare.push(id),
        }
    }
    if !spare.is_empty() {
        crate::commands::delete_ids(s, &spare)?;
    }
    for ((_, _, level), made) in want {
        // One the walls leave no room for, doors all along say, is made once they do.
        made.check()?;
        let _ = put(s, made, level, [0.0; 3], 0.0);
    }
    Ok(())
}

/// After a command: what it changed takes what is made for it along. One whose host is gone, or that is left no shape, goes, and
/// so does a family of a made component nothing is of any more.
pub(crate) fn keep(s: &mut Session, before: &Arc<Model>) -> Result<(), String> {
    sync_types(s, before)?;
    let made = |e: &Element| matches!(e, Element::Component(c) if c.made.is_some());
    if !s.model.elements.values().any(made) && !before.elements.values().any(made) {
        return Ok(());
    }
    let changed = match s.model.changed_since(before) {
        Changed::Ids(ids) if ids.is_empty() => return Ok(()),
        Changed::Ids(ids) => Some(ids),
        Changed::All => None,
    };
    // Heights hang on levels, hangers on what is over them and sweeps on the walls that join theirs and their openings.
    let kind = |f: fn(&Element) -> bool| {
        changed
            .as_ref()
            .is_none_or(|ids| ids.iter().any(|i| s.model.elements.get(*i).is_some_and(f) || before.elements.get(*i).is_some_and(f)))
    };
    let levels = kind(|e| matches!(e, Element::Level(_)));
    let slabs = kind(|e| matches!(e, Element::Floor(_) | Element::Roof(_)));
    let walls = kind(|e| matches!(e, Element::Wall(_) | Element::Door(_) | Element::Window(_)));
    let touched = |g: Guid| changed.as_ref().is_none_or(|ids| s.model.elements.id(g).is_none_or(|i| ids.contains(&i)));
    let mut again: Vec<(u8, Id, Component)> = Vec::new();
    for (id, e) in &s.model.elements {
        let Element::Component(c) = e else { continue };
        let Some(made) = &c.made else { continue };
        let theirs = match **made {
            Made::Sweep { along: Along::Exterior | Along::Interior, .. } => walls,
            Made::Hanger { .. } => slabs,
            // What lies on a face changes with what cuts the face, and a capital with the slab its column goes up to.
            Made::Patch { .. } | Made::Skin { .. } | Made::Cladding { .. } | Made::Mesh { .. } => walls,
            Made::Capital { .. } => slabs,
            _ => false,
        };
        if levels || theirs || changed.as_ref().is_none_or(|ids| ids.contains(id)) || made.hosts().into_iter().any(touched) {
            // A flexible run follows what the others end on.
            again.push((u8::from(matches!(**made, Made::Flex { .. })), *id, c.clone()));
        }
    }
    again.sort_by_key(|(k, id, _)| (*k, *id));
    follow_hosts(s, before);
    follow_opened(s, before);
    let mut gone = Vec::new();
    for (_, id, now) in again {
        let mut c = now.clone();
        if let Some(Element::Component(old)) = before.elements.get(id)
            && old.made == c.made
            && old.level == c.level
            && (old.at != c.at || old.offset != c.offset)
        {
            moved(&s.model, old, &mut c);
        }
        let hosts = c.made.as_ref().map(|m| m.hosts()).unwrap_or_default();
        let missing = hosts.iter().filter(|g| s.model.elements.get(**g).is_none()).count();
        match c.made.as_deref_mut() {
            // Along what is left of its walls, or free at the end it lost.
            Some(Made::Sweep { hosts, .. } | Made::Mullions { hosts, .. } | Made::Skin { hosts, .. } | Made::Cladding { hosts, .. })
                if missing > 0 && missing < hosts.len() =>
            {
                hosts.retain(|g| s.model.elements.get(*g).is_some())
            }
            // A form is what it was drawn, whatever it cut is gone.
            Some(Made::Form { hosts, .. }) => hosts.retain(|g| s.model.elements.get(*g).is_some()),
            // A beam whose support went keeps its connection, at its own end.
            Some(Made::Joint { beam, support, .. }) if missing > 0 && s.model.elements.get(*beam).is_some() => *support = None,
            Some(Made::Flex { ends, .. }) => ends.iter_mut().for_each(|e| *e = e.filter(|j| s.model.elements.get(j.element).is_some())),
            _ if missing > 0 => {
                gone.push(id);
                continue;
            }
            _ => {}
        }
        match settle(s, Some(id), c) {
            Ok(c) if c != now => {
                if let Some(slot) = s.model_mut().elements.get_mut(id) {
                    *slot = Element::Component(c);
                }
            }
            Ok(_) => {}
            Err(_) => gone.push(id),
        }
    }
    if !gone.is_empty() {
        crate::commands::delete_ids(s, &gone)?;
    }
    // The families of the made ones there were, which nothing is of now.
    let used: BTreeSet<&str> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Component(c) => Some(c.family.as_str()),
            _ => None,
        })
        .collect();
    let idle: BTreeSet<String> = before
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Component(c) if c.made.is_some() && !used.contains(c.family.as_str()) => Some(c.family.clone()),
            _ => None,
        })
        .filter(|f| s.model.families.contains_key(f))
        .collect();
    if !idle.is_empty() {
        let grouped = serde_json::to_string(&s.model.model_groups).unwrap_or_default();
        let m = s.model_mut();
        for f in idle.iter().filter(|f| !grouped.contains(f.as_str())) {
            m.families.remove(f);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "made_tests.rs"]
mod tests;
