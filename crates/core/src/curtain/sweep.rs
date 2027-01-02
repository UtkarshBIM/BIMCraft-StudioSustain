//! A mullion of a section (round, a tee, one drawn) cut at its ends: mitred at a corner of its pattern or round a corner of two walls, or
//! cut by the edge of a shaped wall's region. The section runs along the bar's line ([`Shape::run`]) from where its face, or its outline
//! from above, begins to where it ends at each place across it, so its ends are cut as a saw would cut the real bar.

use super::shaped::Region;
use super::{Quad, Shape};
use crate::geom::{self, P2};

type Tri = [[f64; 3]; 3];

/// How near two places across a bar are one, mm.
const NEAR: f64 = 1e-4;

/// The triangles of cut bar `s`, as (along, out, up) from its centre, turned outward; none where its face isn't a plain convex one.
pub(super) fn cut(s: &Shape) -> Vec<Tri> {
    let Some(section) = &s.section else { return Vec::new() };
    let section: Vec<P2> = section.iter().map(|c| P2(c[0], c[1])).collect();
    if let Some(q) = s.plan {
        return mitred(&section, &q);
    }
    let (Some(face), Some([at, way])) = (&s.face, s.run) else { return Vec::new() };
    if !s.holes.is_empty() {
        return Vec::new();
    }
    let (at, way) = (P2(at[0], at[1]), P2(way[0], way[1]));
    // Across the bar as an upright's section lies, along the wall, and a level one's, up it.
    let side = if way.0.abs() < 1e-9 { P2(1.0, 0.0) } else { way.perp() };
    // Its face in the bar's own axes: across it, and along it.
    let own: Vec<P2> = face.iter().map(|c| P2(c[0], c[1]) - at).map(|d| P2(d.dot(side), d.dot(way))).collect();
    let own = geom::corners(&own);
    if own.len() < 3 || !convex(&own) {
        return Vec::new();
    }
    // Where its ends bend, and its sides.
    let mut bends: Vec<f64> = own.iter().map(|q| q.0).collect();
    bends.sort_by(f64::total_cmp);
    bends.dedup_by(|a, b| (*a - *b).abs() < NEAR);
    let ends = |c: f64| chord(&own, c);
    let place = |q: P2, along: f64| {
        let p = at + side * q.0 + way * along;
        [p.0, q.1, p.1]
    };
    let deep = section.iter().map(|q| q.1.abs()).fold(1.0, f64::max) * 2.0;
    let whole = Region::of(std::slice::from_ref(&section));
    let mut pieces = Vec::new();
    for w in bends.windows(2) {
        let [lo, hi] = [w[0], w[1]];
        pieces.extend(whole.intersect(&Region::rect(lo, hi, -deep, deep)).into_iter().map(|r| r.outline));
    }
    // A side between two pieces of one section isn't there; the section's own are.
    let (first, last) = (bends.first().copied().unwrap_or(0.0), bends.last().copied().unwrap_or(0.0));
    let outer = |a: P2, b: P2| {
        let middle = (a + b) * 0.5;
        if (a.0 - b.0).abs() > NEAR || (middle.0 - first).abs() < NEAR || (middle.0 - last).abs() < NEAR {
            return true;
        }
        let over = (b - a).unit().perp() * -0.01;
        !geom::contains(&section, middle + over)
    };
    swept(&pieces, |q| ends(q.0), place, outer)
}

/// A level bar mitred round a corner of two walls: `plan`, its outline from above, as it is laid: inside from end to end, then outside.
fn mitred(section: &[P2], plan: &Quad) -> Vec<Tri> {
    let [a0, b0, b1, a1] = *plan;
    let deep = a1[1] - a0[1];
    if deep.abs() < NEAR {
        return Vec::new();
    }
    let ends = |q: P2| {
        let t = (q.1 - a0[1]) / deep;
        (a0[0] + (a1[0] - a0[0]) * t, b0[0] + (b1[0] - b0[0]) * t)
    };
    swept(&[section.to_vec()], ends, |q, along| [along, q.1, q.0], |_, _| true)
}

fn convex(ring: &[P2]) -> bool {
    let n = ring.len();
    let turns: Vec<f64> = (0..n)
        .filter_map(|i| {
            let (a, b, c) = (ring.get(i)?, ring.get((i + 1) % n)?, ring.get((i + 2) % n)?);
            Some((*b - *a).cross(*c - *b))
        })
        .collect();
    turns.iter().all(|t| *t > -NEAR) || turns.iter().all(|t| *t < NEAR)
}

/// Where a convex ring begins and ends along the bar at `c` across it.
fn chord(ring: &[P2], c: f64) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (a, b) in geom::ring_edges(ring) {
        if c < a.0.min(b.0) - NEAR || c > a.0.max(b.0) + NEAR {
            continue;
        }
        let long = b.0 - a.0;
        let at = if long.abs() < NEAR { vec![a.1, b.1] } else { vec![a.1 + (b.1 - a.1) * ((c - a.0) / long).clamp(0.0, 1.0)] };
        for v in at {
            (lo, hi) = (lo.min(v), hi.max(v));
        }
    }
    if lo <= hi { (lo, hi) } else { (0.0, 0.0) }
}

/// The solid of `pieces` of a section, each run from where `ends` says it begins at a place of it to where it ends there.
fn swept(
    pieces: &[Vec<P2>],
    ends: impl Fn(P2) -> (f64, f64),
    place: impl Fn(P2, f64) -> [f64; 3],
    outer: impl Fn(P2, P2) -> bool,
) -> Vec<Tri> {
    let mut out: Vec<Tri> = Vec::new();
    for ring in pieces {
        let (low, high) = (|q: P2| place(q, ends(q).0), |q: P2| place(q, ends(q).1));
        for t in geom::triangulate(ring) {
            let [a, b, c] = t.map(|i| ring.get(i).copied().unwrap_or_default());
            out.push([high(a), high(b), high(c)]);
            out.push([low(a), low(c), low(b)]);
        }
        for (a, b) in geom::ring_edges(ring).filter(|(a, b)| outer(*a, *b)) {
            out.push([low(a), low(b), high(b)]);
            out.push([low(a), high(b), high(a)]);
        }
    }
    // What a point makes of a side is no triangle.
    let flat = |t: &Tri| {
        let (u, v) = (std::array::from_fn::<f64, 3, _>(|k| t[1][k] - t[0][k]), std::array::from_fn::<f64, 3, _>(|k| t[2][k] - t[0][k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        n.iter().map(|x| x * x).sum::<f64>() < 1e-12
    };
    out.retain(|t| !flat(t));
    if volume(&out) < 0.0 {
        out.iter_mut().for_each(|t| t.swap(1, 2));
    }
    out
}

/// The volume triangles turned outward hold.
pub(super) fn volume(tris: &[Tri]) -> f64 {
    tris.iter()
        .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
        .sum::<f64>()
        / 6.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curtain::{PartKind, Section};
    use std::collections::HashMap;

    fn bar(section: Section, face: Option<Vec<[f64; 2]>>, plan: Option<Quad>, run: Option<[[f64; 2]; 2]>) -> Shape {
        Shape {
            kind: PartKind::Mullion,
            type_name: String::new(),
            size: [1000.0, 50.0, 100.0],
            face,
            holes: Vec::new(),
            plan,
            corner: false,
            section: Some(section.ring(50.0, 100.0)),
            upright: false,
            run,
            modelled: None,
        }
    }

    /// Every side of a triangle is another's, the other way round.
    fn closed(tris: &[Tri]) -> bool {
        let key = |p: [f64; 3]| p.map(|x| (x * 1000.0).round() as i64);
        let mut seen: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        for t in tris {
            for i in 0..3 {
                *seen.entry((key(t[i]), key(t[(i + 1) % 3]))).or_default() += 1;
            }
        }
        seen.iter().all(|((a, b), n)| seen.get(&(*b, *a)) == Some(n))
    }

    #[test]
    fn a_mitred_bar_keeps_its_section() {
        let area = |s: &Section| geom::area(&s.ring(50.0, 100.0).iter().map(|c| P2(c[0], c[1])).collect::<Vec<_>>());
        for s in [Section::Round, Section::Bullnose, Section::Tee, Section::I, Section::Trapezoid] {
            // Both ends cut at 45 degrees, level, upright and along a slope: 1000 long in its middle.
            let quad = [P2(-500.0, -25.0), P2(500.0, -25.0), P2(550.0, 25.0), P2(-450.0, 25.0)];
            for angle in [0.0_f64, 30.0, 90.0, 135.0] {
                let (sin, cos) = angle.to_radians().sin_cos();
                let turned = quad.map(|q| [q.0 * cos - q.1 * sin + 7.0, q.0 * sin + q.1 * cos]).to_vec();
                let way = if angle == 90.0 { [0.0, 1.0] } else { [cos, sin] };
                let tris = cut(&bar(s.clone(), Some(turned), None, Some([[7.0, 0.0], way])));
                assert!((volume(&tris) - area(&s) * 1000.0).abs() < 1.0, "{s:?} at {angle}: {}", volume(&tris));
                assert!(closed(&tris), "{s:?} at {angle}");
            }
            // Round a corner of two walls: longer outside than in.
            let plan = [[-500.0, -50.0], [500.0, -50.0], [600.0, 50.0], [-500.0, 50.0]];
            let tris = cut(&bar(s.clone(), None, Some(plan), None));
            assert!(closed(&tris) && volume(&tris) > area(&s) * 1000.0, "{s:?}");
        }
    }

    #[test]
    fn a_bar_cut_to_a_point_or_along_its_length_is_still_closed() {
        for s in [Section::Round, Section::Tee, Section::I] {
            let whole = volume(&cut(&bar(
                s.clone(),
                Some(vec![[-500.0, -25.0], [500.0, -25.0], [500.0, 25.0], [-500.0, 25.0]]),
                None,
                Some([[0.0, 0.0], [1.0, 0.0]]),
            )));
            for face in [
                vec![[-500.0, -25.0], [480.0, -25.0], [500.0, 3.0], [485.0, 25.0], [-500.0, 25.0]],
                vec![[-500.0, -25.0], [500.0, -25.0], [500.0, 10.0], [-500.0, 10.0]],
                vec![[-500.0, -25.0], [500.0, -25.0], [-500.0, 25.0]],
            ] {
                let tris = cut(&bar(s.clone(), Some(face.clone()), None, Some([[0.0, 0.0], [1.0, 0.0]])));
                assert!(closed(&tris), "{s:?} {face:?}");
                assert!(volume(&tris) > 0.0 && volume(&tris) < whole, "{s:?} {face:?}");
            }
        }
    }
}
