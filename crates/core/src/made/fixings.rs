//! What is fixed to other elements in many small parts: the panels of an open-jointed cladding or a point-fixed glazing with its
//! spiders, the welded mesh in a slab or a wall, and the bolted joint at a steel beam's end. Each is triangles; [`super::Made`] says
//! what each is made of and places it.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::forms::{EdgeKey, Face, Side, Smooth, edge_key, flat_faces, triangles};
use super::{Bar, P3, Tri, add, block, cross, dot, len, mul, sub, tube, unit};
use crate::geom::P2;
use crate::model::{Element, Id, Model, RunType};
use crate::walls;

/// The most panels a cladding is made of, and wires a mesh is.
const MOST_PANELS: usize = 20_000;
const MOST_WIRES: usize = 6000;

/// How a cladding is parted: its panels at most `across` by `up` mm, `joint` between them, `thick`, their middle `off` from the
/// faces, and each other row moved on by `stagger` of a panel.
pub struct Clad {
    pub across: f64,
    pub up: f64,
    pub joint: f64,
    pub thick: f64,
    pub off: f64,
    pub stagger: f64,
    pub lay: super::Lay,
}

/// A cladding as made: its panels' triangles and its spiders', how many panels and how much of them, m².
pub struct Clothed {
    pub panels: Vec<Tri>,
    pub spiders: Vec<Tri>,
    pub count: usize,
    pub area: f64,
}

/// A corner of a panel on its face: where in the face's axes, and how far it moves for each mm the panel stands off, to meet the next
/// face's at a corner.
type Corner = (P2, P2);

/// The part of convex `poly` on the side of a line where `at` is not negative.
fn half(poly: &[Corner], at: impl Fn(P2) -> f64) -> Vec<Corner> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (da, db) = (at(a.0), at(b.0));
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            let t = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

/// The lines parting `lo` to `hi`: the first, and how far apart they are; none for a `step` of 0.
fn index(v: f64, first: f64, step: f64) -> i64 {
    if step > 0.0 { ((v - first) / step).floor() as i64 } else { 0 }
}

/// `faces` clad in panels as `c` says, a spider behind each crossing of their joints if `spiders`; `o` taken off.
pub fn cladding(faces: &[Face], c: &Clad, spiders: bool, o: P3) -> Result<Clothed, String> {
    let laid: Vec<(Vec<Vec<P3>>, P3)> = faces.iter().map(|f| (f.loops.clone(), f.out)).collect();
    let smooth = Smooth::of(&laid, c.across);
    let mut shared: BTreeMap<EdgeKey, Vec<P3>> = BTreeMap::new();
    for f in faces {
        for r in &f.loops {
            for i in 0..r.len() {
                shared.entry(edge_key(r[i], r[(i + 1) % r.len()])).or_default().push(f.out);
            }
        }
    }
    let mut out = Clothed { panels: Vec::new(), spiders: Vec::new(), count: 0, area: 0.0 };
    for (i, f) in faces.iter().enumerate() {
        let Some(ring) = f.loops.first() else { continue };
        let n = f.out;
        let longest = (0..ring.len())
            .map(|k| sub(ring[(k + 1) % ring.len()], ring[k]))
            .max_by(|a, b| len(*a).total_cmp(&len(*b)))
            .unwrap_or([1.0, 0.0, 0.0]);
        let Some(x) = (if n[2].abs() > 1.0 - 1e-9 { unit(longest) } else { unit(cross([0.0, 0.0, 1.0], n)) }) else { continue };
        if !c.lay.plain() && smooth.foot.get(i).copied().flatten().is_some() {
            return Err(super::CURVED.into());
        }
        let (x, y) = c.lay.turn(x, cross(n, x));
        let far = dot(ring[0], n);
        let uv = |p: P3| P2(dot(p, x), dot(p, y));
        let back = |p: P2, h: f64| sub(add(add(mul(x, p.0), mul(y, p.1)), mul(n, far + h)), o);
        // Where its edges meet other faces: how far a corner moves, and the lines its panels stop at.
        let mut moves: HashMap<[i64; 3], P2> = HashMap::new();
        let mut stops: Vec<(P2, f64)> = Vec::new();
        for r in &f.loops {
            let k = r.len();
            let edge = |i: usize| {
                let (a, b) = (r[i % k], r[(i + 1) % k]);
                let m = (uv(b) - uv(a)).unit().perp() * -1.0;
                let key = edge_key(a, b);
                let other = shared.get(&key).and_then(|ns| ns.iter().find(|q| dot(**q, n) < 1.0 - 1e-9));
                (m, other.copied(), key)
            };
            for (i, corner) in r.iter().enumerate() {
                let (m, other, key) = edge(i);
                if let Some(q) = other
                    && !smooth.bare.contains(&key)
                    && c.joint > 0.0
                    && dot(q, add(mul(x, m.0), mul(y, m.1))).abs() > 1e-6
                {
                    // Where all of the face is to one side of the edge, its panels stop half a joint short of the next face's.
                    let d = m.dot(uv(*corner));
                    if f.loops.iter().flatten().all(|p| m.dot(uv(*p)) < d + 1.0) {
                        stops.push((m, d - c.joint / 2.0));
                    }
                }
                let by = |(m, other, _): (P2, Option<P3>, EdgeKey)| {
                    let e = other.map_or(0.0, |q| dot(q, add(mul(x, m.0), mul(y, m.1))) / (1.0 + dot(q, n)).max(0.2));
                    (m, e.clamp(-3.0, 3.0))
                };
                let ((ma, ea), (mb, eb)) = (by(edge(i + k - 1)), by((m, other, key)));
                let det = ma.cross(mb);
                let s = if det.abs() < 0.05 {
                    (ma * ea + mb * eb) * 0.5
                } else {
                    P2((ea * mb.1 - eb * ma.1) / det, (ma.0 * eb - mb.0 * ea) / det)
                };
                moves.insert(super::forms::key(*corner), s);
            }
        }
        let same = |g: &&Face| {
            dot(g.out, n) > 1.0 - 1e-9 && g.loops.first().and_then(|r| r.first()).is_some_and(|q| (dot(*q, n) - far).abs() < 2.0)
        };
        let (mut lo, mut hi) = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for q in faces.iter().filter(same).flat_map(|g| g.loops.iter().flatten()).map(|q| uv(*q)) {
            (lo, hi) = (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1)));
        }
        let foot = smooth.foot.get(i).copied().flatten().filter(|_| y[2] > 0.1);
        let (first_u, step_u) = match foot {
            // A curve's facet is one panel wide, or an even part of it.
            Some(_) if c.across > 0.0 => (lo.0, (hi.0 - lo.0) / ((hi.0 - lo.0) / c.across).round().max(1.0)),
            _ if c.across > 0.0 => ((lo.0 + hi.0) / 2.0 - ((hi.0 - lo.0) / 2.0 / c.across).floor() * c.across, c.across),
            _ => (0.0, 0.0),
        };
        let (first_v, step_v) = match foot {
            Some([z, _]) if c.up > 0.0 => ((z - ring[0][2]) / y[2] + uv(ring[0]).1, c.up / y[2]),
            _ => (lo.1, c.up),
        };
        let shift = |row: i64| if foot.is_none() && row.rem_euclid(2) == 1 { c.stagger * step_u } else { 0.0 };
        let gap = c.joint / 2.0;
        let mut cells: BTreeMap<(i64, i64), Vec<Vec<Corner>>> = BTreeMap::new();
        for t in &f.tris {
            let whole: Vec<Corner> =
                t.iter().map(|p| (uv(*p), moves.get(&super::forms::key(*p)).copied().unwrap_or(P2(0.0, 0.0)))).collect();
            let whole = stops.iter().fold(whole, |w, (m, d)| half(&w, |q| d - m.dot(q)));
            if whole.len() < 3 {
                continue;
            }
            let span = |f: fn(P2) -> f64| whole.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(f(q.0)), b.max(f(q.0))));
            let ((u0, u1), (v0, v1)) = (span(|q| q.0), span(|q| q.1));
            for row in index(v0, first_v, step_v)..=index(v1, first_v, step_v) {
                let mut band = whole.clone();
                if step_v > 0.0 {
                    let at = first_v + row as f64 * step_v;
                    band = half(&band, |q| q.1 - at - if at > lo.1 + 1.0 { gap } else { 0.0 });
                    let top = at + step_v;
                    band = half(&band, |q| top - if top < hi.1 - 1.0 { gap } else { 0.0 } - q.1);
                }
                if band.len() < 3 {
                    continue;
                }
                let first = first_u + shift(row);
                for col in index(u0, first, step_u)..=index(u1, first, step_u) {
                    let mut cell = band.clone();
                    if step_u > 0.0 {
                        let at = first + col as f64 * step_u;
                        cell = half(&cell, |q| q.0 - at - if at > lo.0 + 1.0 { gap } else { 0.0 });
                        let end = at + step_u;
                        cell = half(&cell, |q| end - if end < hi.0 - 1.0 { gap } else { 0.0 } - q.0);
                    }
                    if cell.len() > 2 {
                        cells.entry((row, col)).or_default().push(cell);
                    }
                }
                if cells.len() + out.count > MOST_PANELS {
                    return Err(format!("that is more than {MOST_PANELS} panels: make them bigger"));
                }
            }
        }
        let (h0, h1) = (c.off - c.thick / 2.0, c.off + c.thick / 2.0);
        for polys in cells.values() {
            let area: f64 =
                polys.iter().map(|p| (1..p.len() - 1).map(|k| (p[k].0 - p[0].0).cross(p[k + 1].0 - p[0].0)).sum::<f64>() / 2.0).sum();
            if area < 100.0 {
                continue;
            }
            out.count += 1;
            out.area += area / 1e6;
            let at = |q: Corner, h: f64| back(q.0 + q.1 * h, h);
            let mut sides: HashMap<([i64; 2], [i64; 2]), (Corner, Corner)> = HashMap::new();
            let k = |q: P2| [(q.0 * 50.0).round() as i64, (q.1 * 50.0).round() as i64];
            for p in polys {
                for i in 1..p.len() - 1 {
                    let (a, b, d) = (p[0], p[i], p[i + 1]);
                    out.panels.push([at(a, h1), at(b, h1), at(d, h1)]);
                    out.panels.push([at(a, h0), at(d, h0), at(b, h0)]);
                }
                for i in 0..p.len() {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    let (ka, kb) = (k(a.0), k(b.0));
                    if ka != kb && sides.remove(&(kb, ka)).is_none() {
                        sides.insert((ka, kb), (a, b));
                    }
                }
            }
            let mut left: Vec<_> = sides.into_iter().collect();
            left.sort_by_key(|(k, _)| *k);
            for (_, (a, b)) in left {
                out.panels.push([at(a, h0), at(b, h0), at(b, h1)]);
                out.panels.push([at(a, h0), at(b, h1), at(a, h1)]);
            }
        }
        if spiders && step_u > 0.0 && step_v > 0.0 {
            let on = |q: P2| {
                f.tris.iter().any(|t| {
                    let [a, b, d] = t.map(uv);
                    (b - a).cross(q - a) >= 0.0 && (d - b).cross(q - b) >= 0.0 && (a - d).cross(q - d) >= 0.0
                })
            };
            for row in index(lo.1, first_v, step_v) + 1..=index(hi.1 - 1.0, first_v, step_v) {
                for col in index(lo.0, first_u, step_u)..=index(hi.0 - 1.0, first_u, step_u) {
                    let q = P2(first_u + col as f64 * step_u, first_v + row as f64 * step_v);
                    if q.0 < lo.0 + 1.0 || q.1 < lo.1 + 1.0 || !on(q) {
                        continue;
                    }
                    if out.spiders.len() > MOST_PANELS * 10 {
                        return Err("that is too many spiders: make the panels bigger".into());
                    }
                    spider(&mut out.spiders, &back, q, n, [h0, h1]);
                }
            }
        }
    }
    if out.panels.is_empty() {
        return Err("there is no face there for a cladding".into());
    }
    Ok(out)
}

/// A spider behind the crossing at `q`: a hub, four arms and the bolt through each pane, whose faces are at `h0` and `h1`.
fn spider(out: &mut Vec<Tri>, back: &dyn Fn(P2, f64) -> P3, q: P2, n: P3, [h0, h1]: [f64; 2]) {
    let (arm, deep) = (110.0, h0 - 50.0);
    out.extend(tube(&[back(q, deep - 45.0), back(q, deep + 15.0)], &[22.0, 22.0], 12));
    for (a, b) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        let end = q + P2(a, b) * (arm * std::f64::consts::FRAC_1_SQRT_2);
        out.extend(Bar { a: back(q, deep), b: back(end, deep), out: n }.solid([0.0; 3], 22.0, 18.0));
        out.extend(tube(&[back(end, deep - 12.0), back(end, h1 + 4.0)], &[9.0, 9.0], 10));
        out.extend(tube(&[back(end, h1), back(end, h1 + 5.0)], &[25.0, 25.0], 14));
    }
}

/// How a welded mesh is made: its wires' diameters and spacings one way and the other, how far in from the face, and the way the first
/// run, degrees from the face's level or its longest edge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mesh {
    pub wires: [f64; 2],
    pub spacing: [f64; 2],
    pub cover: f64,
    #[serde(default)]
    pub angle: f64,
}

/// The face of element `id` a mesh lies behind: a wall's exterior or interior, or a slab's `Top`, or under it for `bottom`.
pub fn mesh_faces(m: &Model, id: Id, side: Side, bottom: bool) -> Result<Vec<Face>, String> {
    flat_faces(m, id, |t, n| match side {
        Side::Top => {
            if bottom {
                n[2] < -0.7
            } else {
                n[2] > 0.7
            }
        }
        _ => on_wall(m, id, t, n, side == Side::Exterior),
    })
}

/// Whether triangle `t`, looking `n`, is of the `exterior` face of wall `id`, or of its interior one.
pub fn on_wall(m: &Model, id: Id, t: &Tri, n: P3, exterior: bool) -> bool {
    let Some(w) = m.wall(id) else { return false };
    let axis = walls::Axis::of(w);
    let c = mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
    let (s, off) = axis.project(P2(c[0], c[1]));
    let left = axis.tangent(s).perp();
    let looks = n[0] * left.0 + n[1] * left.1;
    let (ext, int) = walls::faces(m, w);
    let near = if exterior { (off - ext).abs() <= (off - int).abs() } else { (off - int).abs() <= (off - ext).abs() };
    near && if (ext >= int) == exterior { looks > 0.7 } else { looks < -0.7 }
}

/// The wires of mesh `k` behind `faces`: their middle lines, each with its diameter.
pub fn mesh(faces: &[Face], k: &Mesh) -> Result<Vec<(P3, P3, f64)>, String> {
    let mut out = Vec::new();
    for f in faces {
        let Some(ring) = f.loops.first() else { continue };
        let n = f.out;
        let longest = (0..ring.len())
            .map(|i| sub(ring[(i + 1) % ring.len()], ring[i]))
            .max_by(|a, b| len(*a).total_cmp(&len(*b)))
            .unwrap_or([1.0, 0.0, 0.0]);
        let Some(x) = (if n[2].abs() > 1.0 - 1e-9 { unit(longest) } else { unit(cross([0.0, 0.0, 1.0], n)) }) else { continue };
        let y = cross(n, x);
        let (sin, cos) = k.angle.to_radians().sin_cos();
        let (x, y) = (add(mul(x, cos), mul(y, sin)), add(mul(y, cos), mul(x, -sin)));
        let far = dot(ring[0], n);
        for way in 0..2 {
            // The first way's wires run along x, the second's along y, inside them.
            let (along, over) = if way == 0 { (x, y) } else { (y, x) };
            let d = k.wires[way];
            let deep = far - k.cover - if way == 0 { d / 2.0 } else { k.wires[0] + d / 2.0 };
            let edges: Vec<(P2, P2)> = f
                .loops
                .iter()
                .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
                .map(|(a, b)| (P2(dot(a, along), dot(a, over)), P2(dot(b, along), dot(b, over))))
                .collect();
            let (lo, hi) = edges.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), e| (l.min(e.0.1), h.max(e.0.1)));
            let first = lo + k.cover + d / 2.0;
            let count = ((hi - k.cover - d / 2.0 - first) / k.spacing[way] + 1e-6).floor();
            if !count.is_finite() || count >= MOST_WIRES as f64 {
                return Err(format!("that is more than {MOST_WIRES} wires: space them further apart"));
            }
            for i in 0..=count.max(-1.0) as i64 {
                let v = first + i as f64 * k.spacing[way];
                let mut cuts: Vec<f64> = edges
                    .iter()
                    .filter(|(a, b)| (a.1 > v) != (b.1 > v))
                    .map(|(a, b)| a.0 + (b.0 - a.0) * (v - a.1) / (b.1 - a.1))
                    .collect();
                cuts.sort_by(f64::total_cmp);
                for c in cuts.as_chunks::<2>().0 {
                    let (a, b) = (c[0] + k.cover, c[1] - k.cover);
                    if b - a > 20.0 {
                        let at = |u: f64| add(add(mul(along, u), mul(over, v)), mul(n, deep));
                        out.push((at(a), at(b), d));
                    }
                }
                if out.len() > MOST_WIRES {
                    return Err(format!("that is more than {MOST_WIRES} wires: space them further apart"));
                }
            }
        }
    }
    if out.is_empty() { Err("there is no room there for a mesh".into()) } else { Ok(out) }
}

/// A steel joint, as a beam's end is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joining {
    /// A plate welded across the beam's end, bolted to what it meets.
    EndPlate,
    /// A plate on what it meets, bolted to one side of the web.
    FinPlate,
    /// An angle on each side of the web.
    Cleats,
    /// An end plate that goes on under the beam, with a tapered haunch.
    Haunch,
    /// Plates on the web and the flanges over the joint with the next beam.
    Splice,
    /// A plate in the plane of a brace, which is bolted to it.
    Gusset,
}

/// By the names a command takes.
pub const JOININGS: [(&str, Joining); 6] = [
    ("end_plate", Joining::EndPlate),
    ("fin_plate", Joining::FinPlate),
    ("cleats", Joining::Cleats),
    ("haunch", Joining::Haunch),
    ("splice", Joining::Splice),
    ("gusset", Joining::Gusset),
];

/// A joint's sizes, mm; one of 0 is worked out from the beam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sizes {
    pub thickness: f64,
    #[serde(default)]
    pub length: f64,
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    /// How many rows of bolts, of what diameter.
    #[serde(default)]
    pub rows: usize,
    #[serde(default)]
    pub bolt: f64,
}

/// A bolt from `a` to `b` through plates, its head and its nut past them.
fn bolt(out: &mut Vec<Tri>, a: P3, b: P3, d: f64) {
    let Some(w) = unit(sub(b, a)) else { return };
    let (r, h) = (d * 0.9, d * 0.7);
    out.extend(tube(&[a, b], &[d / 2.0, d / 2.0], 8));
    out.extend(tube(&[sub(a, mul(w, h)), a], &[r, r], 6));
    out.extend(tube(&[b, add(b, mul(w, h))], &[r, r], 6));
}

/// `ring` in the beam's upright plane, [along it, up], `y0` to `y1` across it.
fn upright(ring: &[P2], y0: f64, y1: f64) -> Vec<Tri> {
    let n = ring.len();
    let at = |q: P2, y: f64| [q.0, y, q.1];
    let mut out = Vec::new();
    for i in 1..n.saturating_sub(1) {
        out.push([at(ring[0], y0), at(ring[i], y0), at(ring[i + 1], y0)]);
        out.push([at(ring[0], y1), at(ring[i + 1], y1), at(ring[i], y1)]);
    }
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        out.push([at(a, y0), at(b, y1), at(b, y0)]);
        out.push([at(a, y0), at(a, y1), at(b, y1)]);
    }
    out
}

/// Joint `kind` at a beam's end, in its axes: along it from what it meets, across it and up. `w` and `h` are the beam's.
pub fn joint(kind: Joining, s: &Sizes, t: Option<&RunType>, w: f64, h: f64) -> Vec<Tri> {
    let web = t.and_then(|t| t.profile.as_ref()).map(|p| p.web).filter(|v| *v > 0.0).unwrap_or(w);
    let or = |v: f64, usual: f64| if v > 0.0 { v } else { usual };
    let (t, d) = (s.thickness, s.bolt);
    let mut out = Vec::new();
    // The heights of its rows of bolts over `from` to `to`.
    let rows = |from: f64, to: f64| -> Vec<f64> {
        let (from, to) = (from + 1.8 * d, to - 1.8 * d);
        let most = ((to - from) / (3.0 * d.max(1.0)) + 1.0).floor().max(1.0) as usize;
        let n = if s.rows > 0 { s.rows } else { (((to - from) / 80.0).round() as usize + 1).clamp(2, 12) }.min(most);
        (0..n).map(|i| if n == 1 { (from + to) / 2.0 } else { from + (to - from) * i as f64 / (n - 1) as f64 }).collect()
    };
    let across = |out: &mut Vec<Tri>, x: f64, y0: f64, y1: f64, z: f64| {
        if d > 0.0 {
            bolt(out, [x, y0, z], [x, y1, z], d);
        }
    };
    // A plate across the beam's end from `low` to `high`, bolted on both sides of the web.
    let end = |out: &mut Vec<Tri>, low: f64, high: f64, skip: Option<f64>| {
        let wide = or(s.width, w.max(web + 8.0 * d)) / 2.0;
        out.extend(block([0.0, -wide, low], [t, wide, high]));
        let g = (web / 2.0 + 2.2 * d).min(wide - 1.2 * d);
        for z in rows(low, high).into_iter().filter(|z| skip.is_none_or(|q| (z - q).abs() > 1.2 * d)) {
            for y in [-g, g].into_iter().filter(|_| d > 0.0) {
                bolt(out, [-t, y, z], [t, y, z], d);
            }
        }
    };
    match kind {
        Joining::EndPlate => {
            let high = or(s.height, h + 20.0) / 2.0;
            end(&mut out, -high, high, None);
        }
        Joining::FinPlate => {
            let (long, high) = (or(s.length, 100.0), or(s.height, h * 0.65) / 2.0);
            out.extend(block([0.0, web / 2.0, -high], [long, web / 2.0 + t, high]));
            rows(-high, high).into_iter().for_each(|z| across(&mut out, long * 0.6, -web / 2.0, web / 2.0 + t, z));
        }
        Joining::Cleats => {
            let (leg, high) = (or(s.length, 90.0), or(s.height, h * 0.65) / 2.0);
            for side in [-1.0, 1.0] {
                let y = |a: f64, b: f64| if side > 0.0 { (a, b) } else { (-b, -a) };
                let ((a0, a1), (b0, b1)) = (y(web / 2.0, web / 2.0 + t), y(web / 2.0 + t, web / 2.0 + leg));
                out.extend(block([0.0, a0, -high], [leg, a1, high]));
                out.extend(block([0.0, b0, -high], [t, b1, high]));
                for z in rows(-high, high).into_iter().filter(|_| d > 0.0) {
                    let y = side * (web / 2.0 + t + (leg - t) * 0.55);
                    bolt(&mut out, [-t, y, z], [t, y, z], d);
                }
            }
            rows(-high, high).into_iter().for_each(|z| across(&mut out, leg * 0.6, -web / 2.0 - t, web / 2.0 + t, z));
        }
        Joining::Haunch => {
            let (long, deep) = (or(s.length, h * 2.0), or(s.height, h * 0.8));
            let low = -h / 2.0 - deep;
            end(&mut out, low - 10.0, h / 2.0 + 10.0, Some(-h / 2.0));
            let half = (web / 2.0).max(t / 2.0);
            out.extend(upright(&[P2(t, low), P2(long, -h / 2.0), P2(t, -h / 2.0)], -half, half));
            // Its flange down the slope.
            out.extend(upright(&[P2(t, low), P2(long, -h / 2.0 - t), P2(long, -h / 2.0), P2(t, low + t)], -w / 2.0, w / 2.0));
        }
        Joining::Splice => {
            let (long, high) = (or(s.length, (h * 1.2).max(200.0)) / 2.0, or(s.height, h * 0.6) / 2.0);
            for side in [-1.0, 1.0] {
                let (a, b) = (side * web / 2.0, side * (web / 2.0 + t));
                out.extend(block([-long, a.min(b), -high], [long, a.max(b), high]));
                let (a, b) = (side * h / 2.0, side * (h / 2.0 + t));
                out.extend(block([-long, -w / 2.0, a.min(b)], [long, w / 2.0, a.max(b)]));
            }
            for x in [-long * 0.7, -long * 0.35, long * 0.35, long * 0.7] {
                rows(-high, high).into_iter().for_each(|z| across(&mut out, x, -web / 2.0 - t, web / 2.0 + t, z));
            }
        }
        Joining::Gusset => {
            let (long, high) = (or(s.length, (h * 2.5).max(200.0)), or(s.height, h * 2.0).max(4.0 * d) / 2.0);
            let tip = (high * 0.6).max(2.0 * d).min(high);
            out.extend(upright(
                &[P2(-long * 0.15, -high), P2(long, -tip), P2(long, tip), P2(-long * 0.15, high)],
                web / 2.0,
                web / 2.0 + t,
            ));
            let n = if s.rows > 0 { s.rows } else { 3 };
            for i in 0..n {
                across(&mut out, long * (0.45 + 0.45 * i as f64 / n.max(2) as f64), -web / 2.0, web / 2.0 + t, 0.0);
            }
        }
    }
    out
}

/// How far along `way` from `p` the far side of element `id` is, if the line meets it within `most` mm.
pub fn past(m: &Model, id: Id, p: P3, way: P3, most: f64) -> Option<f64> {
    let tris = triangles(m, id).ok()?;
    let mut far: Option<f64> = None;
    for [a, b, c] in tris {
        // Möller and Trumbore's test of a line with a triangle.
        let (e, f) = (sub(b, a), sub(c, a));
        let q = cross(way, f);
        let det = dot(e, q);
        if det.abs() < 1e-9 {
            continue;
        }
        let s = sub(p, a);
        let u = dot(s, q) / det;
        let r = cross(s, e);
        let v = dot(way, r) / det;
        if u < -1e-6 || v < -1e-6 || u + v > 1.0 + 1e-6 {
            continue;
        }
        let t = dot(f, r) / det;
        if (-1.0..=most).contains(&t) {
            far = Some(far.map_or(t, |x| x.max(t)));
        }
    }
    far.map(|t| t.max(0.0))
}

/// What the end at `p` of beam `id`, which goes `way` from there, meets: the column or the beam whose far side the beam goes out of.
pub fn support(m: &Model, id: Id, p: P3, way: P3) -> Option<Id> {
    let near = |e: &Element| {
        if let Some(k) = e.column() {
            return k.at.dist(P2(p[0], p[1])) < 1000.0;
        }
        if !matches!(e.category(), "beam") {
            return false;
        }
        let Some(g) = m.run_geom(e) else { return false };
        let (d, l) = (sub(g.b, g.a), g.length());
        if l < 1.0 {
            return false;
        }
        let t = (dot(sub(p, g.a), d) / (l * l)).clamp(0.0, 1.0);
        len(sub(p, add(g.a, mul(d, t)))) < 600.0 && dot(d, way).abs() / l < 0.9
    };
    m.elements
        .iter()
        .filter(|(i, e)| **i != id && near(e))
        .filter_map(|(i, _)| past(m, *i, p, way, 1000.0).map(|t| (t, *i)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

/// What a cope takes out of beam `beam` where beam `by` goes through it, `gap` mm clear all round: a box round its section, or one
/// round each flange and one round the web of an I or a channel. An error where they don't meet.
pub fn cope(m: &Model, beam: crate::ids::Guid, by: crate::ids::Guid, gap: f64) -> Result<Vec<Vec<Tri>>, String> {
    let geom = |id| m.elements.get(id).and_then(|e| m.run_geom(e).map(|g| (g.own(), m.run_type(e))));
    let ((a, _), (g, t)) = geom(beam).zip(geom(by)).ok_or("a beam of the cope is gone")?;
    let (x, y) = (unit(sub(g.b, g.a)).ok_or("the beam has no length")?, g.across());
    let up = cross(x, y);
    let up = if up[2] < 0.0 { mul(up, -1.0) } else { up };
    let (w, h) = (g.width / 2.0, if g.round { g.width } else { g.depth } / 2.0);
    // The beam's own box, turned to the other's axes, against the other's: whether they meet.
    let own = unit(sub(a.b, a.a)).ok_or("the beam has no length")?;
    let (ax, au) = (a.across(), cross(own, a.across()));
    let (aw, ah) = (a.width / 2.0, if a.round { a.width } else { a.depth } / 2.0);
    let apart = |way: P3, lo: f64, hi: f64| {
        let round = aw * dot(ax, way).abs() + ah * dot(au, way).abs();
        let ends = [a.a, a.b].map(|p| dot(sub(p, g.a), way));
        ends[0].max(ends[1]) + round < lo || ends[0].min(ends[1]) - round > hi
    };
    if dot(own, x).abs() > 0.99 || apart(x, -gap, g.length() + gap) || apart(y, -w - gap, w + gap) || apart(up, -h - gap, h + gap) {
        return Err("the two beams don't meet: a cope is where one runs into, or across, the other".into());
    }
    let solid = |lo: [f64; 2], hi: [f64; 2]| -> Vec<Tri> {
        let at = |p: P3| add(g.a, add(mul(x, p[0]), add(mul(y, p[1]), mul(up, p[2]))));
        let turned = dot(cross(x, y), up) < 0.0;
        let tris = block([-gap, lo[0] - gap, lo[1] - gap], [g.length() + gap, hi[0] + gap, hi[1] + gap]);
        tris.into_iter().map(|t| t.map(at)).map(|[a, b, c]| if turned { [a, c, b] } else { [a, b, c] }).collect()
    };
    let open = t.and_then(|t| t.profile.as_ref()).filter(|p| p.web > 0.0 && p.flange > 0.0 && matches!(p.shape, crate::profiles::Shape::I));
    Ok(match open {
        Some(p) if p.flange * 2.0 < h * 2.0 && p.web < w * 2.0 => {
            vec![solid([-w, h - p.flange], [w, h]), solid([-w, -h], [w, p.flange - h]), solid([-p.web / 2.0, -h], [p.web / 2.0, h])]
        }
        _ => vec![solid([-w, -h], [w, h])],
    })
}
