//! The shapes of what is made of a drawing or of another element's faces: the solids and voids of Model In-Place, the hole an embedded
//! wall stands in, a curtain system over faces, a region of a face in a finish of its own, a column's capital, and a beam's plates.
//! Each is triangles in the axes the component is placed in; [`super::Made`] says what each is made of and places it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::{MAX_PROFILE, P3, Tri, add, cross, dot, len, mul, sub, unit};
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, Model};
use crate::{view3d, walls};

/// How many degrees a round side turns at most from one of its faces to the next.
const STEP: f64 = 7.5;
/// The most triangles a host has for a region or a curtain system to be laid on it.
const MOST_TRIS: usize = 60_000;

/// What Model In-Place draws, in its component's own axes, mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case", deny_unknown_fields)]
pub enum Solid {
    /// `ring`, less `holes`, up from its level by `height`.
    Extrusion {
        ring: Vec<P2>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<Vec<P2>>,
        height: f64,
    },
    /// `ring` at its foot, and at `height` that ring `scale` times as big, turned `twist` degrees and moved by `lean`.
    Blend {
        ring: Vec<P2>,
        height: f64,
        #[serde(default = "one")]
        scale: f64,
        #[serde(default)]
        twist: f64,
        #[serde(default)]
        lean: P2,
    },
    /// `ring`, [out from an upright axis, up], turned round it by `angle` degrees.
    Revolve { ring: Vec<P2>, angle: f64 },
    /// `ring`, [to the right of the way it goes, up], along `path`.
    Sweep {
        path: Vec<P3>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        closed: bool,
        ring: Vec<P2>,
    },
}

fn one() -> f64 {
    1.0
}

/// Which face of its host a region lies on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// A wall's: its ring is [along, up] from its location line's start and its base.
    Exterior,
    Interior,
    /// A floor's, a roof's or the ground's, from above: its ring is in its component's own axes.
    Top,
}

/// The faces of its hosts a curtain system stands on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Faces {
    /// Those that stand up, or lean less than 45°.
    #[default]
    Sides,
    /// Those that look up.
    Top,
    /// All but those that look down.
    All,
    /// A wall's exterior face alone; anything else's sides.
    Exterior,
}

/// Whether ring `r` is one a solid is made of: `least` points or more, near its origin, that go round an area.
fn ring_check(what: &str, r: &[P2]) -> Result<(), String> {
    if !(3..=MAX_PROFILE * 5).contains(&r.len()) {
        return Err(format!("{what} is 3 to {} points", MAX_PROFILE * 5));
    }
    if r.iter().any(|q| !q.is_finite() || q.0.abs() > MAX_COORD || q.1.abs() > MAX_COORD) {
        return Err(format!("{what} has a point past {MAX_COORD} mm"));
    }
    if geom::area(r).abs() < 1.0 {
        return Err(format!("{what} goes round no area"));
    }
    if crosses(r) {
        return Err(format!("{what} crosses itself"));
    }
    Ok(())
}

/// Whether ring `r` crosses itself; not looked into for one of very many points, a curve's.
pub fn crosses(r: &[P2]) -> bool {
    let edges: Vec<(P2, P2)> = geom::ring_edges(r).filter(|(a, b)| a.dist(*b) > 1e-6).collect();
    let n = edges.len();
    let side = |a: P2, b: P2, c: P2| (b - a).cross(c - a);
    (0..n).any(|i| {
        (i + 2..n).filter(|j| i > 0 || *j + 1 < n).any(|j| {
            let ((a, b), (c, d)) = (edges[i], edges[j]);
            let k = 1e-6 * a.dist(b) * c.dist(d);
            side(a, b, c) * side(a, b, d) < -k * k && side(c, d, a) * side(c, d, b) < -k * k
        })
    })
}

fn within(what: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && (lo..=hi).contains(&v) { Ok(()) } else { Err(format!("{what} is {lo} to {hi}, not {v}")) }
}

impl Solid {
    pub fn check(&self) -> Result<(), String> {
        match self {
            Solid::Extrusion { ring, holes, height } => {
                ring_check("an extrusion's `ring`", ring)?;
                if holes.len() > 200 {
                    return Err("an extrusion has at most 200 `holes`".into());
                }
                holes.iter().try_for_each(|h| ring_check("a hole", h))?;
                within("an extrusion's `height`", *height, 1.0, 1_000_000.0)
            }
            Solid::Blend { ring, height, scale, twist, lean } => {
                ring_check("a blend's `ring`", ring)?;
                within("a blend's `height`", *height, 1.0, 1_000_000.0)?;
                within("a blend's `scale`", *scale, 0.0, 100.0)?;
                within("a blend's `twist`", *twist, -1080.0, 1080.0)?;
                within("a blend's `lean`", lean.0, -1_000_000.0, 1_000_000.0)?;
                within("a blend's `lean`", lean.1, -1_000_000.0, 1_000_000.0)
            }
            Solid::Revolve { ring, angle } => {
                ring_check("a revolve's `ring`", ring)?;
                if ring.iter().any(|q| q.0 < -0.01) {
                    return Err("a revolve's `ring` stays on one side of its axis: its x is 0 or more".into());
                }
                within("a revolve's `angle`", *angle, 1.0, 360.0)
            }
            Solid::Sweep { path, ring, .. } => {
                ring_check("a sweep's `ring`", ring)?;
                if !(2..=MAX_PROFILE * 5).contains(&path.len()) || path.iter().flatten().any(|v| !v.is_finite() || v.abs() > MAX_COORD) {
                    return Err(format!("a sweep's `path` is 2 to {} points", MAX_PROFILE * 5));
                }
                let ways: Vec<P3> = path.windows(2).filter_map(|w| unit(sub(w[1], w[0]))).collect();
                if ways.is_empty() {
                    return Err("a sweep's `path` has no length".into());
                }
                if ways.windows(2).any(|w| dot(w[0], w[1]) < -0.98) {
                    return Err("a sweep's `path` turns back on itself".into());
                }
                Ok(())
            }
        }
    }

    /// Its triangles; none of what [`Solid::check`] refuses.
    pub fn tris(&self) -> Result<Vec<Tri>, String> {
        self.check()?;
        match self {
            Solid::Extrusion { ring, holes, height } => {
                let flat = crate::triangulation::constrained(ring, holes, &[], &[])?;
                let at = |i: usize, z: f64| flat.points.get(i).map_or([0.0; 3], |p| [p.0, p.1, z]);
                let mut out = Vec::new();
                for [a, b, c] in flat.triangles.iter().copied() {
                    out.push([at(a, *height), at(b, *height), at(c, *height)]);
                    out.push([at(a, 0.0), at(c, 0.0), at(b, 0.0)]);
                }
                for (r, hole) in std::iter::once((ring, false)).chain(holes.iter().map(|h| (h, true))) {
                    let ccw = geom::area(r) > 0.0;
                    for (a, b) in geom::ring_edges(r) {
                        let (a, b) = if ccw == hole { (b, a) } else { (a, b) };
                        let up = |p: P2, z: f64| [p.0, p.1, z];
                        out.push([up(a, 0.0), up(b, 0.0), up(b, *height)]);
                        out.push([up(a, 0.0), up(b, *height), up(a, *height)]);
                    }
                }
                Ok(out)
            }
            Solid::Blend { ring, height, scale, twist, lean } => {
                let ring = turned(ring);
                let n = ((twist.abs() / STEP).ceil() as usize).clamp(1, 200);
                // Turned and scaled about its own middle.
                let mid = geom::centroid(&ring);
                let layer = |i: usize| -> Vec<P3> {
                    let t = i as f64 / n as f64;
                    let (s, a) = (1.0 + (scale - 1.0) * t, (twist * t).to_radians());
                    ring.iter()
                        .map(|q| {
                            let d = (*q - mid) * s;
                            let p = mid + P2(d.0 * a.cos() - d.1 * a.sin(), d.0 * a.sin() + d.1 * a.cos()) + *lean * t;
                            [p.0, p.1, height * t]
                        })
                        .collect()
                };
                let layers: Vec<Vec<P3>> = (0..=n).map(layer).collect();
                Ok(lofted(&layers, &geom::triangulate(&ring), false))
            }
            Solid::Revolve { ring, angle } => {
                let ring = turned(ring);
                let full = *angle > 359.99;
                let n = ((angle / STEP).ceil() as usize).max(3);
                let layers: Vec<Vec<P3>> = (0..=n)
                    .map(|i| {
                        // The last of a whole turn is the first, to the bit.
                        let a = if full && i == n { 0.0 } else { (angle * i as f64 / n as f64).to_radians() };
                        ring.iter().map(|q| [q.0.max(0.0) * a.cos(), q.0.max(0.0) * a.sin(), q.1]).collect()
                    })
                    .collect();
                let mut out = Vec::new();
                for w in layers.windows(2) {
                    let m = ring.len();
                    for j in 0..m {
                        let k = (j + 1) % m;
                        out.push([w[0][j], w[1][k], w[0][k]].map(|p| p));
                        out.push([w[0][j], w[1][j], w[1][k]]);
                    }
                }
                if !full {
                    let (first, last) = (&layers[0], &layers[n]);
                    for [a, b, c] in geom::triangulate(&ring) {
                        out.push([first[a], first[b], first[c]]);
                        out.push([last[a], last[c], last[b]]);
                    }
                }
                Ok(out)
            }
            Solid::Sweep { path, closed, ring } => {
                let (rings, faces, closed) = along(path, *closed, &turned(ring))?;
                Ok(lofted(&rings, &faces, closed).into_iter().map(|[a, b, c]| [a, c, b]).collect())
            }
        }
    }

    /// Its outline in plan, where it is one; none where the hull round it says as much.
    pub fn plan(&self) -> Vec<Vec<P2>> {
        match self {
            Solid::Extrusion { ring, holes, .. } => std::iter::once(ring).chain(holes).cloned().collect(),
            Solid::Blend { ring, scale, twist, lean, .. } => {
                let mid = geom::centroid(ring);
                let a = twist.to_radians();
                let top = ring.iter().map(|q| {
                    let d = (*q - mid) * *scale;
                    mid + P2(d.0 * a.cos() - d.1 * a.sin(), d.0 * a.sin() + d.1 * a.cos()) + *lean
                });
                let top: Vec<P2> = top.collect();
                if *scale > 0.0 { vec![ring.clone(), top] } else { vec![ring.clone()] }
            }
            Solid::Revolve { ring, angle } => {
                let (lo, hi) = ring.iter().fold((f64::INFINITY, 0.0_f64), |(a, b), q| (a.min(q.0), b.max(q.0)));
                let n = ((angle / STEP).ceil() as usize).max(3);
                let arc =
                    |r: f64| (0..=n).map(move |i| (angle * i as f64 / n as f64).to_radians()).map(move |a| P2(r * a.cos(), r * a.sin()));
                if *angle > 359.99 {
                    let mut out = vec![arc(hi).collect()];
                    if lo > 1.0 {
                        out.push(arc(lo).collect());
                    }
                    out
                } else {
                    let inner: Vec<P2> = arc(lo.max(0.0)).collect();
                    vec![arc(hi).chain(inner.into_iter().rev()).collect()]
                }
            }
            Solid::Sweep { path, closed, ring } => {
                let mut flat: Vec<P2> = path.iter().map(|p| P2(p[0], p[1])).collect();
                flat.dedup_by(|a, b| a.dist(*b) < 1.0);
                if *closed && flat.first().zip(flat.last()).is_some_and(|(a, b)| a.dist(*b) < 1.0) {
                    flat.pop();
                }
                // One that stands up draws as the hull round it.
                if flat.len() < 2 {
                    return Vec::new();
                }
                let (lo, hi) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q.0), b.max(q.0)));
                let closed = *closed && flat.len() > 2;
                let (near, far) = (super::beside(&flat, closed, lo), super::beside(&flat, closed, hi));
                if closed { vec![near, far] } else { vec![near.into_iter().chain(far.into_iter().rev()).collect()] }
            }
        }
    }

    /// How much there is of it, m³.
    pub fn volume(tris: &[Tri]) -> f64 {
        tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum::<f64>().abs() / 1e9
    }
}

/// `ring` counter-clockwise.
fn turned(ring: &[P2]) -> Vec<P2> {
    let mut out = ring.to_vec();
    if geom::area(&out) < 0.0 {
        out.reverse();
    }
    out
}

/// The solid through `layers`, rings of as many points each, counter-clockwise seen from past the last; `caps`, the triangles of
/// one that close its ends, unless it is `closed` on itself.
fn lofted(layers: &[Vec<P3>], caps: &[[usize; 3]], closed: bool) -> Vec<Tri> {
    let n = layers.len();
    let mut out = Vec::new();
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (r, s) = (&layers[i], &layers[(i + 1) % n]);
        let m = r.len();
        for j in 0..m {
            let k = (j + 1) % m;
            // Split the shorter way across, for a side that isn't flat.
            if len(sub(s[k], r[j])) <= len(sub(s[j], r[k])) {
                out.push([r[j], r[k], s[k]]);
                out.push([r[j], s[k], s[j]]);
            } else {
                out.push([r[j], r[k], s[j]]);
                out.push([r[k], s[k], s[j]]);
            }
        }
    }
    if !closed && let (Some(first), Some(last)) = (layers.first(), layers.last()) {
        for [a, b, c] in caps.iter().copied() {
            out.push([first[a], first[c], first[b]]);
            out.push([last[a], last[b], last[c]]);
        }
    }
    out
}

type Rings = (Vec<Vec<P3>>, Vec<[usize; 3]>, bool);

/// `ring` at each point of `path`, across the way it goes there and mitred at its corners, carried along without a twist; with the
/// triangles of its ends, and whether it closes.
fn along(path: &[P3], closed: bool, ring: &[P2]) -> Result<Rings, String> {
    let mut pts: Vec<P3> = Vec::with_capacity(path.len());
    for p in path {
        if pts.last().is_none_or(|q| len(sub(*p, *q)) > 0.5) {
            pts.push(*p);
        }
    }
    if closed && pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(a, b)| len(sub(*a, *b)) < 0.5) {
        pts.pop();
    }
    let n = pts.len();
    let closed = closed && n > 2;
    let ways: Vec<P3> = (0..if closed { n } else { n.saturating_sub(1) }).filter_map(|i| unit(sub(pts[(i + 1) % n], pts[i]))).collect();
    let first = ways.first().copied().ok_or("the path has no length")?;
    let right = unit(cross(first, [0.0, 0.0, 1.0])).unwrap_or([1.0, 0.0, 0.0]);
    let mut frames = vec![(right, cross(right, first))];
    for w in ways.windows(2) {
        let (u, v) = frames.last().copied().unwrap_or((right, [0.0, 0.0, 1.0]));
        // Turned as the way turns, about what is square to both.
        let (axis, c) = (cross(w[0], w[1]), dot(w[0], w[1]));
        let turn = |x: P3| add(add(mul(x, c), cross(axis, x)), mul(axis, dot(axis, x) / (1.0 + c).max(1e-6)));
        frames.push((turn(u), turn(v)));
    }
    let mut rings = Vec::with_capacity(n);
    for (i, at) in pts.iter().enumerate() {
        let after = ways.get(i).copied();
        let before = if i > 0 { ways.get(i - 1).copied() } else { closed.then(|| ways.last().copied()).flatten() };
        let way = before.or(after).unwrap_or(first);
        let (u, v) = frames.get(if i > 0 { i - 1 } else { 0 }).copied().unwrap_or((right, [0.0, 0.0, 1.0]));
        let square = unit(add(before.unwrap_or(way), after.unwrap_or(way))).unwrap_or(way);
        // The first of a closed one is drawn from its own segment's side, square to the corner it closes at.
        let way = if i == 0 { after.unwrap_or(way) } else { way };
        rings.push(
            ring.iter()
                .map(|q| {
                    let off = add(mul(u, q.0), mul(v, q.1));
                    let t = -dot(off, square) / dot(way, square).max(0.1);
                    add(*at, add(off, mul(way, t)))
                })
                .collect(),
        );
    }
    Ok((rings, geom::triangulate(ring), closed))
}

/// Element `id`'s triangles, or why it has none to lay anything on.
pub(super) fn triangles(m: &Model, id: Id) -> Result<Vec<Tri>, String> {
    let tris: Vec<Tri> = view3d::element_triangles(m, id).into_iter().map(|(t, _)| t).collect();
    if tris.is_empty() {
        return Err(format!("{id} has no faces in 3D"));
    }
    if tris.len() > MOST_TRIS {
        return Err(format!("{id} has {} triangles, more than the {MOST_TRIS} this takes", tris.len()));
    }
    Ok(tris)
}

fn normal(t: &Tri) -> Option<P3> {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// A flat face: the loops round it (its outline counter-clockwise seen from outside, its holes the other way), the way out of it,
/// and its triangles.
pub struct Face {
    pub loops: Vec<Vec<P3>>,
    pub out: P3,
    pub tris: Vec<Tri>,
}

/// The flat faces of element `id` that `which` takes.
pub fn faces(m: &Model, id: Id, which: Faces) -> Result<Vec<Face>, String> {
    let wall = which == Faces::Exterior && m.wall(id).is_some();
    flat_faces(m, id, |t, n| match which {
        Faces::Exterior if wall => super::fixings::on_wall(m, id, t, n, true),
        Faces::Sides | Faces::Exterior => n[2].abs() < 0.7072,
        Faces::Top => n[2] >= 0.707,
        Faces::All => n[2] > -0.707,
    })
}

/// The flat faces of element `id` of the triangles `takes` takes, by each and the way it looks.
pub fn flat_faces(m: &Model, id: Id, takes: impl Fn(&Tri, P3) -> bool) -> Result<Vec<Face>, String> {
    let mut groups: Vec<(P3, f64, Vec<Tri>)> = Vec::new();
    // By a coarse cell of its normal, so each is measured against few others.
    let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    for t in triangles(m, id)? {
        let Some(n) = normal(&t) else { continue };
        if !takes(&t, n) {
            continue;
        }
        let d = dot(n, t[0]);
        let cell = n.map(|v| (v * 50.0).round() as i64);
        let near = (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [cell[0] + x, cell[1] + y, cell[2] + z])));
        let found = near
            .filter_map(|c| cells.get(&c))
            .flatten()
            .copied()
            .find(|i| groups.get(*i).is_some_and(|(o, e, _)| dot(*o, n) > 1.0 - 1e-6 && (e - d).abs() < 1.0));
        match found {
            Some(i) => groups[i].2.push(t),
            None => {
                cells.entry(cell).or_default().push(groups.len());
                groups.push((n, d, vec![t]));
            }
        }
    }
    Ok(groups.into_iter().map(|(out, _, tris)| Face { loops: border(&tris), out, tris }).filter(|f| !f.loops.is_empty()).collect())
}

pub(super) fn key(p: P3) -> [i64; 3] {
    p.map(|v| (v * 10.0).round() as i64)
}

/// The loops round `tris`: their edges that no other of them runs back along, end to end.
fn border(tris: &[Tri]) -> Vec<Vec<P3>> {
    let mut left: BTreeMap<([i64; 3], [i64; 3]), (P3, P3)> = BTreeMap::new();
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ka, kb) = (key(a), key(b));
            if ka != kb && left.remove(&(kb, ka)).is_none() {
                left.insert((ka, kb), (a, b));
            }
        }
    }
    let mut out = Vec::new();
    while let Some((&(start, _), _)) = left.first_key_value() {
        let (mut ring, mut at) = (Vec::new(), start);
        while let Some(k) = left.range((at, [i64::MIN; 3])..=(at, [i64::MAX; 3])).next().map(|(k, _)| *k) {
            let Some((a, _)) = left.remove(&k) else { break };
            ring.push(a);
            at = k.1;
            if at == start {
                break;
            }
        }
        if ring.len() > 2 {
            // Its corners alone.
            let n = ring.len();
            let straight = |i: usize| {
                let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                unit(sub(b, a)).zip(unit(sub(c, b))).is_some_and(|(p, q)| dot(p, q) > 1.0 - 1e-9)
            };
            let kept: Vec<P3> = (0..n).filter(|i| !straight(*i)).map(|i| ring[i]).collect();
            if kept.len() > 2 {
                out.push(kept);
            }
        }
    }
    out
}

pub(super) type EdgeKey = [[i64; 3]; 2];

/// The edge from `a` to `b`, either way along it, as [`super::bars`] tells edges apart.
pub(super) fn edge_key(a: P3, b: P3) -> EdgeKey {
    let of = |p: P3| p.map(|v| (v / 2.0).round() as i64);
    let (a, b) = (of(a), of(b));
    if a <= b { [a, b] } else { [b, a] }
}

/// The cosine two facets of one curved surface meet within, 25 degrees.
const SMOOTH: f64 = 0.906;

/// `faces` with the pairs of triangles a twisted side was folded into made one again, not quite flat.
pub fn unfolded(faces: Vec<Face>) -> Vec<Face> {
    let edge = |f: &Face, i: usize| (f.loops[0][i], f.loops[0][(i + 1) % 3]);
    let alone = |f: &Face| f.loops.len() == 1 && f.loops[0].len() == 3;
    let mut by: BTreeMap<EdgeKey, Vec<usize>> = BTreeMap::new();
    for (i, f) in faces.iter().enumerate().filter(|(_, f)| alone(f)) {
        // Its longest side alone, which such a fold is of one of the two at least.
        for (a, b) in (0..3).map(|k| edge(f, k)) {
            by.entry(edge_key(a, b)).or_default().push(i);
        }
    }
    let longest = |f: &Face| (0..3).map(|k| edge(f, k)).map(|(a, b)| len(sub(b, a))).fold(0.0, f64::max);
    let mut mate: HashMap<usize, usize> = HashMap::new();
    for (i, f) in faces.iter().enumerate().filter(|(_, f)| alone(f)) {
        if mate.contains_key(&i) {
            continue;
        }
        let most = longest(f);
        let found = (0..3).map(|k| edge(f, k)).filter(|(a, b)| len(sub(*b, *a)) > most * 0.999).find_map(|(a, b)| {
            let other = by.get(&edge_key(a, b))?.iter().copied().find(|j| *j != i && !mate.contains_key(j))?;
            let g = &faces[other];
            // A side that leans would fold level; one is never folded along a level line.
            let level = (a[2] - b[2]).abs() < 1.0 && f.out[2].abs() < 0.99;
            (dot(f.out, g.out) > SMOOTH && !level).then_some(other)
        });
        if let Some(j) = found {
            mate.insert(i, j);
            mate.insert(j, i);
        }
    }
    let mut out = Vec::with_capacity(faces.len());
    let mut kept: Vec<Option<Face>> = faces.into_iter().map(Some).collect();
    for i in 0..kept.len() {
        let Some(mut f) = kept[i].take() else { continue };
        if let Some(g) = mate.get(&i).and_then(|j| kept[*j].take()) {
            let tris: Vec<Tri> = f.tris.iter().chain(&g.tris).copied().collect();
            let loops = border(&tris);
            if loops.len() == 1
                && let Some(way) = unit(add(f.out, g.out))
            {
                f = Face { loops, out: way, tris };
            } else {
                out.push(g);
            }
        }
        out.push(f);
    }
    out
}

/// What is one curved surface among faces: the edges between its facets that carry no mullion, and for each face how low and
/// how high the surface it is a facet of goes.
#[derive(Default)]
pub struct Smooth {
    pub bare: BTreeSet<EdgeKey>,
    pub foot: Vec<Option<[f64; 2]>>,
    /// The widest facet of the surface each face is a facet of.
    wide: Vec<f64>,
}

/// The way along a facet's level edges, longest: how wide it is.
fn level_edges(r: &[P3]) -> Vec<(P3, P3)> {
    let edges = (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()]));
    edges.filter(|(a, b)| (a[2] - b[2]).abs() < 0.02 * len(sub(*b, *a))).collect()
}

impl Smooth {
    /// The uprights within facet `i`, `ring` round it, about `across` apart where the surface is widest.
    pub fn uprights(&self, i: usize, ring: &[P3], across: f64) -> Vec<[P3; 2]> {
        let n = (self.wide.get(i).copied().unwrap_or(0.0) / across).round();
        let level = level_edges(ring);
        let &[(a, b), (c, d)] = level.as_slice() else { return Vec::new() };
        if ring.len() != 4 || n < 2.0 || n > 1000.0 {
            return Vec::new();
        }
        let part = |p: P3, q: P3, t: f64| add(p, mul(sub(q, p), t));
        (1..n as usize).map(|k| k as f64 / n).map(|t| [part(a, b, t), part(d, c, t)]).collect()
    }

    /// Of `faces`, an upright each `across` round a curve, on the facets' edges nearest.
    pub fn of(faces: &[(Vec<Vec<P3>>, P3)], across: f64) -> Smooth {
        let mut edges: BTreeMap<EdgeKey, (P3, P3, Vec<usize>)> = BTreeMap::new();
        for (i, r) in faces.iter().enumerate().flat_map(|(i, (rings, _))| rings.iter().map(move |r| (i, r))) {
            for (a, b) in (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()])) {
                edges.entry(edge_key(a, b)).or_insert_with(|| (a, b, Vec::new())).2.push(i);
            }
        }
        edges.retain(|_, (_, _, of)| match of[..] {
            [i, j] => i != j && dot(faces[i].1, faces[j].1) > SMOOTH,
            _ => false,
        });
        // The facets that go together, and the foot of each lot.
        let mut lot: Vec<usize> = (0..faces.len()).collect();
        fn root(lot: &mut [usize], mut i: usize) -> usize {
            while lot[i] != i {
                lot[i] = lot[lot[i]];
                i = lot[i];
            }
            i
        }
        for (_, _, of) in edges.values() {
            let (a, b) = (root(&mut lot, of[0]), root(&mut lot, of[1]));
            lot[a.max(b)] = a.min(b);
        }
        let roots: Vec<usize> = (0..faces.len()).map(|i| root(&mut lot, i)).collect();
        let mut foot: HashMap<usize, ([f64; 2], usize)> = HashMap::new();
        for (i, (rings, _)) in faces.iter().enumerate() {
            let e = foot.entry(roots[i]).or_insert(([f64::INFINITY, f64::NEG_INFINITY], 0));
            let span = rings.iter().flatten().fold(e.0, |[lo, hi], p| [lo.min(p[2]), hi.max(p[2])]);
            *e = (span, e.1 + 1);
        }
        let mut widest: HashMap<usize, f64> = HashMap::new();
        for (i, (rings, _)) in faces.iter().enumerate() {
            let w = rings.iter().flat_map(|r| level_edges(r)).map(|(a, b)| len(sub(b, a))).fold(0.0, f64::max);
            let e = widest.entry(roots[i]).or_insert(0.0);
            *e = e.max(w);
        }
        let wide = roots.iter().map(|r| widest.get(r).copied().unwrap_or(0.0)).collect();
        let foot = roots.iter().map(|r| foot.get(r).filter(|(z, n)| *n > 1 && z[0].is_finite()).map(|(z, _)| *z)).collect();
        // Level edges carry none: the surface's level bars go at their own heights.
        let level = |a: P3, b: P3| (a[2] - b[2]).abs() < 0.02 * len(sub(b, a));
        let uprights: BTreeMap<EdgeKey, (P3, P3, [usize; 2])> =
            edges.iter().filter(|(_, (a, b, _))| !level(*a, *b)).map(|(k, (a, b, of))| (*k, (*a, *b, [of[0], of[1]]))).collect();
        let mut keep: BTreeSet<EdgeKey> = BTreeSet::new();
        if across > 0.0 {
            let mut of: BTreeMap<usize, Vec<EdgeKey>> = BTreeMap::new();
            for (k, (.., pair)) in &uprights {
                pair.iter().for_each(|i| of.entry(*i).or_default().push(*k));
            }
            // Round each band of facets, one upright edge to the next.
            let mid = |k: &EdgeKey| uprights.get(k).map(|(a, b, _)| mul(add(*a, *b), 0.5));
            let apart = |a: &EdgeKey, b: &EdgeKey| mid(a).zip(mid(b)).map_or(0.0, |(p, q)| len(sub(q, p)));
            let mut seen: BTreeSet<EdgeKey> = BTreeSet::new();
            let mut bands: Vec<(f64, bool, Vec<EdgeKey>)> = Vec::new();
            // From the ends of those that have some first, then those that go round.
            let ends: Vec<EdgeKey> = uprights.iter().filter(|(_, (.., p))| p.iter().any(|i| of[i].len() == 1)).map(|(k, _)| *k).collect();
            for start in ends.iter().chain(uprights.keys()) {
                if !seen.insert(*start) {
                    continue;
                }
                let mut band = vec![*start];
                let mut at = *start;
                loop {
                    let next = uprights[&at].2.iter().flat_map(|i| &of[i]).find(|k| !seen.contains(*k)).copied();
                    let Some(next) = next else { break };
                    seen.insert(next);
                    band.push(next);
                    at = next;
                }
                let round = !uprights[start].2.iter().any(|i| of[i].len() == 1);
                let far = band.windows(2).map(|w| apart(&w[0], &w[1])).sum::<f64>();
                bands.push((far, round, band));
            }
            bands.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut joints: BTreeSet<[i64; 3]> = BTreeSet::new();
            let mut taken: BTreeSet<usize> = BTreeSet::new();
            for (far, round, band) in &bands {
                // The longest band of a surface says where; the ones over and under it go on from there.
                let lot = uprights.get(&band[0]).map(|(.., p)| roots[p[0]]).unwrap_or_default();
                if !taken.insert(lot) {
                    continue;
                }
                // The facets past the first and the last edges, half of them each side.
                let facet = far / (band.len().max(2) - 1) as f64;
                let whole = if *round { far + facet } else { far + 2.0 * facet };
                let count = (whole / across).round().max(1.0);
                let step = whole / count;
                let mut gone = if *round { 0.0 } else { facet };
                let mut next = if *round { 0.0 } else { step };
                for (i, k) in band.iter().enumerate() {
                    if i > 0 {
                        gone += apart(&band[i - 1], k);
                    }
                    if gone + facet / 2.0 > next && (*round || next < whole - step / 2.0) {
                        keep.insert(*k);
                        joints.extend(*k);
                        while gone + facet / 2.0 > next {
                            next += step;
                        }
                    }
                }
            }
            loop {
                let more: Vec<EdgeKey> =
                    uprights.keys().filter(|k| !keep.contains(*k) && k.iter().any(|p| joints.contains(p))).copied().collect();
                if more.is_empty() {
                    break;
                }
                for k in more {
                    joints.extend(k);
                    keep.insert(k);
                }
            }
        }
        let bare = edges.keys().filter(|k| !keep.contains(*k)).copied().collect();
        Smooth { bare, foot, wide }
    }
}

/// The panes of `faces`, `thick` mm each, half to each side of a plane `off` mm out from its face; `o` taken off.
pub fn panes(faces: &[Face], thick: f64, off: f64, o: P3) -> Vec<Tri> {
    let mut out = Vec::new();
    for f in faces {
        let lift = |p: P3, by: f64| add(sub(p, o), mul(f.out, by));
        let (hi, lo) = (off + thick / 2.0, off - thick / 2.0);
        for [a, b, c] in &f.tris {
            out.push([lift(*a, hi), lift(*b, hi), lift(*c, hi)]);
            out.push([lift(*a, lo), lift(*c, lo), lift(*b, lo)]);
        }
        for r in &f.loops {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                out.push([lift(a, lo), lift(b, lo), lift(b, hi)]);
                out.push([lift(a, lo), lift(b, hi), lift(a, hi)]);
            }
        }
    }
    out
}

/// The frame a region of `side` of wall `id` is drawn in: where [0, 0] is, the way along, and the way out.
pub fn wall_frame(m: &Model, id: Id, side: Side) -> Result<(P3, P3, P3), String> {
    let w = m.wall(id).ok_or("it is on a wall's face, and the wall is gone")?;
    if w.arc != 0.0 || w.slant != 0.0 {
        return Err("a region is on the face of a straight, upright wall".into());
    }
    let (ext, int) = walls::faces(m, w);
    let u = (w.end - w.start).unit();
    let left = u.perp();
    let off = if side == Side::Exterior { ext } else { int };
    let (p, n) = (w.start + left * off, if side == Side::Exterior { left } else { left * -1.0 });
    Ok(([p.0, p.1, m.own_base(w)], [u.0, u.1, 0.0], [n.0, n.1, 0.0]))
}

/// Region `ring` of host `id`'s `side`, `thick` mm out from it: its triangles in the model's axes. On a `Top` its ring is in plan,
/// and it lies on whatever of the host is highest there, however that slopes.
pub fn patch(m: &Model, id: Id, side: Side, ring: &[P2], thick: f64) -> Result<Vec<Tri>, String> {
    let (o, u, v, n) = match side {
        Side::Top => ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        _ => {
            let (o, u, n) = wall_frame(m, id, side)?;
            (o, u, [0.0, 0.0, 1.0], n)
        }
    };
    let local = |p: P3| {
        let d = sub(p, o);
        [dot(d, u), dot(d, v), dot(d, n)]
    };
    let back = |p: P3| add(o, add(add(mul(u, p[0]), mul(v, p[1])), mul(n, p[2])));
    let mut face: Vec<Tri> = Vec::new();
    for t in triangles(m, id)? {
        let Some(w) = normal(&t) else { continue };
        let q = t.map(local);
        let on = match side {
            Side::Top => w[2] > 0.05,
            _ => dot(w, n) > 0.999 && q.iter().all(|p| p[2].abs() < 1.0),
        };
        if on {
            // Counter-clockwise in its frame: a wall's frame is turned over where its way along, up and out don't run round.
            let flat = P2(q[1][0] - q[0][0], q[1][1] - q[0][1]).cross(P2(q[2][0] - q[0][0], q[2][1] - q[0][1]));
            face.push(if flat < 0.0 { [q[0], q[2], q[1]] } else { q });
        }
    }
    if side == Side::Top && !matches!(m.elements.get(id), Some(Element::Toposolid(_))) {
        // Only what nothing else of it is over: a roof's upper slope, not the one it covers.
        let all = face.clone();
        face.retain(|t| {
            let c = mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
            !all.iter().any(|o| height_at(o, P2(c[0], c[1])).is_some_and(|z| z > c[2] + 1.0))
        });
    }
    let ring = turned(ring);
    let parts: Vec<[P2; 3]> = geom::triangulate(&ring).into_iter().map(|t| t.map(|i| ring[i])).collect();
    let boxed = |ps: &[P2]| geom::ring_box(ps, 0.0);
    let reach = boxed(&ring);
    let mut top: Vec<Tri> = Vec::new();
    for t in &face {
        let flat = t.map(|p| P2(p[0], p[1]));
        let b = boxed(&flat);
        if b[0] > reach[2] || b[2] < reach[0] || b[1] > reach[3] || b[3] < reach[1] {
            continue;
        }
        for part in &parts {
            let mut piece = flat.to_vec();
            for (a, c) in geom::ring_edges(part) {
                piece = geom::clip(&piece, |q| (c - a).unit().cross(q - a));
                if piece.len() < 3 {
                    break;
                }
            }
            if piece.len() < 3 || geom::area(&piece).abs() < 1.0 {
                continue;
            }
            let lifted: Vec<P3> = piece.iter().map(|q| [q.0, q.1, plane_at(t, *q)]).collect();
            top.extend((1..lifted.len() - 1).map(|i| [lifted[0], lifted[i], lifted[i + 1]]));
        }
        if top.len() > MOST_TRIS {
            return Err(format!("the region would take more than {MOST_TRIS} triangles: make it smaller"));
        }
    }
    if top.is_empty() {
        return Err("the region is off the face it is on".into());
    }
    // Snapped, so pieces that meet share their corners.
    let snap = |p: P3| p.map(|x| (x * 10.0).round() / 10.0);
    let top: Vec<Tri> = top.into_iter().map(|t| t.map(snap)).filter(|[a, b, c]| a != b && b != c && a != c).collect();
    let lift = |p: P3, by: f64| back([p[0], p[1], p[2] + by]);
    // Whether the frame runs round the way the model's axes do: a wall's exterior one runs the other way.
    let turn = dot(cross(u, v), n) < 0.0;
    let mut out = Vec::new();
    let mut push = |t: Tri| out.push(if turn { [t[0], t[2], t[1]] } else { t });
    for [a, b, c] in &top {
        push([lift(*a, thick), lift(*b, thick), lift(*c, thick)]);
        push([lift(*a, 0.0), lift(*c, 0.0), lift(*b, 0.0)]);
    }
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), (P3, P3)> = BTreeMap::new();
    for t in &top {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if edges.remove(&(key(b), key(a))).is_none() {
                edges.insert((key(a), key(b)), (a, b));
            }
        }
    }
    for (a, b) in edges.into_values() {
        push([lift(a, 0.0), lift(b, 0.0), lift(b, thick)]);
        push([lift(a, 0.0), lift(b, thick), lift(a, thick)]);
    }
    Ok(out)
}

/// The height of the plane of `t` at `q`.
fn plane_at(t: &Tri, q: P2) -> f64 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    if n[2].abs() < 1e-9 { t[0][2] } else { t[0][2] - (n[0] * (q.0 - t[0][0]) + n[1] * (q.1 - t[0][1])) / n[2] }
}

/// The height of `t` at `q`, where it is over it.
fn height_at(t: &Tri, q: P2) -> Option<f64> {
    let p = t.map(|p| P2(p[0], p[1]));
    let inside = geom::ring_edges(&p).all(|(a, b)| (b - a).cross(q - a) >= -1e-6 * a.dist(b));
    inside.then(|| plane_at(t, q))
}

/// The solid through the wall `host` where wall `by` stands in it: what the hole for an embedded wall takes out.
pub fn embedded(m: &Model, host: Id, by: Id) -> Result<Vec<Tri>, String> {
    let (Some(h), Some(w)) = (m.wall(host), m.wall(by)) else { return Err("the wall it stands in is gone".into()) };
    let axis = walls::Axis::of(w);
    let l = axis.length();
    let deep = m.thickness(h) + m.thickness(w) + 100.0;
    let n = if axis.radius().is_some() { ((l / 200.0).ceil() as usize).clamp(8, 200) } else { 1 };
    let line: Vec<P2> = (0..=n).map(|i| axis.at(l * i as f64 / n as f64, 0.0)).collect();
    let ring: Vec<P2> = super::beside(&line, false, deep).into_iter().chain(super::beside(&line, false, -deep).into_iter().rev()).collect();
    let (lo, hi) = (m.own_base(w), m.own_top(w));
    let solid = Solid::Extrusion { ring, holes: Vec::new(), height: hi - lo };
    Ok(solid.tris()?.into_iter().map(|t| t.map(|p| [p[0], p[1], p[2] + lo])).collect())
}

/// What widens a column under what it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Head {
    /// A block of slab round its head: a drop panel.
    Drop,
    /// Its section spreading out to the slab.
    Capital,
}

/// A column's head `width` by `depth` mm at its top and `height` mm high, its top on the origin; a capital grows out of `section`.
pub fn head(kind: Head, section: &[P2], round: bool, [width, depth, height]: [f64; 3]) -> Vec<Tri> {
    match kind {
        Head::Drop => super::block([-width / 2.0, -depth / 2.0, -height], [width / 2.0, depth / 2.0, 0.0]),
        Head::Capital => {
            let (w, d) = section.iter().fold((1.0_f64, 1.0_f64), |(w, d), q| (w.max(q.0.abs() * 2.0), d.max(q.1.abs() * 2.0)));
            let ring = |w: f64, d: f64, z: f64| -> Vec<P3> {
                if round {
                    (0..32).map(|i| f64::from(i) / 32.0 * TAU).map(|a| [w / 2.0 * a.cos(), d / 2.0 * a.sin(), z]).collect()
                } else {
                    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| [x * w / 2.0, y * d / 2.0, z]).to_vec()
                }
            };
            let caps: Vec<[usize; 3]> = (1..if round { 31 } else { 3 }).map(|i| [0, i, i + 1]).collect();
            // A lip under the slab, as formwork leaves one.
            let lip = (height * 0.15).clamp(10.0, 100.0).min(height / 2.0);
            lofted(&[ring(w, d, -height), ring(width, depth, -lip), ring(width, depth, 0.0)], &caps, false)
        }
    }
}

/// Whether point `p` is in ring `r`, for picking.
pub fn holds(r: &[P2], p: P2) -> bool {
    geom::contains(r, p)
}
