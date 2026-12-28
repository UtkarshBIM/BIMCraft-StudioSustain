//! Commands that fit runs to the building and the building to its grids: openings where runs pass through walls and slabs,
//! runs cut to the lengths they come in, a route between two ends, a family laid out over a room, columns and beams on grids, a
//! toposolid graded to a level pad, and soffits under eaves.

use super::modelling::{MOST, P3, count, grouped, ids_in, within};
use super::*;
use crate::model::Shaft;
use crate::view3d::{add, dot, mul, sub};

fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: P3) -> Option<P3> {
    let l = len(a);
    (l > 1e-9).then(|| mul(a, 1.0 / l))
}

fn thousandth(v: f64) -> f64 {
    (v * 1e3).round() / 1e3 + 0.0
}

fn flat(p: P3) -> P2 {
    P2(p[0], p[1])
}

/// The categories a wall or a slab is opened for.
const SERVICES: [&str; 4] = ["pipe", "duct", "conduit", "cabletray"];

/// A hole a run needs in a wall: along it and up, in the model.
#[derive(Clone, Copy, Debug)]
struct Need {
    s: (f64, f64),
    z: (f64, f64),
}

impl Need {
    /// Whether the two overlap, or lie less than `gap` apart.
    fn near(&self, o: &Need, gap: f64) -> bool {
        self.s.0 < o.s.1 + gap && o.s.0 < self.s.1 + gap && self.z.0 < o.z.1 + gap && o.z.0 < self.z.1 + gap
    }

    fn with(&self, o: &Need) -> Need {
        Need { s: (self.s.0.min(o.s.0), self.s.1.max(o.s.1)), z: (self.z.0.min(o.z.0), self.z.1.max(o.z.1)) }
    }

    fn holds(&self, o: &Need) -> bool {
        self.s.0 <= o.s.0 + 0.5 && self.s.1 >= o.s.1 - 0.5 && self.z.0 <= o.z.0 + 0.5 && self.z.1 >= o.z.1 - 0.5
    }
}

/// The hole run `g` needs in straight wall `w`; none where it doesn't go through from face to face.
fn through_wall(m: &Model, w: &Wall, g: &crate::runs::Geom) -> Option<Need> {
    let axis = Axis::of(w);
    let u = (w.end - w.start).unit();
    let (ext, int) = walls::faces(m, w);
    let (lo, hi) = (ext.min(int), ext.max(int));
    let at = |p: P3| ((flat(p) - w.start).dot(u), (flat(p) - w.start).dot(u.perp()));
    let ((s0, d0), (s1, d1)) = (at(g.a), at(g.b));
    if d0.min(d1) > lo + TOL || d0.max(d1) < hi - TOL {
        return None;
    }
    let on = |d: f64| {
        let t = (d - d0) / (d1 - d0);
        (s0 + (s1 - s0) * t, g.a[2] + (g.b[2] - g.a[2]) * t)
    };
    let ((sa, za), (sb, zb)) = (on(lo), on(hi));
    let run = g.plan_length();
    // Slantwise it takes more of the wall than it is wide, and on a slope more of its height.
    let sine = ((d1 - d0) / run).abs();
    if sine < 0.17 {
        return None;
    }
    let (half, up) = (g.width / 2.0 / sine, g.depth / 2.0 * g.length() / run);
    let need = Need { s: (sa.min(sb) - half, sa.max(sb) + half), z: (za.min(zb) - up, za.max(zb) + up) };
    let (bottom, top) = (m.own_base(w), m.own_top(w));
    (need.s.1 > 0.0 && need.s.0 < axis.length() && need.z.1 > bottom && need.z.0 < top).then_some(need)
}

/// What run `g` takes of a slab whose underside is `under` and which is `thickness` deep, in plan; none where it doesn't go through.
fn through_slab(g: &crate::runs::Geom, under: walls::Plane, thickness: f64) -> Option<Vec<P2>> {
    let (lo, hi) = if g.a[2] <= g.b[2] { (g.a, g.b) } else { (g.b, g.a) };
    if g.vertical() {
        let z = under.at(flat(lo));
        return (lo[2] < z + TOL && hi[2] > z + thickness - TOL).then(|| g.footprint());
    }
    let run = g.plan_length();
    let rise = hi[2] - lo[2];
    // Nearly level it runs in the slab rather than through it.
    if rise / run < 0.27 {
        return None;
    }
    // Where its centre line meets the two faces.
    let meets = |dz: f64| {
        let f = |p: P3| p[2] - under.at(flat(p)) - dz;
        let (a, b) = (f(lo), f(hi));
        (a <= TOL && b >= -TOL && (b - a).abs() > 1e-9).then(|| add(lo, mul(sub(hi, lo), (-a / (b - a)).clamp(0.0, 1.0))))
    };
    let (a, b) = (flat(meets(0.0)?), flat(meets(thickness)?));
    let u = (flat(hi) - flat(lo)).unit();
    let past = g.depth / 2.0 * g.length() / rise;
    let n = u.perp() * (g.width / 2.0);
    let (a, b) = (a - u * past, b + u * past);
    Some(vec![a - n, b - n, b + n, a + n])
}

/// `v` out to a whole 10 mm.
fn tidy(v: f64) -> f64 {
    ((v - 0.01) / 10.0).ceil() * 10.0
}

/// The openings `run_openings` made that no run goes through whole any more: it moved, grew or went.
fn stale_openings(m: &Model) -> Vec<Id> {
    let runs: Vec<crate::runs::Geom> = m
        .elements
        .values()
        .filter(|e| SERVICES.contains(&e.category()))
        .filter_map(|e| Some(m.run_geom(e)?.grown(e.run()?.insulation.as_ref().map_or(0.0, |i| i.thickness))))
        .collect();
    let slabs: Vec<(Vec<P2>, walls::Plane, f64)> = m
        .elements
        .values()
        .flat_map(|e| match e {
            Element::Floor(f) => m.floor_slabs(f),
            Element::Roof(r) => m.roof_slabs(r),
            _ => Vec::new(),
        })
        .filter_map(|(ring, t)| Some((ring.iter().map(|q| flat(*q)).collect(), walls::Plane::of(&ring)?, t)))
        .collect();
    let used = |id: Id| match m.elements.get(id) {
        Some(e @ (Element::Door(o) | Element::Window(o))) => {
            let Some((w, h)) = m.wall(o.host).and_then(|w| Some((w, walls::hole(m, w, e, o)?))) else { return true };
            let hole = Need { s: (h.s0, h.s1), z: (h.bottom, h.top) };
            w.arc != 0.0 || runs.iter().filter(|g| !g.vertical()).any(|g| through_wall(m, w, g).is_some_and(|n| hole.holds(&n)))
        }
        Some(Element::Shaft(sh)) => {
            let z0 = m.elevation(sh.level) + sh.base_offset;
            let z1 = z0 + sh.height;
            runs.iter().any(|g| {
                let (lo, hi) = g.z_span();
                hi >= z0
                    && lo <= z1
                    && slabs.iter().any(|(plan, under, t)| {
                        through_slab(g, *under, *t).is_some_and(|hole| {
                            let mid = geom::centroid(&hole);
                            let z = under.at(mid) + t / 2.0;
                            z > z0 && z < z1 && geom::contains(plan, mid) && hole.iter().all(|q| geom::contains(&sh.boundary, *q))
                        })
                    })
            })
        }
        _ => true,
    };
    m.run_openings.iter().filter(|g| !m.pinned.contains(g)).filter_map(|g| m.elements.id(*g)).filter(|id| !used(*id)).collect()
}

pub(super) fn run_openings(s: &mut Session, p: &Value) -> R {
    let c = "run_openings";
    only(c, p, &["ids", "id", "clearance", "join"])?;
    let clearance = within(c, p, "clearance", 50.0, 0.0, 1000.0)?;
    let gap = within(c, p, "join", 100.0, 0.0, 5000.0)?;
    let stale = stale_openings(&s.model);
    if !stale.is_empty() {
        delete(s, &json!({"ids": stale}))?;
    }
    let m = &s.model;
    let given = if absent(p.get("ids")) && absent(p.get("id")) { Vec::new() } else { ids_param(c, m, p)? };
    let is_run = |e: &Element| SERVICES.contains(&e.category());
    let is_host = |e: &Element| matches!(e, Element::Wall(_) | Element::Floor(_) | Element::Roof(_));
    let pick = |f: &dyn Fn(&Element) -> bool| -> Vec<Id> {
        let named: Vec<Id> = given.iter().copied().filter(|i| m.elements.get(*i).is_some_and(f)).collect();
        if named.is_empty() { m.elements.iter().filter(|(_, e)| f(e)).map(|(i, _)| *i).collect() } else { named }
    };
    if !given.is_empty() && !given.iter().any(|i| m.elements.get(*i).is_some_and(|e| is_run(e) || is_host(e))) {
        return Err(bad(c, "`ids` are pipes, ducts, conduits and cable trays, and the walls, floors and roofs they pass through"));
    }
    let runs: Vec<(Id, crate::runs::Geom, [P3; 2])> = pick(&is_run)
        .into_iter()
        .filter_map(|i| {
            let e = m.elements.get(i)?;
            let g = m.run_geom(e)?.grown(e.run()?.insulation.as_ref().map_or(0.0, |i| i.thickness));
            let (half, (z0, z1)) = (g.width.max(g.depth) / 2.0, g.z_span());
            let (lo, hi) =
                (P2(g.a[0].min(g.b[0]) - half, g.a[1].min(g.b[1]) - half), P2(g.a[0].max(g.b[0]) + half, g.a[1].max(g.b[1]) + half));
            Some((i, g, [[lo.0, lo.1, z0], [hi.0, hi.1, z1]]))
        })
        .collect();
    if runs.is_empty() && !stale.is_empty() {
        return Ok(json!({"openings": [], "shafts": [], "removed": stale.len(), "already": 0, "notes": []}));
    }
    if runs.is_empty() {
        return Err(bad(c, "there are no pipes, ducts, conduits or cable trays to open walls and slabs for"));
    }
    let touch = |a: &[P3; 2], b: &[P3; 2]| (0..3).all(|k| a[0][k] <= b[1][k] + 1.0 && b[0][k] <= a[1][k] + 1.0);
    let (mut notes, mut already) = (Vec::new(), 0usize);
    let mut holes: Vec<(Id, Need, f64)> = Vec::new();
    let mut shafts: Vec<Shaft> = Vec::new();
    let open = m.shaft_table();
    for host in pick(&is_host) {
        match m.elements.get(host) {
            Some(Element::Wall(w)) => {
                let (base, top, l) = (m.own_base(w), m.own_top(w), Axis::of(w).length());
                let t = m.thickness(w);
                let (lo, hi) = (
                    P2(w.start.0.min(w.end.0) - t, w.start.1.min(w.end.1) - t),
                    P2(w.start.0.max(w.end.0) + t, w.start.1.max(w.end.1) + t),
                );
                let here = [[lo.0, lo.1, base], [hi.0, hi.1, top]];
                let mut needs: Vec<Need> = Vec::new();
                for (id, g, around) in &runs {
                    if g.vertical() || (w.arc == 0.0 && !touch(&here, around)) {
                        continue;
                    }
                    if w.arc != 0.0 || w.slant != 0.0 {
                        let axis = Axis::of(w);
                        let side = |p: P3| axis.project(flat(p)).1;
                        if side(g.a) * side(g.b) < 0.0 && touch(&here, around) && notes.len() < 100 {
                            notes.push(format!(
                                "{id} may go through {host}, a curved or slanted wall: open that one yourself with `wall_opening`"
                            ));
                        }
                        continue;
                    }
                    if let Some(n) = through_wall(m, w, g) {
                        needs.push(Need { s: (n.s.0 - clearance, n.s.1 + clearance), z: (n.z.0 - clearance, n.z.1 + clearance) });
                    }
                }
                // Those close together share one.
                let mut i = 0;
                while i < needs.len() {
                    match (0..needs.len()).find(|j| *j != i && needs[i].near(&needs[*j], gap)) {
                        Some(j) => {
                            let o = needs.remove(j);
                            let i2 = if j < i { i - 1 } else { i };
                            needs[i2] = needs[i2].with(&o);
                            i = 0;
                        }
                        None => i += 1,
                    }
                }
                let there: Vec<Need> = m
                    .elements
                    .values()
                    .filter_map(|e| match e {
                        Element::Door(o) | Element::Window(o) if m.same(o.host, host) => walls::hole(m, w, e, o),
                        _ => None,
                    })
                    .map(|h| Need { s: (h.s0, h.s1), z: (h.bottom, h.top) })
                    .collect();
                for n in needs {
                    let (width, height) = (tidy(n.s.1 - n.s.0), tidy(n.z.1 - n.z.0));
                    let (s0, z0) = ((n.s.0 + n.s.1 - width) / 2.0, (n.z.0 + n.z.1 - height) / 2.0);
                    // Kept within the wall.
                    let n = Need { s: (s0.max(0.0), (s0 + width).min(l)), z: (z0.max(base), (z0 + height).min(top)) };
                    // The run itself, without its clearance, may have a hole already.
                    let bare = Need { s: (n.s.0 + clearance, n.s.1 - clearance), z: (n.z.0 + clearance, n.z.1 - clearance) };
                    if there.iter().any(|t| t.holds(&bare)) {
                        already += 1;
                    } else if there.iter().any(|t| t.near(&n, 0.0)) {
                        notes.push(format!(
                            "{host}: the opening at {} mm along it would run into a door, a window or an opening it has",
                            hundredth((n.s.0 + n.s.1) / 2.0)
                        ));
                    } else if n.s.1 - n.s.0 > 1.0 && n.z.1 - n.z.0 > 1.0 {
                        holes.push((host, n, base));
                    }
                }
            }
            Some(e @ (Element::Floor(_) | Element::Roof(_))) => {
                let (level, slabs) = match e {
                    Element::Floor(f) => (f.level, m.floor_slabs(f)),
                    Element::Roof(r) => (r.level, m.roof_slabs(r)),
                    _ => continue,
                };
                let mut rings: Vec<(Vec<P2>, f64, f64)> = Vec::new();
                for (ring, thickness) in slabs {
                    let Some(under) = walls::Plane::of(&ring) else { continue };
                    let plan: Vec<P2> = ring.iter().map(|q| flat(*q)).collect();
                    let (z0, z1) = ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| (a.min(q[2]), b.max(q[2])));
                    let (lo, hi) =
                        plan.iter().fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), q| {
                            (P2(a.0.min(q.0), a.1.min(q.1)), P2(b.0.max(q.0), b.1.max(q.1)))
                        });
                    let here = [[lo.0, lo.1, z0], [hi.0, hi.1, z1 + thickness]];
                    for (_, g, _) in runs.iter().filter(|(_, _, a)| touch(&here, a)) {
                        let Some(mut hole) = through_slab(g, under, thickness) else { continue };
                        if !geom::contains(&plan, geom::centroid(&hole)) {
                            continue;
                        }
                        if geom::area(&hole) < 0.0 {
                            hole.reverse();
                        }
                        let zs = |q: &P2| under.at(*q);
                        let mid = zs(&geom::centroid(&hole)) + thickness / 2.0;
                        let open =
                            open.iter().any(|sh| sh.bottom < mid && sh.top > mid && hole.iter().all(|q| geom::contains(&sh.boundary, *q)));
                        if open {
                            already += 1;
                            continue;
                        }
                        let ring = if clearance > 0.0 { geom::grow(&hole, clearance) } else { hole };
                        let bottom = ring.iter().map(zs).fold(f64::INFINITY, f64::min);
                        let top = ring.iter().map(zs).fold(f64::NEG_INFINITY, f64::max) + thickness;
                        rings.push((ring, bottom, top));
                    }
                }
                if rings.is_empty() {
                    continue;
                }
                let z = m.elevation(level);
                // Those that overlap are one hole; one alone keeps its shape as it is, round for a pipe.
                let overlap = |a: &[P2], b: &[P2]| {
                    a.iter().any(|q| geom::contains(b, *q))
                        || b.iter().any(|q| geom::contains(a, *q))
                        || geom::ring_edges(a).any(|(p, q)| geom::ring_edges(b).any(|(r, t)| cross_at(p, q, r, t).is_some()))
                };
                while let Some(first) = rings.pop() {
                    let mut group = vec![first];
                    while let Some(i) = rings.iter().position(|r| group.iter().any(|g| overlap(&g.0, &r.0))) {
                        group.push(rings.remove(i));
                    }
                    let (bottom, top) = group.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), r| (a.min(r.1), b.max(r.2)));
                    let outlines: Vec<Vec<P2>> = group.into_iter().map(|r| r.0).collect();
                    let outlines = if outlines.len() == 1 { outlines } else { crate::stairs::united(&outlines) };
                    for mut boundary in outlines {
                        if geom::area(&boundary) < 0.0 {
                            boundary.reverse();
                        }
                        shafts.push(Shaft {
                            level,
                            boundary: boundary.into_iter().map(micron).collect(),
                            openings: Vec::new(),
                            top_level: None,
                            height: hundredth(top - bottom + 2.0),
                            base_offset: hundredth(bottom - z - 1.0),
                            sketch: Vec::new(),
                        });
                    }
                }
            }
            _ => {}
        }
        if holes.len() + shafts.len() > MOST {
            return Err(bad(c, format!("that is more than {MOST} openings: pick the walls and slabs to open")));
        }
    }
    let mut made = Vec::new();
    for (host, n, base) in holes {
        let done = wall_opening(
            s,
            &json!({"host": host, "offset": hundredth((n.s.0 + n.s.1) / 2.0), "width": hundredth(n.s.1 - n.s.0), "height": hundredth(n.z.1 - n.z.0),
                "sill": hundredth((n.z.0 - base).max(0.0))}),
        )?;
        made.extend(done["id"].as_u64());
    }
    if !stale.is_empty() {
        notes.insert(0, format!("{} openings no run goes through any more were deleted.", stale.len()));
    }
    let m = s.model_mut();
    let shafts: Vec<Id> = shafts.into_iter().map(|sh| m.insert(Element::Shaft(sh))).collect();
    // Kept as its own, for it to take away once their run is elsewhere.
    let mut own: std::collections::BTreeSet<Guid> = m.run_openings.iter().filter(|g| m.elements.id(**g).is_some()).copied().collect();
    own.extend(made.iter().chain(&shafts).map(|id| m.guid(*id)));
    m.run_openings = own;
    Ok(json!({"openings": made, "shafts": shafts, "removed": stale.len(), "already": already, "notes": notes}))
}

/// Where segments `a`-`b` and `c`-`d` cross, or touch.
fn cross_at(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let (u, v) = (b - a, d - c);
    let k = u.cross(v);
    if k.abs() < 1e-9 * u.length() * v.length() || k == 0.0 {
        return None;
    }
    let (t, w) = ((c - a).cross(v) / k, (c - a).cross(u) / k);
    let slack = |l: f64| 1.0 / l.max(1.0);
    let within = |t: f64, l: f64| t >= -slack(l) && t <= 1.0 + slack(l);
    (within(t, u.length()) && within(w, v.length())).then(|| a + u * t)
}

pub(super) fn cut_to_lengths(s: &mut Session, p: &Value) -> R {
    let c = "cut_to_lengths";
    only(c, p, &["ids", "id", "length", "fittings"])?;
    let ids = ids_param(c, &s.model, p)?;
    let length = num(c, p, "length")?.ok_or_else(|| bad(c, "`length` is the length a piece comes in, mm"))?;
    if !(100.0..=100_000.0).contains(&length) {
        return Err(bad(c, format!("`length` is 100 to 100000 mm, not {length}")));
    }
    let joined = flag_or(c, p, "fittings", true)?;
    refuse_pinned(c, &s.model, &ids, "cut")?;
    let mut plan: Vec<(Id, usize, f64)> = Vec::new();
    let mut runs = 0;
    for id in &ids {
        let Some(e) = s.model.elements.get(*id) else { continue };
        let (Some(_), Some(g)) = (e.run(), s.model.run_geom(e)) else { continue };
        runs += 1;
        let l = g.length();
        let n = ((l - 1.0) / length).floor();
        if n >= 1.0 {
            plan.push((*id, n as usize, l));
        }
    }
    if runs == 0 {
        return Err(bad(c, "none of them is a run: give pipes, ducts, conduits, cable trays or beams"));
    }
    if plan.iter().map(|(_, n, _)| n).sum::<usize>() > MOST {
        return Err(bad(c, format!("that is more than {MOST} pieces")));
    }
    let mut made = Vec::new();
    let m = s.model_mut();
    for (id, n, l) in plan {
        let Some(whole) = m.elements.get(id).cloned() else { continue };
        let Some(r) = whole.run() else { continue };
        let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
        let (a, b, sloped) = (r.start, r.end, r.end_offset.is_some());
        let at = |t: f64| (micron(a + (b - a) * t), thousandth(z0 + (z1 - z0) * t));
        for i in 0..=n {
            let mut e = whole.clone();
            if let Some(r) = e.run_mut() {
                let (from, to) = (at(i as f64 * length / l), if i == n { (b, z1) } else { at((i + 1) as f64 * length / l) });
                (r.start, r.offset, r.end) = (from.0, from.1, to.0);
                r.end_offset = sloped.then_some(to.1);
                r.imported = None;
            }
            if i == 0 {
                m.elements.insert(id, e);
                made.push(id);
            } else {
                made.push(m.insert(e));
            }
        }
    }
    let mut out = json!({"ids": made});
    if joined && !made.is_empty() {
        let placed = crate::fittings::place(s, &made, &crate::fittings::Options { unions: true, ..Default::default() })?;
        out["fittings"] = json!(placed.fittings);
        out["notes"] = json!(placed.notes);
    }
    Ok(out)
}

/// `key`, true or false, or `default`.
fn flag_or(c: &str, p: &Value, key: &str, default: bool) -> Result<bool, String> {
    if absent(p.get(key)) { Ok(default) } else { flag(c, p, key) }
}

/// An end a route may start from: where it is, the way out of it, and the run and which of its ends, if it is a run's.
#[derive(Clone, Debug)]
struct Port {
    at: P3,
    way: P3,
    run: Option<(Id, bool)>,
}

/// The free ends of element `id` for runs of `category`: a run's, or a component's connectors.
fn free_ends(m: &Model, id: Id, category: &str) -> Vec<Port> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let near = |a: P3, b: P3| len(sub(a, b)) < 1.5;
    let taken = |at: P3| {
        m.elements.iter().any(|(i, o)| {
            *i != id
                && match o {
                    Element::Component(k) => m.component_connectors(k).into_iter().any(|(_, q, _)| q.is_some_and(|q| near(q, at))),
                    o if o.category() == category => m.run_geom(o).is_some_and(|g| near(g.a, at) || near(g.b, at)),
                    _ => false,
                }
        })
    };
    let all: Vec<Port> = match e {
        Element::Component(k) => m
            .component_connectors(k)
            .into_iter()
            .filter(|(k, _, _)| k.kind.run_category() == Some(category))
            .filter_map(|(_, at, way)| Some(Port { at: at?, way: unit(way?)?, run: None }))
            .collect(),
        e if e.category() == category => {
            let Some(g) = m.run_geom(e) else { return Vec::new() };
            let Some(d) = unit(sub(g.b, g.a)) else { return Vec::new() };
            vec![Port { at: g.a, way: mul(d, -1.0), run: Some((id, false)) }, Port { at: g.b, way: d, run: Some((id, true)) }]
        }
        _ => Vec::new(),
    };
    all.into_iter().filter(|p| !taken(p.at)).collect()
}

/// `path` with its points along one line, and those on each other, taken out; none when it turns back on itself or a piece of it
/// between two corners is shorter than `least`.
fn straightened(path: &[P3], least: f64) -> Option<Vec<P3>> {
    let mut out: Vec<P3> = Vec::new();
    for p in path {
        if out.last().is_some_and(|q| len(sub(*p, *q)) < 0.5) {
            continue;
        }
        while let [.., a, b] = out[..] {
            let (u, v) = (unit(sub(b, a))?, unit(sub(*p, b))?);
            let turn = dot(u, v);
            if turn < -0.71 {
                return None;
            }
            if turn < 0.999_999 {
                break;
            }
            out.pop();
        }
        out.push(*p);
    }
    (out.len() > 1 && out.windows(2).all(|w| len(sub(w[1], w[0])) >= least)).then_some(out)
}

/// The way from `a` to `b` in square turns: out of each by its own way, the fewest corners first and then the shortest.
fn way_between(a: &Port, b: &Port, least: f64) -> Option<Vec<P3>> {
    let gap = sub(b.at, a.at);
    // The axes it turns by: along `a`'s way in plan (or toward `b` when that is upright), across it, and up.
    let level = unit([a.way[0], a.way[1], 0.0]).filter(|_| a.way[2].abs() < 0.7);
    let e1 = level.or_else(|| unit([b.way[0], b.way[1], 0.0]).filter(|_| b.way[2].abs() < 0.7)).unwrap_or([1.0, 0.0, 0.0]);
    let axes = [e1, [-e1[1], e1[0], 0.0], [0.0, 0.0, 1.0]];
    // How far out of each: just enough for the fittings, all the way, or half of it.
    let out_of = |way: P3, to: P3| {
        let all = dot(to, way);
        [0.0, least, all, all / 2.0].into_iter().filter(|t| *t == 0.0 || *t >= least - 0.01).collect::<Vec<f64>>()
    };
    let mut best: Option<(usize, f64, Vec<P3>)> = None;
    for t in out_of(a.way, gap) {
        for r in out_of(b.way, mul(gap, -1.0)) {
            let (p, q) = (add(a.at, mul(a.way, t)), add(b.at, mul(b.way, r)));
            let d = sub(q, p);
            for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                let mut path = vec![a.at, p];
                let mut here = p;
                for k in order {
                    here = add(here, mul(axes[k], dot(d, axes[k])));
                    path.push(here);
                }
                path.extend([q, b.at]);
                let Some(path) = straightened(&path, least) else { continue };
                // It leaves each the way it faces.
                let (Some(first), Some(last)) = (unit(sub(path[1], path[0])), unit(sub(path[path.len() - 2], path[path.len() - 1]))) else {
                    continue;
                };
                if dot(first, a.way) < 0.999 || dot(last, b.way) < 0.999 {
                    continue;
                }
                let l: f64 = path.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
                if best.as_ref().is_none_or(|(n, m, _)| (path.len(), l) < (*n, *m - 0.01)) {
                    best = Some((path.len(), l, path));
                }
            }
        }
    }
    best.map(|(_, _, p)| p)
}

pub(super) fn route(s: &mut Session, p: &Value) -> R {
    let c = "route";
    only(c, p, &["from", "to", "type", "category"])?;
    let m = &s.model;
    let (from, to) = (element_id(c, m, p.get("from").unwrap_or(&Value::Null))?, element_id(c, m, p.get("to").unwrap_or(&Value::Null))?);
    if from == to {
        return Err(bad(c, "`from` and `to` are two elements"));
    }
    let own = |id: Id| m.elements.get(id).map(Element::category).filter(|k| crate::fittings::category(k).is_some());
    let kinds: Vec<&str> = match string(c, p, "category")? {
        Some(k) => vec![
            ["pipe", "duct", "cabletray", "conduit"]
                .into_iter()
                .find(|x| *x == category(&k))
                .ok_or_else(|| bad(c, "`category` is pipe, duct, cabletray or conduit"))?,
        ],
        None => own(from).or(own(to)).map_or_else(|| vec!["duct", "pipe", "cabletray", "conduit"], |k| vec![k]),
    };
    // The nearest two free ends the two have of one kind.
    let mut pair: Option<(f64, &str, Port, Port)> = None;
    for k in kinds {
        let (x, y) = (free_ends(m, from, k), free_ends(m, to, k));
        for a in &x {
            for b in &y {
                let d = len(sub(a.at, b.at));
                if pair.as_ref().is_none_or(|(best, ..)| d < *best) {
                    pair = Some((d, k, a.clone(), b.clone()));
                }
            }
        }
    }
    let Some((_, kind, a, b)) = pair else {
        return Err(bad(
            c,
            format!(
                "{from} and {to} have no free ends of one kind to join: the ends of pipes, ducts, cable trays or conduits, or connectors"
            ),
        ));
    };
    // Its type and level: those of the run it starts from, or ends at.
    let like = [&a, &b].into_iter().find_map(|q| m.run_of(q.run?.0)).cloned();
    let type_name = match (string(c, p, "type")?, &like) {
        (Some(t), _) => Some(t),
        (None, Some(r)) => Some(r.type_name.clone()),
        _ => None,
    };
    let level = match &like {
        Some(r) => r.level,
        None => m.elements.get(from).and_then(|e| m.level_of(e)).ok_or_else(|| bad(c, format!("{from} is on no level")))?,
    };
    let size = type_name
        .as_ref()
        .and_then(|t| m.types.runs.get(kind)?.get(t))
        .or_else(|| m.types.runs.get(kind)?.values().next())
        .map_or(100.0, |t| if t.round { t.width } else { t.width.max(t.depth) });
    // Room for a fitting between corners; tighter where there is no more.
    let path = [2.6, 2.1, 1.2, 0.2]
        .into_iter()
        .find_map(|k| way_between(&a, &b, (size * k).max(1.0)))
        .ok_or_else(|| bad(c, format!("no way in square turns from {from} to {to}: they face away from each other too close by")))?;
    let elevation = m.elevation(level);
    let mut path = path;
    let mut whole = Vec::new();
    // The runs it goes on from grow to its first and last corners.
    for (port, first) in [(&a, true), (&b, false)] {
        let Some((id, end)) = port.run else { continue };
        whole.push(id);
        if path.len() < 2 {
            continue;
        }
        let corner = if first {
            path.remove(0);
            path[0]
        } else {
            path.pop();
            path[path.len() - 1]
        };
        let m = s.model_mut();
        let base = m.elements.get(id).and_then(Element::run).map_or(0.0, |r| m.elevation(r.level));
        let shift = {
            // From its centre line to the line its heights are of.
            let e = m.elements.get(id);
            e.and_then(|e| Some((e.run()?, m.run_geom(e)?))).map_or(0.0, |(r, g)| base + r.offset - g.a[2])
        };
        if let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) {
            let z = thousandth(corner[2] - base + shift);
            let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
            let (z0, z1) = if end { (z0, z) } else { (z, z1) };
            if end {
                r.end = micron(flat(corner));
            } else {
                r.start = micron(flat(corner));
            }
            r.offset = z0;
            r.end_offset = ((z1 - z0).abs() > 1e-6).then_some(z1);
            r.imported = None;
        }
    }
    let mut made = Vec::new();
    for w in path.windows(2) {
        let mut q = json!({"points": [[w[0][0], w[0][1]], [w[1][0], w[1][1]]], "level": level, "offset": hundredth(w[0][2] - elevation),
            "end_offset": hundredth(w[1][2] - elevation), "justify": "centre"});
        if let Some(t) = &type_name {
            q["type"] = json!(t);
        }
        if let Some(r) = &like {
            q["system"] = json!(r.system);
        }
        made.extend(ids_in(&chain(s, &q, kind)?));
    }
    if let Some(i) = like.and_then(|r| r.insulation) {
        for id in &made {
            if let Some(r) = s.model_mut().elements.get_mut(*id).and_then(Element::run_mut) {
                r.insulation = Some(i.clone());
            }
        }
    }
    let joined: Vec<Id> = whole.into_iter().chain(made.iter().copied()).collect();
    let placed = crate::fittings::place(s, &joined, &crate::fittings::Options { unions: true, ..Default::default() })?;
    Ok(json!({"ids": made, "fittings": placed.fittings, "notes": placed.notes}))
}

pub(super) fn lay_out(s: &mut Session, p: &Value) -> R {
    let c = "lay_out";
    only(c, p, &["family", "type", "room", "rooms", "boundary", "level", "rows", "columns", "spacing", "offset", "angle", "group"])?;
    let m = &s.model;
    let family = string(c, p, "family")?.ok_or_else(|| bad(c, "`family` is required"))?;
    if let Some(rooms) = p.get("rooms").filter(|v| !v.is_null()) {
        let rooms = rooms
            .as_array()
            .filter(|a| (1..=1000).contains(&a.len()))
            .ok_or_else(|| bad(c, "`rooms` is a list of 1 to 1000 rooms' ids"))?;
        let mut made = Vec::new();
        for room in rooms {
            let mut q = p.clone();
            q["rooms"] = Value::Null;
            q["group"] = Value::Null;
            q["room"] = room.clone();
            made.extend(ids_in(&lay_out(s, &q)?));
            if made.len() > MOST {
                return Err(bad(c, format!("that is more than {MOST} elements")));
            }
        }
        return grouped(s, c, p, made);
    }
    let (ring, level) = if absent(p.get("room")) {
        if absent(p.get("boundary")) {
            return Err(bad(c, "give the `room` or the `rooms` to lay it out in, or a `boundary`"));
        }
        (points(c, p, "boundary")?, level_param(c, m, p, "level")?)
    } else {
        let id = element_id(c, m, p.get("room").unwrap_or(&Value::Null))?;
        let Some(Element::Room(r)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a room"))) };
        (m.room_outline(r).0, r.level)
    };
    if ring.len() < 3 || geom::area(&ring).abs() < 1.0 {
        return Err(bad(c, "there is no area to lay it out in: a room needs walls all round it, a `boundary` 3 points or more"));
    }
    let angle = match angle_param(c, p, "angle")? {
        Some(a) => a,
        None => geom::ring_edges(&ring).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1))).map_or(0.0, |(a, b)| {
            // Along its longest side, the way nearest east.
            let a = (b.1 - a.1).atan2(b.0 - a.0).to_degrees().rem_euclid(180.0);
            if a > 90.0 { a - 180.0 } else { a }
        }),
    };
    let u = crate::model::heading(angle);
    let v = u.perp();
    let span = |w: P2| ring.iter().map(|q| q.dot(w)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let ((x0, x1), (y0, y1)) = (span(u), span(v));
    let spacing = within(c, p, "spacing", 3000.0, 50.0, 100_000.0)?;
    let fits = |l: f64| ((l / spacing - 1e-6).ceil().max(1.0) as usize).min(10_000);
    let columns = if absent(p.get("columns")) { fits(x1 - x0) } else { count(c, p, "columns", 1, 1, 1000)? };
    let rows = if absent(p.get("rows")) { fits(y1 - y0) } else { count(c, p, "rows", 1, 1, 1000)? };
    if rows * columns > MOST {
        return Err(bad(c, format!("{rows} rows of {columns} are more than {MOST}")));
    }
    // Each in the middle of its share: half as far from the walls as from one another.
    let (dx, dy) = ((x1 - x0) / columns as f64, (y1 - y0) / rows as f64);
    let mut made = Vec::new();
    for j in 0..rows {
        for i in 0..columns {
            let at = u * (x0 + dx * (i as f64 + 0.5)) + v * (y0 + dy * (j as f64 + 0.5));
            if !geom::contains(&ring, at) {
                continue;
            }
            let mut q = json!({"family": family, "at": [hundredth(at.0), hundredth(at.1)], "level": level, "angle": angle});
            for k in ["type", "offset"] {
                if let Some(x) = p.get(k) {
                    q[k] = x.clone();
                }
            }
            made.extend(work_plane::component(s, &q)?["id"].as_u64());
        }
    }
    if made.is_empty() {
        return Err(bad(c, "none of the places is inside: use more `rows` and `columns`"));
    }
    let mut out = grouped(s, c, p, made)?;
    out["rows"] = json!(rows);
    out["columns"] = json!(columns);
    out["spacing"] = json!([hundredth(dx), hundredth(dy)]);
    Ok(out)
}

/// The grids `grids` names, or all: each with its ends.
fn grid_lines(c: &str, m: &Model, p: &Value) -> Result<Vec<(Id, P2, P2)>, String> {
    let line = |id: Id| match m.elements.get(id) {
        Some(Element::Grid(g)) => Some((id, g.start, g.end)),
        _ => None,
    };
    let out: Vec<(Id, P2, P2)> = match p.get("grids") {
        None | Some(Value::Null) => m.elements.iter().filter_map(|(id, _)| line(*id)).collect(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|v| {
                let id = element_id(c, m, v)?;
                line(id).ok_or_else(|| bad(c, format!("{id} isn't a grid")))
            })
            .collect::<Result<_, String>>()?,
        Some(_) => return Err(bad(c, "`grids` is a list of grids' ids")),
    };
    if out.is_empty() || out.len() > 1000 {
        return Err(bad(c, format!("it takes 1 to 1000 grids, not {}", out.len())));
    }
    Ok(out)
}

/// The columns that stand at `level`: where each is.
fn columns_on(m: &Model, level: Guid) -> Vec<P2> {
    let z = m.elevation(level);
    m.elements
        .values()
        .filter(|e| e.category() != "footing")
        .filter_map(Element::column)
        .filter(|k| k.level == level || (m.column_own_base(k) < z + 1.0 && m.column_own_top(k) > z - 1.0))
        .map(|k| k.at)
        .collect()
}

pub(super) fn columns_at_grids(s: &mut Session, p: &Value) -> R {
    let c = "columns_at_grids";
    let own = ["grids", "architectural", "group"];
    let theirs = ["type", "angle", "level", "top_level", "top_offset", "height", "base_offset"];
    only(c, p, &own.iter().chain(&theirs).copied().collect::<Vec<_>>())?;
    let grids = grid_lines(c, &s.model, p)?;
    let level = level_param(c, &s.model, p, "level")?;
    let there: Vec<P2> = s
        .model
        .elements
        .values()
        .filter(|e| e.category() != "footing")
        .filter_map(Element::column)
        .filter(|k| k.level == level)
        .map(|k| k.at)
        .collect();
    let mut at: Vec<(P2, f64)> = Vec::new();
    let mut standing = 0;
    for (i, (_, a, b)) in grids.iter().enumerate() {
        for (_, d, e) in &grids[i + 1..] {
            let Some(q) = cross_at(*a, *b, *d, *e) else { continue };
            if at.iter().any(|(o, _)| o.dist(q) < 1.0) {
                continue;
            }
            if there.iter().any(|o| o.dist(q) < 1.0) {
                standing += 1;
                continue;
            }
            // Turned with its grids, by less than a quarter turn.
            let turn = ((*b - *a).1).atan2((*b - *a).0).to_degrees().rem_euclid(90.0);
            at.push((micron(q), hundredth(if turn > 45.0 { turn - 90.0 } else { turn })));
        }
    }
    if at.is_empty() {
        return Err(bad(c, if standing > 0 { "a column stands at every crossing already" } else { "none of the grids cross" }));
    }
    if at.len() > MOST {
        return Err(bad(c, format!("{} crossings are more than {MOST}", at.len())));
    }
    let plain = flag(c, p, "architectural")?;
    let mut made = Vec::new();
    for (q, turn) in at {
        let mut k = json!({"at": [q.0, q.1], "angle": turn});
        for key in theirs {
            if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
                k[key] = v.clone();
            }
        }
        k["level"] = json!(level);
        let done = if plain { column(s, &k)? } else { structural_column(s, &k)? };
        made.extend(done["id"].as_u64());
    }
    let mut out = grouped(s, c, p, made)?;
    out["standing"] = json!(standing);
    Ok(out)
}

pub(super) fn beams_on_grids(s: &mut Session, p: &Value) -> R {
    let c = "beams_on_grids";
    only(c, p, &["grids", "type", "level", "offset", "justify", "group"])?;
    let m = &s.model;
    let grids = grid_lines(c, m, p)?;
    let level = level_param(c, m, p, "level")?;
    let columns = columns_on(m, level);
    let offset = num(c, p, "offset")?.unwrap_or(0.0);
    let there: Vec<(P2, P2)> = m
        .elements
        .values()
        .filter(|e| e.category() == "beam")
        .filter_map(Element::run)
        .filter(|r| r.level == level && (r.offset - offset).abs() < 1.0)
        .map(|r| (r.start, r.end))
        .collect();
    let mut spans: Vec<(P2, P2)> = Vec::new();
    let mut standing = 0;
    for (_, a, b) in &grids {
        let u = (*b - *a).unit();
        let mut on: Vec<(f64, P2)> = columns
            .iter()
            .filter(|q| geom::dist_to_segment(**q, *a, *b) < 50.0)
            .map(|q| {
                let t = (*q - *a).dot(u);
                (t, micron(*a + u * t))
            })
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        on.dedup_by(|x, y| (x.0 - y.0).abs() < 1.0);
        for w in on.windows(2) {
            let (x, y) = (w[0].1, w[1].1);
            let is = |r: &(P2, P2)| (r.0.dist(x) < 50.0 && r.1.dist(y) < 50.0) || (r.0.dist(y) < 50.0 && r.1.dist(x) < 50.0);
            if there.iter().any(is) {
                standing += 1;
            } else if !spans.iter().any(is) {
                spans.push((x, y));
            }
        }
    }
    if spans.is_empty() {
        let why = if standing > 0 {
            "a beam spans between every two columns already"
        } else {
            "no grid has two columns on it: place them with `columns_at_grids`"
        };
        return Err(bad(c, why));
    }
    if spans.len() > MOST {
        return Err(bad(c, format!("{} beams are more than {MOST}", spans.len())));
    }
    let mut made = Vec::new();
    for (a, b) in spans {
        let mut q = json!({"points": [[a.0, a.1], [b.0, b.1]], "level": level, "offset": offset});
        for k in ["type", "justify"] {
            if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                q[k] = v.clone();
            }
        }
        made.extend(ids_in(&chain(s, &q, "beam")?));
    }
    let mut out = grouped(s, c, p, made)?;
    out["standing"] = json!(standing);
    Ok(out)
}

/// The most points a graded region's outline has once its long edges are divided.
const MAX_GRADED: usize = 400;

/// Whether two edges of `ring` that aren't neighbours cross.
fn tangled(ring: &[P2]) -> bool {
    let edges: Vec<(P2, P2)> = geom::ring_edges(ring).collect();
    edges.iter().enumerate().any(|(i, e)| edges.iter().skip(i + 2).any(|f| cross(*e, *f)))
}

/// Whether segments `a` and `b` cross, ends touching not counted.
fn cross((a, b): (P2, P2), (p, q): (P2, P2)) -> bool {
    (p - a).cross(b - a) * (q - a).cross(b - a) < 0.0 && (a - p).cross(q - p) * (b - p).cross(q - p) < 0.0
}

/// Graded Region: toposolid `id` levelled inside `boundary`, and its ground met again at `slope` round it.
pub(super) fn graded_region(s: &mut Session, p: &Value) -> R {
    let c = "graded_region";
    only(c, p, &["id", "boundary", "elevation", "slope", "floor", "group"])?;
    let key = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the toposolid to grade, is required"))?;
    let m = &s.model;
    let id = m.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a toposolid"))) };
    let ground = m.toposolid_as_floor(t);
    let before = m.toposolid_volume(t);
    let base = m.elevation(t.level) + t.offset;
    let z = num(c, p, "elevation")?.ok_or_else(|| bad(c, "`elevation`, the pad's height in the project, is required"))?;
    if !z.is_finite() || z.abs() > MAX_COORD {
        return Err(bad(c, format!("`elevation` is a height in mm, not {z}")));
    }
    let slope = within(c, p, "slope", 45.0, 5.0, 85.0)?;
    let rise = slope.to_radians().tan();
    let mut pad = ring(points(c, p, "boundary")?);
    if geom::area(&pad) < 0.0 {
        pad.reverse();
    }
    if pad.len() < 3 || geom::area(&pad) < 1.0 {
        return Err(bad(c, "`boundary` is the pad's outline: three points or more round an area"));
    }
    if let Some(q) = pad.iter().find(|q| !geom::contains(&ground.boundary, **q)) {
        return Err(bad(c, format!("the pad's corner ({:.0}, {:.0}) is off toposolid {id}", q.0, q.1)));
    }
    // Its long edges in parts, for the foot of its banks to follow the ground.
    let out = geom::grow(&pad, 1.0);
    let part = (geom::ring_edges(&pad).map(|(a, b)| a.dist(b)).sum::<f64>() / 200.0).max(2000.0);
    let mut inner: Vec<(P2, P2)> = Vec::new();
    for (i, (a, b)) in geom::ring_edges(&pad).enumerate() {
        let corner = out.get(i).copied().unwrap_or(a) - a;
        inner.push((a, corner));
        let n = (a.dist(b) / part).ceil().clamp(1.0, MAX_GRADED as f64) as usize;
        let away = (b - a).unit().perp() * -1.0;
        inner.extend((1..n).map(|k| (a + (b - a) * (k as f64 / n as f64), away)));
    }
    if inner.len() > MAX_GRADED {
        return Err(bad(c, format!("the pad's outline comes to {} points; up to {MAX_GRADED}", inner.len())));
    }
    let faces = m.floor_faces(&ground);
    let top = m.floor_top(&ground);
    let height = |q: P2| {
        let near = |r: &[P2]| geom::contains(r, q) || geom::ring_edges(r).any(|(a, b)| geom::dist_to_segment(q, a, b) <= TOL);
        faces.iter().find(|(r, _)| near(r)).map_or_else(|| top.at(q), |(_, plane)| plane.at(q))
    };
    // How far out each point's bank meets the ground: never nearer than a hand, so the bank's top and foot stay apart.
    const LEAST: f64 = 100.0;
    let mut foot = Vec::with_capacity(inner.len());
    for (q, way) in &inner {
        let gap = |d: f64| (height(*q + *way * d) - z).abs() - d * rise;
        let (mut lo, mut hi) = (LEAST, LEAST);
        while gap(hi) > 0.0 {
            lo = hi;
            hi *= 1.5;
            if !geom::contains(&ground.boundary, *q + *way * hi) {
                return Err(bad(
                    c,
                    format!(
                        "the bank at ({:.0}, {:.0}) runs off the toposolid before it meets the ground: a steeper `slope`, or the pad further in",
                        q.0, q.1
                    ),
                ));
            }
        }
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if gap(mid) > 0.0 { lo = mid } else { hi = mid }
        }
        let at = *q + *way * hi;
        if !geom::contains(&ground.boundary, at) {
            return Err(bad(c, format!("the bank at ({:.0}, {:.0}) runs off the toposolid: put the pad further in", q.0, q.1)));
        }
        foot.push(P2(thousandth(at.0), thousandth(at.1)));
    }
    if tangled(&foot) {
        return Err(bad(c, "the banks run into one another in a corner of the pad: a steeper `slope`, or an outline without the notch"));
    }
    let point = |at: P2, h: f64| crate::model::ShapePoint { at, z: thousandth(h - base), ..Default::default() };
    // What was shaped inside goes; a line through it does too, its ends outside staying.
    let clear = |q: P2| !geom::contains(&foot, q) && geom::ring_edges(&foot).all(|(a, b)| geom::dist_to_segment(q, a, b) > TOL);
    let crosses = |a: P2, b: P2| !clear(a) || !clear(b) || geom::ring_edges(&foot).any(|e| cross((a, b), e));
    let mut shape = crate::model::Shape {
        points: ground.shape.points.iter().filter(|x| clear(x.at)).cloned().collect(),
        lines: ground.shape.lines.iter().filter(|l| !crosses(l.a, l.b)).cloned().collect(),
    };
    let rim: Vec<P2> = inner.iter().map(|(q, _)| *q).collect();
    shape.points.extend(rim.iter().map(|q| point(*q, z)));
    shape.points.extend(foot.iter().map(|q| point(*q, height(*q))));
    for loops in [&rim, &foot] {
        shape.lines.extend(geom::ring_edges(loops).map(|(a, b)| crate::model::SplitLine { a, b, ..Default::default() }));
    }
    put_shape(s, id, shape);
    let m = &s.model;
    let after = match m.elements.get(id) {
        Some(Element::Toposolid(t)) => m.toposolid_volume(t),
        _ => before,
    };
    let reach = rim.iter().zip(&foot).map(|(a, b)| a.dist(*b)).fold(0.0, f64::max);
    let mut out = json!({"id": id, "area_m2": m2(geom::area(&pad)), "net_m3": (after - before) / 1e9, "banks_to": reach.round()});
    // A building's pad: a floor that stands on the levelled ground.
    if !absent(p.get("floor")) {
        let kind = string(c, p, "floor")?.unwrap_or_default();
        let level = level_param(c, &s.model, p, "level")?;
        let mut q = json!({"boundary": pad.iter().map(|q| [q.0, q.1]).collect::<Vec<_>>(), "level": level, "offset": 0});
        if !kind.is_empty() {
            q["type"] = json!(kind);
        }
        let made = floor(s, &q)?;
        let made: Vec<Id> = made["id"].as_u64().into_iter().chain(ids_in(&made)).collect();
        let deep = made.first().map_or(0.0, |i| match s.model.elements.get(*i) {
            Some(Element::Floor(f)) => s.model.floor_depth(f),
            _ => 0.0,
        });
        let top = z + deep - s.model.elevation(level);
        modify(s, &json!({"ids": made, "offset": hundredth(top)}))?;
        out["floor"] = json!(made.first());
    }
    Ok(out)
}

/// Soffits: a ceiling under the eaves of each roof, from its walls out to its edge.
pub(super) fn soffit(s: &mut Session, p: &Value) -> R {
    let c = "soffit";
    only(c, p, &["ids", "id", "type", "drop"])?;
    let m = &s.model;
    let type_name = type_param(c, p, m, "ceiling")?;
    let thickness = m.types.ceiling.get(&type_name).ok_or_else(|| bad(c, format!("no ceiling type `{type_name}`")))?.thickness;
    let drop = within(c, p, "drop", 0.0, 0.0, 10_000.0)?;
    let ids = ids_param(c, m, p)?;
    let mut new = Vec::new();
    let mut notes = Vec::new();
    for id in ids {
        let Some(Element::Roof(r)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a roof"))) };
        if r.extrusion.is_some() {
            return Err(bad(c, format!("{id} is an extruded roof: a soffit goes under the eaves of a roof by footprint")));
        }
        if r.overhang < 10.0 {
            return Err(bad(c, format!("roof {id} has no overhang for a soffit to go under: `modify` its `overhang`")));
        }
        let mut boundary = r.boundary.clone();
        if geom::area(&boundary) < 0.0 {
            boundary.reverse();
        }
        let walls = geom::grow(&boundary, -r.overhang);
        if tangled(&walls) || geom::area(&walls) <= 0.0 {
            return Err(bad(c, format!("roof {id}'s overhang leaves no walls inside it")));
        }
        if !r.courtyards.is_empty() {
            notes.push(format!("{id}: none round its courtyards"));
        }
        if r.gable || !r.gables.is_empty() {
            notes.push(format!("{id}: level under its gables too, not up their slopes"));
        }
        let offset = thousandth(m.roof_eave_height(r) - m.elevation(r.level) - thickness - drop);
        new.push(Ceiling {
            type_name: type_name.clone(),
            level: r.level,
            boundary,
            openings: vec![walls],
            offset,
            sketch: Vec::new(),
            params: Default::default(),
            imported: None,
        });
    }
    let m = s.model_mut();
    let ids: Vec<Id> = new.into_iter().map(|x| m.insert(Element::Ceiling(x))).collect();
    Ok(json!({"ids": ids, "notes": notes}))
}

pub(super) fn route_around(s: &mut Session, p: &Value) -> R {
    let c = "route_around";
    only(c, p, &["id", "around", "at", "length", "by", "side", "clearance", "angle"])?;
    let id = element_id(c, &s.model, p.get("id").unwrap_or(&Value::Null))?;
    refuse_pinned(c, &s.model, &[id], "change")?;
    let m = &s.model;
    let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
    let (category, Some(r), Some(g)) = (e.category(), e.run().cloned(), m.run_geom(e)) else {
        return Err(bad(c, format!("{id} isn't a pipe, a duct, a conduit or a cable tray")));
    };
    if !SERVICES.contains(&category) {
        return Err(bad(c, format!("{id} is a {category}, not a pipe, a duct, a conduit or a cable tray")));
    }
    if g.vertical() {
        return Err(bad(c, format!("{id} is upright: only a level or a sloped run goes round something")));
    }
    let l = g.length();
    let u = unit(sub(g.b, g.a)).ok_or_else(|| bad(c, format!("{id} has no length")))?;
    let left = unit([-u[1], u[0], 0.0]).unwrap_or([0.0, 1.0, 0.0]);
    let up = crate::view3d::cross(u, left);
    let clearance = within(c, p, "clearance", 50.0, 0.0, 10_000.0)?;
    let angle = within(c, p, "angle", 45.0, 15.0, 90.0)?.to_radians();
    let wrap = r.insulation.as_ref().map_or(0.0, |i| i.thickness);
    let (wide, high) = (g.width / 2.0 + wrap, (if g.round { g.width } else { g.depth }) / 2.0 + wrap);
    // What it goes round, along the run, to its left and up from it.
    let side = choice(c, p, "side", &["auto", "over", "under", "left", "right"], "auto")?;
    let ways = [("over", up, high), ("under", mul(up, -1.0), high), ("left", left, wide), ("right", mul(left, -1.0), wide)];
    let (span, way, by) = if absent(p.get("around")) {
        let at = point_req(c, p, "at")?;
        let mid = (at - flat(g.a)).dot(P2(u[0], u[1]).unit()) * l / g.plan_length();
        let half = within(c, p, "length", 1000.0, 0.0, MAX_COORD)? / 2.0;
        let by = num(c, p, "by")?.ok_or_else(|| bad(c, "give what it goes `around`, or `at` and how far it goes `by`"))?;
        if !by.is_finite() || !(1.0..=100_000.0).contains(&by.abs()) {
            return Err(bad(c, "`by` is how far aside it goes, 1 to 100000 mm"));
        }
        let (_, d, _) = ways.iter().find(|w| w.0 == side).copied().unwrap_or(ways[0]);
        ((mid - half, mid + half), if by < 0.0 { mul(d, -1.0) } else { d }, by.abs())
    } else {
        let around: Vec<Id> = match p.get("around") {
            Some(Value::Array(a)) => a.iter().map(|v| element_id(c, m, v)).collect::<Result<_, _>>()?,
            v => vec![element_id(c, m, v.unwrap_or(&Value::Null))?],
        };
        let mut span = (f64::INFINITY, f64::NEG_INFINITY);
        let mut past = [f64::NEG_INFINITY; 4];
        for x in around {
            if x == id {
                return Err(bad(c, "a run doesn't go round itself"));
            }
            for q in crate::view3d::element_triangles(m, x).into_iter().flat_map(|(t, _)| t) {
                let d = sub(q, g.a);
                span = (span.0.min(dot(d, u)), span.1.max(dot(d, u)));
                for (k, w) in ways.iter().enumerate() {
                    past[k] = past[k].max(dot(d, w.1));
                }
            }
        }
        if !span.0.is_finite() {
            return Err(bad(c, "what it goes `around` has no solid"));
        }
        // As far as it takes to clear it; left to itself, over or under, whichever is less.
        let of = |k: usize| past[k] + clearance + ways[k].2;
        let k = match side {
            "auto" => usize::from(of(1) < of(0)),
            s => ways.iter().position(|w| w.0 == s).unwrap_or(0),
        };
        if past[k] + clearance + ways[k].2 <= TOL || ways.iter().zip(past).any(|(w, x)| x < -w.2 - clearance) {
            return Err(bad(c, format!("{id} clears it by {} mm already", hundredth(clearance))));
        }
        ((span.0 - clearance, span.1 + clearance), ways[k].1, of(k))
    };
    // Room for the bends: between the two of a leg, and past what it goes round.
    let sideways = way[2].abs() < 0.5;
    let across = if sideways || g.round { g.width } else { g.depth };
    let reach = across * if category == "conduit" { 4.0 } else { 1.5 } * (angle / 2.0).tan();
    let by = by.max((2.0 * reach + 5.0) * angle.sin()).ceil();
    let run = if angle > 1.57 { 0.0 } else { by / angle.tan() };
    let grow = (across / 2.0 + wrap) * (angle / 2.0).tan() + reach;
    let (s2, s3) = (span.0 - grow, span.1 + grow);
    let (s1, s4) = (s2 - run, s3 + run);
    if s1 < reach + 1.0 || s4 > l - reach - 1.0 {
        return Err(bad(
            c,
            format!(
                "{id} has no room for the bends: it needs {} mm of it, from {} to {} mm along it",
                (s4 - s1).round(),
                s1.round(),
                s4.round()
            ),
        ));
    }
    let at = |along: f64, aside: f64| add(add(g.a, mul(u, along)), mul(way, aside));
    let [p1, p2, p3, p4] = [at(s1, 0.0), at(s2, by), at(s3, by), at(s4, 0.0)];
    let cut = |s: &mut Session, id: Id, q: P3| -> Result<Id, String> {
        ids_in(&split(s, &json!({"id": id, "at": [q[0], q[1]]}))?).get(1).copied().ok_or_else(|| bad(c, "it didn't split"))
    };
    let middle = cut(s, id, p1)?;
    let end = cut(s, middle, p4)?;
    let base = s.model.elevation(r.level);
    let turn = u[1].atan2(u[0]).to_degrees() + 90.0;
    let m = s.model_mut();
    let Some(like) = m.elements.get(middle).cloned() else { return Err(bad(c, "it didn't split")) };
    let place = |e: &mut Element, a: P3, b: P3| {
        if let Some(r) = e.run_mut() {
            (r.start, r.end) = (micron(flat(a)), micron(flat(b)));
            let (z0, z1) = (thousandth(a[2] - base), thousandth(b[2] - base));
            r.offset = z0;
            r.end_offset = ((z1 - z0).abs() > 1e-6).then_some(z1);
            r.justify = crate::model::Justify::Centre;
            r.imported = None;
            if flat(a).dist(flat(b)) < TOL {
                (r.end, r.angle) = (r.start, turn);
            }
        }
    };
    let mut made = Vec::new();
    for (a, b) in [(p1, p2), (p3, p4)] {
        let mut e = like.clone();
        place(&mut e, a, b);
        made.push(m.insert(e));
    }
    if let Some(e) = m.elements.get_mut(middle) {
        place(e, p2, p3);
    }
    let ids = vec![id, made[0], middle, made[1], end];
    let placed = crate::fittings::place(s, &ids, &crate::fittings::Options::default())?;
    Ok(json!({"ids": ids, "by": by, "fittings": placed.fittings, "notes": placed.notes}))
}

pub(super) fn pile_cap(s: &mut Session, p: &Value) -> R {
    let c = "pile_cap";
    only(
        c,
        p,
        &["at", "level", "rows", "columns", "spacing", "diameter", "length", "thickness", "edge", "offset", "angle", "material", "group"],
    )?;
    let level = level_param(c, &s.model, p, "level")?;
    let at = point_req(c, p, "at")?;
    let (rows, columns) = (count(c, p, "rows", 2, 1, 20)?, count(c, p, "columns", 2, 1, 20)?);
    let d = within(c, p, "diameter", 400.0, 50.0, 5000.0)?;
    let spacing = within(c, p, "spacing", 3.0 * d, d, 50_000.0)?;
    let length = within(c, p, "length", 10_000.0, 100.0, 200_000.0)?;
    let thickness = within(c, p, "thickness", 800.0, 50.0, 10_000.0)?;
    let edge = within(c, p, "edge", 150.0, 0.0, 5000.0)?;
    let offset = within(c, p, "offset", 0.0, -MAX_COORD, MAX_COORD)?;
    let angle = angle_param(c, p, "angle")?.unwrap_or(0.0);
    let material = string(c, p, "material")?.unwrap_or_default();
    if !material.is_empty() && !s.model.materials.contains_key(&material) {
        return Err(bad(c, format!("there's no material `{material}`")));
    }
    let side = |n: usize| (n - 1) as f64 * spacing + d + 2.0 * edge;
    let (w, h) = (side(columns), side(rows));
    let kind = format!("Pile Cap {} x {}", hundredth(w), hundredth(h));
    if !s.model.types.footing.contains_key(&kind) {
        edit_type(s, &json!({"category": "footing", "name": kind, "width": hundredth(w), "depth": hundredth(h)}))?;
    }
    let cap =
        footing(s, &json!({"at": [at.0, at.1], "type": kind, "level": level, "offset": offset, "thickness": thickness, "angle": angle}))?;
    let mut ids: Vec<Id> = cap["id"].as_u64().into_iter().collect();
    let ux = P2(angle.to_radians().cos(), angle.to_radians().sin());
    let turned = |x: f64, y: f64| at + ux * x + ux.perp() * y;
    let pile = crate::made::pile(s, d, length, &material).map_err(|e| bad(c, e))?;
    for i in 0..rows {
        for j in 0..columns {
            let q = turned((j as f64 - (columns - 1) as f64 / 2.0) * spacing, (i as f64 - (rows - 1) as f64 / 2.0) * spacing);
            // Its head 75 mm in the cap.
            let head = offset - thickness + 75.0_f64.min(thickness / 2.0);
            let k = component_cmd(s, &json!({"family": pile, "at": [q.0, q.1], "level": level, "offset": hundredth(head)}))?;
            ids.extend(k["id"].as_u64());
        }
    }
    let mut out = grouped(s, c, p, ids)?;
    out["piles"] = json!(rows * columns);
    Ok(out)
}

/// The structural columns told, or every one that stands on something of its own.
fn feet(c: &str, m: &Model, p: &Value) -> Result<Vec<Id>, String> {
    let given = !absent(p.get("ids")) || !absent(p.get("id"));
    let from: Vec<Id> = if given { ids_param(c, m, p)? } else { m.elements.keys().copied().collect() };
    let out: Vec<Id> = from.into_iter().filter(|i| matches!(m.elements.get(*i), Some(Element::StructuralColumn(_)))).collect();
    if out.is_empty() {
        return Err(bad(c, if given { "`ids` are structural columns" } else { "the project has no structural columns" }));
    }
    if out.len() > MOST {
        return Err(bad(c, format!("{} columns are more than {MOST}: pick some", out.len())));
    }
    Ok(out)
}

/// Footings at Columns: an isolated footing under each structural column that has none.
pub(super) fn footings_at_columns(s: &mut Session, p: &Value) -> R {
    let c = "footings_at_columns";
    only(c, p, &["ids", "id", "type", "thickness", "group"])?;
    let feet = feet(c, &s.model, p)?;
    let kind = string(c, p, "type")?;
    let thickness = within(c, p, "thickness", 400.0, 50.0, 10_000.0)?;
    let m = &s.model;
    let there: Vec<(P2, f64, f64)> = m
        .elements
        .values()
        .filter(|e| e.category() == "footing")
        .filter_map(|e| Some((e.column()?.at, m.column_span(e))))
        .map(|(at, (a, b))| (at, a, b))
        .collect();
    let mut plan: Vec<(P2, f64, f64, Guid)> = Vec::new();
    let (mut standing, mut notes): (usize, Vec<String>) = (0, Vec::new());
    for id in feet {
        let Some(e) = m.elements.get(id) else { continue };
        let Some(k) = e.column() else { continue };
        let (z, _) = m.column_span(e);
        // One on another column's head needs none, nor does one with a footing under it.
        let on_column = m.elements.iter().any(|(i, o)| {
            *i != id
                && matches!(o, Element::StructuralColumn(_))
                && o.column().is_some_and(|o| o.at.dist(k.at) < 50.0)
                && m.column_span(o).0 < z - 1.0
                && m.column_span(o).1 > z - 50.0
        });
        let founded = there.iter().any(|(at, a, b)| at.dist(k.at) < 50.0 && *a < z + 1.0 && *b > z - 50.0);
        if on_column || founded || plan.iter().any(|o| o.0.dist(k.at) < 50.0 && (o.1 - z).abs() < 50.0) {
            standing += 1;
        } else if k.attach_base.is_some() {
            notes.push(format!("{id} stands on what its base is attached to: it gets no footing"));
        } else {
            plan.push((k.at, z, k.angle, k.level));
        }
    }
    let mut made = Vec::new();
    for (at, z, angle, level) in plan {
        let offset = hundredth(z - s.model.elevation(level));
        let mut q = json!({"at": [at.0, at.1], "level": level, "offset": offset, "thickness": thickness, "angle": angle});
        if let Some(k) = &kind {
            q["type"] = json!(k);
        }
        made.extend(footing(s, &q)?["id"].as_u64());
    }
    let mut out = grouped(s, c, p, made)?;
    out["standing"] = json!(standing);
    out["notes"] = json!(notes);
    Ok(out)
}

/// Base Plates: a plate with anchor bolts under each structural column, which starts on top of it.
pub(super) fn base_plate(s: &mut Session, p: &Value) -> R {
    let c = "base_plate";
    only(c, p, &["ids", "id", "thickness", "edge", "bolts", "diameter", "material"])?;
    let feet = feet(c, &s.model, p)?;
    refuse_pinned(c, &s.model, &feet, "raised onto a plate")?;
    let thickness = within(c, p, "thickness", 25.0, 5.0, 500.0)?;
    let d = within(c, p, "diameter", 20.0, 5.0, 200.0)?;
    let edge = within(c, p, "edge", 100.0, 0.0, 2000.0)?;
    let bolts = count(c, p, "bolts", 4, 0, 8)?;
    if ![0, 4, 8].contains(&bolts) {
        return Err(bad(c, "`bolts` is 0, 4 or 8"));
    }
    if bolts > 0 && edge < 3.0 * d {
        return Err(bad(c, format!("bolts of {d} mm need an `edge` of {} mm or more round the column", 3.0 * d)));
    }
    let material = string(c, p, "material")?.unwrap_or_else(|| if s.model.materials.contains_key("Metal") { "Metal" } else { "" }.into());
    if !material.is_empty() && !s.model.materials.contains_key(&material) {
        return Err(bad(c, format!("there's no material `{material}`")));
    }
    let (mut made, mut standing, mut notes) = (Vec::new(), 0, Vec::new());
    for id in feet {
        let m = &s.model;
        let Some(e) = m.elements.get(id) else { continue };
        let (Some(k), Some(t)) = (e.column().cloned(), m.column_type(e)) else { continue };
        let (w, h) = (t.width, if t.round { t.width } else { t.depth });
        let (z0, z1) = m.column_span(e);
        let plated = m.elements.values().any(|o| match o {
            Element::Component(o) => {
                o.family.starts_with("Base Plate ") && o.at.dist(k.at) < 1.0 && (m.elevation(o.level) + o.offset - z0).abs() < 501.0
            }
            _ => false,
        });
        if plated {
            standing += 1;
            continue;
        }
        if k.attach_base.is_some() || z1 - z0 <= thickness + 1.0 {
            notes.push(format!("{id}: its base is attached, or it is too short to stand on a plate"));
            continue;
        }
        let family = crate::made::base_plate(s, [w + 2.0 * edge, h + 2.0 * edge, thickness], bolts, d, &material).map_err(|e| bad(c, e))?;
        let done = component_cmd(
            s,
            &json!({"family": family, "at": [k.at.0, k.at.1], "level": k.level, "offset": hundredth(k.base_offset), "angle": k.angle}),
        )?;
        made.extend(done["id"].as_u64());
        // The column starts on the plate, its head where it was.
        if let Some(col) = s.model_mut().elements.get_mut(id).and_then(Element::column_mut) {
            col.base_offset = hundredth(col.base_offset + thickness);
            if col.top_level.is_none() {
                col.height = hundredth(col.height - thickness);
            }
        }
    }
    Ok(json!({"ids": made, "standing": standing, "notes": notes}))
}
