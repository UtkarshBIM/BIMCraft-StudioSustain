//! The handles what is selected has in a 3D view, as a section box's faces have theirs: a slab's, a roof's, the ground's, a mass's or
//! a drawn form's corners, sides and height; a railing's or a sweep's points; a component's place; the wall's two ends, an arrow on
//! its top and one under its base, and on a curtain wall a point on each line of its grid; a stair's grips; a column's place, and its two arrows; a scope box's arrow out of each of its six faces, which
//! pushes or pulls that face. Where each stands, what a drag to a new place is as a
//! command, and how the element would stand meanwhile are here, for any front end; a top or a base attached to a roof or a floor
//! follows that and has no arrow. Heights land on a level within reach ([`settled`]).

use serde_json::{Value, json};

use crate::geom::P2;
use crate::groups::Placement;
use crate::made::{Made, Solid};
use crate::model::{Column, Element, Id, Model, Wall};
use crate::view3d::P3;
use crate::walls::{self, Axis};

/// What a drag from it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// A wall's start, moved over the level at its height.
    Start,
    /// A wall's end.
    End,
    /// A column's place in plan.
    Place,
    /// Its top, up or down.
    Top,
    /// Its base, up or down.
    Base,
    /// A scope box's side over edge `k` of its outline, pushed in or pulled out square to itself.
    Face(usize),
    /// A run's start raised or lowered: an arrow over that end.
    StartHeight,
    /// A run's end raised or lowered.
    EndHeight,
    /// Corner `k` of an outline (a slab's, a roof's, the ground's, a mass's, a form's), or point `k` of the path of a railing or a form.
    Vertex(usize),
    /// Point `k` of a form's path raised or lowered.
    Rise(usize),
    /// A blend's top, moved over its foot: a slanted column's head.
    Head,
    /// Grip `k` of a stair, as [`crate::stairs::grips`] lists them: its foot, its top, its sides, where its runs end, its landings.
    Stair(usize),
    /// Upright line `k` of a curtain wall's grid, along the wall.
    Column(usize),
    /// Level line `k` of a curtain wall's grid, raised or lowered.
    Row(usize),
    /// A curtain wall's turned or staggered pattern: moved along the wall, moved up it, and turned.
    PatternAlong,
    PatternUp,
    PatternTurn,
}

impl Handle {
    /// Whether a drag moves it up and down, rather than over a level.
    pub fn vertical(self) -> bool {
        matches!(
            self,
            Handle::Top
                | Handle::Base
                | Handle::StartHeight
                | Handle::EndHeight
                | Handle::Rise(_)
                | Handle::Row(_)
                | Handle::PatternUp
                | Handle::PatternTurn
        )
    }
}

/// Which way handle `h` of element `id` points, a unit vector, where it is an arrow: up from a top, down from a base, out of a
/// scope box's side. None for a handle that is a point.
pub fn arrow(m: &Model, id: Id, h: Handle) -> Option<P3> {
    match (h, m.elements.get(id)?) {
        (
            Handle::Top
            | Handle::StartHeight
            | Handle::EndHeight
            | Handle::Rise(_)
            | Handle::Row(_)
            | Handle::PatternUp
            | Handle::PatternTurn,
            _,
        ) => Some([0.0, 0.0, 1.0]),
        (Handle::Base, _) => Some([0.0, 0.0, -1.0]),
        (Handle::Face(k), Element::ScopeBox(b)) => {
            let n = b.outline.len();
            let (a, q) = (*b.outline.get(k)?, b.outline[(k + 1) % n]);
            let out = (q - a).unit().perp() * -1.0;
            Some([out.0, out.1, 0.0])
        }
        (Handle::Face(k), e) => {
            let ring = outline(m, e)?.0;
            let out = (*ring.get((k + 1) % ring.len().max(1))? - *ring.get(k)?).unit().perp() * -1.0;
            Some([out.0, out.1, 0.0])
        }
        _ => None,
    }
}

/// The most corners an outline shows handles at: a shape traced from a drawing has too many to tell apart.
const CORNERS: usize = 80;

/// The outline of an element that is one, counter-clockwise, and the height it is taken hold of at: a slab's top, a mass's foot.
fn outline(m: &Model, e: &Element) -> Option<(Vec<P2>, f64)> {
    let (ring, z) = match e {
        Element::Floor(f) => (f.boundary.clone(), m.elevation(f.level) + f.offset),
        Element::Ceiling(f) => (f.boundary.clone(), m.elevation(f.level) + f.offset),
        Element::Roof(r) if r.extrusion.is_none() => (r.boundary.clone(), m.elevation(r.level) + r.offset),
        Element::Toposolid(t) => (t.boundary.clone(), m.elevation(t.level) + t.offset),
        Element::Shaft(t) => (t.boundary.clone(), m.elevation(t.level) + t.base_offset),
        Element::Mass(t) if t.top.is_none() => (t.boundary.clone(), m.elevation(t.level) + t.base_offset),
        Element::Component(c) => {
            let ring = match c.made.as_deref()? {
                Made::Form { solid: Solid::Extrusion { ring, .. } | Solid::Blend { ring, .. }, .. }
                | Made::Patch { side: crate::made::Side::Top, ring, .. } => ring,
                _ => return None,
            };
            let place = Placement { at: c.at, angle: c.angle, mirrored: c.mirrored };
            (ring.iter().map(|q| place.forward()(*q)).collect(), m.elevation(c.level) + c.offset)
        }
        _ => return None,
    };
    let mut ring = ring;
    if crate::geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    (ring.len() >= 3).then_some((ring, z))
}

/// The path of an element drawn along one, in the model.
fn path(m: &Model, e: &Element) -> Option<Vec<P3>> {
    match e {
        Element::Railing(r) if r.host.is_none() && r.hosts.is_empty() && r.path.len() > 1 => {
            let z = m.elevation(r.level) + r.base_offset;
            let n = if r.path.first() == r.path.last() { r.path.len() - 1 } else { r.path.len() };
            Some(r.path.iter().take(n).map(|q| [q.0, q.1, z]).collect())
        }
        Element::Component(c) => {
            let Made::Form { solid: Solid::Sweep { path, .. }, .. } = c.made.as_deref()? else { return None };
            let place = Placement { at: c.at, angle: c.angle, mirrored: c.mirrored };
            let z = m.elevation(c.level) + c.offset;
            let of = |q: &P3| {
                let p = place.forward()(P2(q[0], q[1]));
                [p.0, p.1, z + q[2]]
            };
            Some(path.iter().map(of).collect())
        }
        _ => None,
    }
}

/// How high element `e` reaches over the outline it is drawn on, where an arrow sets that; and what a drag of it up makes `modify`
/// or `edit_made` change.
fn tall(m: &Model, e: &Element) -> Option<f64> {
    match e {
        Element::Mass(t) if t.top_level.is_none() => Some(t.height),
        Element::Shaft(t) if t.top_level.is_none() => Some(t.height),
        Element::Component(c) => match c.made.as_deref()? {
            Made::Form { solid: Solid::Extrusion { height, .. } | Solid::Blend { height, .. }, .. } => Some(*height),
            _ => None,
        },
        _ => {
            let _ = m;
            None
        }
    }
}

/// How far a blend's top is moved over its foot, in the model's axes, with the middle of its foot.
fn lean(e: &Element) -> Option<(P2, P2)> {
    let Element::Component(c) = e else { return None };
    let Made::Form { solid: Solid::Blend { ring, lean, .. }, .. } = c.made.as_deref()? else { return None };
    let place = Placement { at: c.at, angle: c.angle, mirrored: c.mirrored };
    let mid = crate::geom::centroid(ring);
    let foot = place.forward()(mid);
    Some((foot, place.forward()(mid + *lean) - foot))
}

/// The handles of what is drawn as an outline or along a path: a point at each corner, an arrow out of each side, one that raises it.
fn drawn_handles(m: &Model, e: &Element) -> Vec<(Handle, P3)> {
    if let Some(path) = path(m, e) {
        let railing = matches!(e, Element::Railing(_));
        if path.len() > CORNERS {
            return Vec::new();
        }
        let up = |q: &P3| [q[0], q[1], q[2] + RISE];
        let mut out: Vec<(Handle, P3)> = path.iter().enumerate().map(|(k, q)| (Handle::Vertex(k), *q)).collect();
        if railing {
            out.extend(path.first().map(|q| (Handle::Top, up(q))));
        } else {
            out.extend(path.iter().enumerate().map(|(k, q)| (Handle::Rise(k), up(q))));
        }
        return out;
    }
    if let Some((ring, z)) = outline(m, e) {
        let n = ring.len();
        let mut out = Vec::new();
        if n <= CORNERS {
            out.extend(ring.iter().enumerate().map(|(k, q)| (Handle::Vertex(k), [q.0, q.1, z])));
            out.extend((0..n).filter(|k| ring[*k].dist(ring[(k + 1) % n]) > 300.0).map(|k| {
                let q = (ring[k] + ring[(k + 1) % n]) * 0.5;
                (Handle::Face(k), [q.0, q.1, z])
            }));
        }
        let mid = crate::geom::centroid(&ring);
        let patch = matches!(e, Element::Component(c) if matches!(c.made.as_deref(), Some(Made::Patch { .. })));
        let top = tall(m, e);
        let over = lean(e).map_or(P2(0.0, 0.0), |l| l.1);
        if let Some(h) = top {
            out.push((Handle::Top, [mid.0 + over.0, mid.1 + over.1, z + h + if lean(e).is_some() { RISE } else { 0.0 }]));
            out.push((Handle::Base, [mid.0, mid.1, z]));
        } else if !patch {
            out.push((Handle::Top, [mid.0, mid.1, z]));
        }
        if let (Some((foot, by)), Some(h)) = (lean(e), top) {
            out.push((Handle::Head, [foot.0 + by.0, foot.1 + by.1, z + h]));
        }
        return out;
    }
    match e {
        // A component placed by itself: its place, and how high it stands.
        Element::Component(c) if c.host.is_none() && c.panel.is_none() && c.adaptive.is_none() && free(c) => {
            let z = m.elevation(c.level) + c.offset;
            vec![(Handle::Place, [c.at.0, c.at.1, z]), (Handle::Top, [c.at.0, c.at.1, z + RISE])]
        }
        Element::Stair(st) => {
            let l = crate::stairs::first(m, st);
            // Each at the height of the run it is nearest: its foot, its middle or its top.
            let on = l.runs.iter().flat_map(|r| {
                let mid = r.start + r.u * (r.length / 2.0);
                [(r.start, r.z.0), (mid, f64::midpoint(r.z.0, r.z.1)), (r.end(), r.z.1)]
            });
            let on: Vec<(P2, f64)> = on.collect();
            let height = |q: P2| on.iter().min_by(|a, b| a.0.dist(q).total_cmp(&b.0.dist(q))).map_or(m.stair_span(st).0, |x| x.1);
            let grips = crate::stairs::grips(m, st);
            if grips.len() > CORNERS {
                return Vec::new();
            }
            grips.into_iter().enumerate().map(|(k, (_, q))| (Handle::Stair(k), [q.0, q.1, height(q)])).collect()
        }
        // Where it starts: all of it goes with that.
        Element::Ramp(r) => vec![(Handle::Place, [r.start.0, r.start.1, m.elevation(r.level)])],
        Element::Footing(k) => vec![(Handle::Place, [k.at.0, k.at.1, m.column_span(e).1])],
        // Along its wall.
        Element::Door(o) => m.opening_frame(o).map(|(q, _, z)| (Handle::Place, [q.0, q.1, z])).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Whether a component stands where it was put, not where what it is made for has it.
fn free(c: &crate::model::Component) -> bool {
    c.made.as_deref().is_none_or(|made| matches!(made, Made::Text { .. } | Made::Form { .. }))
}

/// How far over a point the arrow that raises it stands.
const RISE: f64 = 300.0;

/// What a drag of one of [`drawn_handles`] is, as a command.
fn drawn_command(m: &Model, id: Id, e: &Element, handle: Handle, to: P2, z: f64) -> Option<(&'static str, Value)> {
    const EPS: f64 = 1e-6;
    let here = drawn_handles(m, e).into_iter().find(|(h, _)| *h == handle)?.1;
    let (by, up) = (to - P2(here[0], here[1]), z - here[2]);
    if if handle.vertical() { up.abs() <= EPS } else { by.length() <= EPS } {
        return None;
    }
    let made = matches!(e, Element::Component(c) if matches!(c.made.as_deref(), Some(Made::Form { .. } | Made::Patch { .. })));
    match handle {
        Handle::Vertex(k) if let Some(path) = path(m, e) => {
            if made {
                return Some(("form_edit", json!({"id": id, "vertex": k, "at": [to.0, to.1]})));
            }
            let Element::Railing(r) = e else { return None };
            let mut all = r.path.clone();
            *all.get_mut(k)? = crate::commands::micron(to);
            // Round a closed one, its last point with its first.
            if k == 0 && all.len() > path.len() {
                *all.last_mut()? = crate::commands::micron(to);
            }
            Some(("modify", json!({"id": id, "path": all})))
        }
        Handle::Rise(k) => Some(("form_edit", json!({"id": id, "vertex": k, "z": path(m, e)?.get(k)?[2] + up}))),
        Handle::Vertex(_) | Handle::Face(_) => {
            let ring = moved_outline(m, e, handle, to)?;
            Some(if made {
                ("form_edit", json!({"id": id, "ring": ring}))
            } else {
                ("modify", json!({"id": id, "boundary": as_stored(e, ring)}))
            })
        }
        Handle::Head => {
            let (foot, was) = lean(e)?;
            let Element::Component(c) = e else { return None };
            let place = Placement { at: c.at, angle: c.angle, mirrored: c.mirrored };
            let now = place.backward()(foot + was + by) - place.backward()(foot);
            Some(("edit_made", json!({"ids": [id], "lean": [hundredth(now.0), hundredth(now.1)]})))
        }
        Handle::Top => {
            let command = if made { "edit_made" } else { "modify" };
            match (tall(m, e), e) {
                (Some(h), _) if made => (h + up >= 1.0).then(|| (command, json!({"ids": [id], "height": hundredth(h + up)}))),
                (Some(h), _) => (h + up >= 1.0).then(|| (command, json!({"id": id, "height": hundredth(h + up)}))),
                (None, Element::Railing(r)) => Some(("modify", json!({"id": id, "base_offset": hundredth(r.base_offset + up)}))),
                _ => Some(("move", json!({"ids": [id], "by": [0, 0, hundredth(up)]}))),
            }
        }
        // Its foot, its top staying where it is.
        Handle::Base => Some(("move", json!({"ids": [id], "by": [0, 0, hundredth(up)]}))),
        Handle::Place => Some(("move", json!({"ids": [id], "by": [by.0, by.1]}))),
        Handle::Stair(k) => {
            let Element::Stair(st) = e else { return None };
            let (grip, _) = *crate::stairs::grips(m, st).get(k)?;
            let after = crate::stairs::dragged(m, st, grip, to);
            (after != *st).then(|| crate::stairs::dragged_params(id, &after, grip)).flatten().map(|p| ("modify", p))
        }
        _ => None,
    }
}

fn hundredth(v: f64) -> f64 {
    crate::commands::hundredth(v)
}

/// `ring`, taken counter-clockwise, the way round element `e` keeps its own: what goes by its edges (a roof's slopes) stays with them.
fn as_stored(e: &Element, mut ring: Vec<P2>) -> Vec<P2> {
    let own = match e {
        Element::Floor(f) => &f.boundary,
        Element::Ceiling(f) => &f.boundary,
        Element::Roof(f) => &f.boundary,
        Element::Toposolid(f) => &f.boundary,
        Element::Shaft(f) => &f.boundary,
        Element::Mass(f) => &f.boundary,
        _ => return ring,
    };
    if crate::geom::area(own) < 0.0 {
        ring.reverse();
    }
    ring
}

/// The outline of `e` with a corner or a side of it dragged to `to`.
fn moved_outline(m: &Model, e: &Element, handle: Handle, to: P2) -> Option<Vec<P2>> {
    let (mut ring, _) = outline(m, e)?;
    match handle {
        Handle::Vertex(k) => *ring.get_mut(k)? = crate::commands::micron(to),
        Handle::Face(k) => {
            let (a, b) = (*ring.get(k)?, *ring.get((k + 1) % ring.len())?);
            let out = (b - a).unit().perp() * -1.0;
            ring = crate::scope_box::edge_moved(&ring, k, (to - a).dot(out))?;
        }
        _ => {}
    }
    Some(ring)
}

/// How `e` would stand, one of [`drawn_handles`] dragged.
fn drawn_preview(m: &Model, e: &Element, handle: Handle, to: P2, z: f64) -> Vec<Vec<P3>> {
    let Some(here) = drawn_handles(m, e).into_iter().find(|(h, _)| *h == handle).map(|h| h.1) else { return Vec::new() };
    let (by, up) = if handle.vertical() { (P2(0.0, 0.0), z - here[2]) } else { (to - P2(here[0], here[1]), 0.0) };
    if let (Element::Stair(st), Handle::Stair(k)) = (e, handle) {
        let Some((grip, _)) = crate::stairs::grips(m, st).get(k).copied() else { return Vec::new() };
        let l = crate::stairs::first(m, &crate::stairs::dragged(m, st, grip, to));
        let runs = l.runs.iter().map(|r| {
            let n = r.u.perp() * (r.width / 2.0);
            [(r.start - n, r.z.0), (r.end() - n, r.z.1), (r.end() + n, r.z.1), (r.start + n, r.z.0)].map(|(q, z)| [q.0, q.1, z]).to_vec()
        });
        let pads = l.pads.iter().map(|p| p.ring.iter().map(|q| [q.0, q.1, p.z]).collect());
        return runs.chain(pads).collect();
    }
    if let Some(mut path) = path(m, e) {
        match handle {
            Handle::Vertex(k) => path.get_mut(k).into_iter().for_each(|q| (q[0], q[1]) = (to.0, to.1)),
            Handle::Rise(k) => path.get_mut(k).into_iter().for_each(|q| q[2] += up),
            _ => path.iter_mut().for_each(|q| q[2] += up),
        }
        // Each stretch by itself: a path isn't closed by what draws it.
        return path.windows(2).map(<[P3]>::to_vec).collect();
    }
    if let (Some((_, foot)), Some(ring)) = (outline(m, e), moved_outline(m, e, handle, to)) {
        let lift = |ring: &[P2], z: f64, by: P2| ring.iter().map(|q| [q.0 + by.0, q.1 + by.1, z]).collect::<Vec<P3>>();
        let over = lean(e).map_or(P2(0.0, 0.0), |l| l.1) + if handle == Handle::Head { by } else { P2(0.0, 0.0) };
        return match (tall(m, e), handle) {
            (Some(h), Handle::Top) => vec![lift(&ring, foot, P2(0.0, 0.0)), lift(&ring, foot + h + up, over)],
            (Some(h), _) => vec![lift(&ring, foot + up, P2(0.0, 0.0)), lift(&ring, foot + h + up, over)],
            _ => vec![lift(&ring, foot + up, P2(0.0, 0.0))],
        };
    }
    vec![vec![here, [here[0] + by.0, here[1] + by.1, here[2] + up]]]
}

/// The handles of element `id`, each where it stands. None for what has none, and for an attached top's or base's arrow.
pub fn of(m: &Model, id: Id) -> Vec<(Handle, P3)> {
    match m.elements.get(id) {
        Some(Element::Wall(w)) => wall_handles(m, w),
        Some(e @ (Element::Column(c) | Element::StructuralColumn(c))) => column_handles(m, e, c),
        Some(Element::ScopeBox(b)) => box_handles(b),
        Some(e) if e.run().is_some() => run_handles(m, e),
        // What follows a room has its outline from the room.
        Some(_) if m.finish_of(id).is_some() => Vec::new(),
        Some(e) => drawn_handles(m, e),
        None => Vec::new(),
    }
}

/// How far over a run's end its height arrow stands: clear of the run.
fn lift(g: &crate::runs::Geom) -> f64 {
    g.width.max(g.depth) / 2.0 + 300.0
}

/// A run's handles: its two ends (on its centre line), dragged over the plane at their height, and an arrow over each that
/// raises or lowers it.
fn run_handles(m: &Model, e: &Element) -> Vec<(Handle, P3)> {
    let Some(g) = m.run_geom(e) else { return Vec::new() };
    let up = |p: P3| [p[0], p[1], p[2] + lift(&g)];
    vec![(Handle::Start, g.a), (Handle::End, g.b), (Handle::StartHeight, up(g.a)), (Handle::EndHeight, up(g.b))]
}

/// The `run_end` a drag of a run's handle makes: an end over to `to` at its height, or an arrow to height `z` (where the arrow
/// stands, over the end). None for one that changes nothing.
fn run_command(m: &Model, id: Id, e: &Element, handle: Handle, to: P2, z: f64) -> Option<(&'static str, Value)> {
    let (r, g) = (e.run()?, m.run_geom(e)?);
    let start = matches!(handle, Handle::Start | Handle::StartHeight);
    let (xy, centre) = if start { (r.start, g.a) } else { (r.end, g.b) };
    let base = m.elevation(r.level);
    let own = base + if start { r.offset } else { r.end_offset.unwrap_or(r.offset) };
    let (at, height) = match handle {
        Handle::Start | Handle::End => {
            let by = P2(to.0 - centre[0], to.1 - centre[1]);
            if by.length() <= 1e-6 {
                return None;
            }
            (xy + by, own)
        }
        Handle::StartHeight | Handle::EndHeight => {
            let dz = z - lift(&g) - centre[2];
            if dz.abs() <= 1e-6 {
                return None;
            }
            (xy, own + dz)
        }
        _ => return None,
    };
    let end = if start { "start" } else { "end" };
    Some(("run_end", json!({"id": id, "end": end, "at": [at.0, at.1], "z": height})))
}

/// A scope box's arrows: one at the middle of each side, then at the middle of its top and of its bottom.
fn box_handles(b: &crate::scope_box::ScopeBox) -> Vec<(Handle, P3)> {
    let (n, mid, half) = (b.outline.len(), b.middle(), (b.bottom + b.top) / 2.0);
    let sides = (0..n).map(|k| {
        let q = (b.outline[k] + b.outline[(k + 1) % n]) * 0.5;
        (Handle::Face(k), [q.0, q.1, half])
    });
    sides.chain([(Handle::Top, [mid.0, mid.1, b.top]), (Handle::Base, [mid.0, mid.1, b.bottom])]).collect()
}

fn wall_handles(m: &Model, w: &Wall) -> Vec<(Handle, P3)> {
    let axis = Axis::of(w);
    let (ext, int) = walls::faces(m, w);
    let (mid, long) = ((ext + int) / 2.0, axis.length());
    let on = |s: f64, z: f64| {
        let q = axis.at(s, mid);
        [q.0, q.1, z]
    };
    // Its ends where Revit has them, at its base on its location line.
    let end = |s: f64| {
        let q = axis.at(s, 0.0);
        [q.0, q.1, walls::base_at(m, w, s)]
    };
    let mut out = vec![(Handle::Start, end(0.0)), (Handle::End, end(long))];
    if w.attach_top.is_none() {
        out.push((Handle::Top, on(long / 2.0, m.whole_top(w))));
    }
    if w.attach_base.is_none() {
        out.push((Handle::Base, on(long / 2.0, m.own_base(w))));
    }
    out.extend(grid_lines(m, w).into_iter().map(|l| (l.handle, l.on)));
    if crate::curtain::pattern(m, w).is_some_and(crate::curtain::CurtainLayout::is_free) {
        out.extend(pattern_holds(&crate::curtain::layout(m, w)).0);
    }
    out
}

/// A line of a curtain wall's grid a drag moves.
struct GridLine {
    handle: Handle,
    way: crate::curtain::GridWay,
    /// Its number, where it is along its pattern, and where it is taken hold of.
    index: i64,
    at: f64,
    on: P3,
    /// How far the line moves square to itself for each mm the hold moves.
    rate: f64,
}

/// The lines of a curtain wall's grid a drag moves: an upright one taken hold of a quarter of the way up, a level one near the wall's
/// start, and one of a turned or staggered pattern on its stretch nearest the wall's middle.
fn grid_lines(m: &Model, w: &Wall) -> Vec<GridLine> {
    use crate::curtain::{GridWay, layout, line_on_face, pattern};
    let Some(p) = pattern(m, w) else { return Vec::new() };
    let l = layout(m, w);
    if p.is_free() {
        return free_lines(&l);
    }
    let part = |[a, b]: [P3; 2], t: f64| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
    // Near its start along a wall whose line bends, too.
    let near = |at: f64| {
        let long = l.surface.length();
        l.surface.at((long / 8.0).min(300.0), at, 0.0)
    };
    let mut out = Vec::new();
    if l.columns.len() <= CORNERS {
        let of = |(k, x): (usize, &crate::curtain::Span)| GridLine {
            handle: Handle::Column(k),
            way: GridWay::Vertical,
            index: x.index,
            at: x.from,
            on: part(line_on_face(m, w, GridWay::Vertical, x.from), 0.25),
            rate: 1.0,
        };
        out.extend(l.columns.iter().skip(1).enumerate().map(of));
    }
    if l.rows.len() <= CORNERS {
        let of = |(k, x): (usize, &crate::curtain::Span)| GridLine {
            handle: Handle::Row(k),
            way: GridWay::Horizontal,
            index: x.index,
            at: x.from,
            on: near(x.from),
            rate: 1.0,
        };
        out.extend(l.rows.iter().skip(1).enumerate().map(of));
    }
    out
}

/// The handle line `index` of a wall's grid is dragged by.
#[cfg(test)]
pub(crate) fn line_of(m: &Model, w: &Wall, index: i64, upright: bool) -> Option<Handle> {
    let way = if upright { crate::curtain::GridWay::Vertical } else { crate::curtain::GridWay::Horizontal };
    grid_lines(m, w).into_iter().find(|l| l.index == index && l.way == way).map(|l| l.handle)
}

/// The middle of what a layout covers, along the wall and up it.
fn face_middle(l: &crate::curtain::Layout) -> P2 {
    let (lo, hi) = (l.region.iter().map(crate::curtain::Region::bounds))
        .fold((P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)), |(lo, hi), (a, b)| {
            (P2(lo.0.min(a.0), lo.1.min(a.1)), P2(hi.0.max(b.0), hi.1.max(b.1)))
        });
    if lo.0 <= hi.0 { (lo + hi) * 0.5 } else { P2::default() }
}

/// The lines of a turned or staggered pattern, where they have mullions: each taken hold of on the one nearest the middle, and dragged along
/// the wall where it is nearer upright, up it where it is nearer level.
fn free_lines(l: &crate::curtain::Layout) -> Vec<GridLine> {
    use crate::curtain::{Address, GridWay};
    let middle = face_middle(l);
    let mut best: std::collections::BTreeMap<(bool, i64), (f64, P2)> = std::collections::BTreeMap::new();
    for p in &l.parts {
        let key = match p.address {
            Address::Vertical { column, .. } => (true, column),
            Address::Horizontal { row, .. } => (false, row),
            _ => continue,
        };
        let c = P2(p.centre[0], p.centre[1]);
        let far = c.dist(middle);
        if best.get(&key).is_none_or(|b| far < b.0) {
            best.insert(key, (far, c));
        }
    }
    if best.len() > 2 * CORNERS {
        return Vec::new();
    }
    let (sin, cos) = l.turn.sin_cos();
    let (mut columns, mut rows) = (0, 0);
    let mut out = Vec::new();
    for ((upright, index), (_, c)) in best {
        // Which way the line moves, on the face, and where it is that way.
        let out_of = if upright { P2(cos, sin) } else { P2(-sin, cos) };
        let level = out_of.0.abs() < out_of.1.abs();
        // As the first row has it, whichever row it is taken hold of in.
        let spans = if upright { &l.columns } else { &l.rows };
        let Some(line) = spans.iter().skip(1).find(|x| x.index == index) else { continue };
        let handle = if level {
            rows += 1;
            Handle::Row(rows - 1)
        } else {
            columns += 1;
            Handle::Column(columns - 1)
        };
        out.push(GridLine {
            handle,
            way: if upright { GridWay::Vertical } else { GridWay::Horizontal },
            index,
            at: line.from,
            on: l.surface.at(c.0, c.1, 0.0),
            rate: if level { out_of.1 } else { out_of.0 },
        });
    }
    out
}

/// Where a turned or staggered pattern is moved and turned by: two holds at its face's middle, a little apart, and one out from them
/// along the pattern's line nearest level. With how far up the face that line leans there, radians.
fn pattern_holds(l: &crate::curtain::Layout) -> ([(Handle, P3); 3], f64) {
    const ARM: f64 = 1000.0;
    let c = face_middle(l);
    let quarter = std::f64::consts::FRAC_PI_2;
    let lean = l.turn - (l.turn / quarter).round() * quarter;
    let at = |u: f64, v: f64| l.surface.at(c.0 + u, c.1 + v, 0.0);
    let holds = [
        (Handle::PatternAlong, at(0.0, 0.0)),
        (Handle::PatternUp, at(0.0, ARM / 4.0)),
        (Handle::PatternTurn, at(ARM * lean.cos(), ARM * lean.sin())),
    ];
    (holds, lean)
}

/// How far a height `z` is above point `on` of a wall's face, up the face.
fn up_face(f: &crate::curtain::Surface, on: P3, z: f64) -> f64 {
    let rise = f.at(0.0, 1000.0, 0.0)[2] - f.at(0.0, 0.0, 0.0)[2];
    (z - on[2]) / (rise / 1000.0).max(0.1)
}

/// The command a drag of a turned or staggered pattern makes.
fn pattern_command(m: &Model, id: Id, w: &Wall, handle: Handle, to: P2, z: f64) -> Option<(&'static str, Value)> {
    let l = crate::curtain::layout(m, w);
    if !l.free {
        return None;
    }
    let (holds, lean) = pattern_holds(&l);
    let on = holds.iter().find(|(h, _)| *h == handle)?.1;
    let now = w.curtain.as_ref().and_then(|e| e.pattern).unwrap_or_default();
    let along = |q: P2| l.surface.project(q).0;
    let by = match handle {
        Handle::PatternAlong => P2(along(to) - along(P2(on[0], on[1])), 0.0),
        Handle::PatternUp => P2(0.0, up_face(&l.surface, on, z)),
        _ => {
            let (arm, up) = (1000.0 * lean.cos(), 1000.0 * lean.sin() + up_face(&l.surface, on, z));
            let turn = (l.turn + up.atan2(arm) - lean).to_degrees();
            // To the half degree, within a turn's halves.
            let turn = ((turn * 2.0).round() / 2.0 + 180.0).rem_euclid(360.0) - 180.0;
            return ((turn - l.turn.to_degrees()).abs() > 0.1).then(|| ("curtain_pattern", json!({"wall": id, "angle": turn})));
        }
    };
    if by.length() <= 0.5 {
        return None;
    }
    let (sin, cos) = l.turn.sin_cos();
    let (columns, rows) = (now.columns + by.dot(P2(cos, sin)), now.rows + by.dot(P2(-sin, cos)));
    Some(("curtain_pattern", json!({"wall": id, "columns": columns.round(), "rows": rows.round()})))
}

/// A line of a turned or staggered pattern as a drag would leave it, a stretch of it either side of where it is held.
fn free_preview(l: &crate::curtain::Layout, lines: &[GridLine], handle: Handle, to: P2, z: f64) -> Vec<Vec<P3>> {
    let Some(line) = lines.iter().find(|x| x.handle == handle) else { return Vec::new() };
    let u = l.surface.project(P2(line.on[0], line.on[1])).0;
    let up = up_face(&l.surface, [line.on[0], line.on[1], l.surface.at(0.0, 0.0, 0.0)[2]], line.on[2]);
    let held = match handle {
        Handle::Column(_) => P2(l.surface.project(to).0, up),
        _ => P2(u, up + up_face(&l.surface, line.on, z)),
    };
    let (sin, cos) = l.turn.sin_cos();
    let way = if line.way == crate::curtain::GridWay::Vertical { P2(-sin, cos) } else { P2(cos, sin) };
    vec![[held - way * 1000.0, held + way * 1000.0].iter().map(|q| l.surface.at(q.0, q.1, 0.0)).collect()]
}

/// Where a drag of a line of a curtain wall's grid takes it: along the wall, or up it.
fn grid_place(m: &Model, w: &Wall, handle: Handle, to: P2, z: f64) -> Option<(crate::curtain::GridWay, i64, f64)> {
    let line = grid_lines(m, w).into_iter().find(|l| l.handle == handle)?;
    let f = crate::curtain::surface(m, w);
    // Off the wall's own line as far as it was held, a leaning wall's too.
    let along = |q: P2| f.project(q).0;
    let by = match handle {
        Handle::Column(_) => along(to) - along(P2(line.on[0], line.on[1])),
        Handle::Row(_) => up_face(&f, line.on, z),
        _ => return None,
    };
    (by.abs() > 0.5).then(|| (line.way, line.index, (line.at + by * line.rate).round()))
}

fn column_handles(m: &Model, e: &Element, c: &Column) -> Vec<(Handle, P3)> {
    let (bottom, top) = m.column_span(e);
    let on = |z: f64| [c.at.0, c.at.1, z];
    let mut out = vec![(Handle::Place, on(bottom))];
    if c.attach_top.is_none() {
        out.push((Handle::Top, on(top)));
    }
    if c.attach_base.is_none() {
        out.push((Handle::Base, on(bottom)));
    }
    out
}

/// A selected wall's location line in a 3D view, as a plan shows it: along its base, from its start to its end; on a curved
/// wall, along its arc. None for what isn't a wall.
pub fn location_line(m: &Model, id: Id) -> Vec<P3> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    let axis = Axis::of(w);
    let long = axis.length();
    // Sampled, so a curved one's arc and a base that follows a sloping floor show as they are.
    let n = if axis.centre().is_some() || w.attach_base.is_some() { 32 } else { 1 };
    (0..=n)
        .map(|i| {
            let s = long * f64::from(i) / f64::from(n);
            let q = axis.at(s, 0.0);
            [q.0, q.1, walls::base_at(m, w, s)]
        })
        .collect()
}

/// Height `z`, or the level within `reach` mm of it, nearest first: where a dragged top or base lands.
pub fn settled(m: &Model, z: f64, reach: f64) -> f64 {
    m.elements
        .values()
        .filter_map(|e| match e {
            Element::Level(l) => Some(l.elevation),
            _ => None,
        })
        .filter(|l| (l - z).abs() <= reach)
        .min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs()))
        .unwrap_or(z)
}

/// The command a drag of `handle` makes: to height `z` for an arrow, over to plan point `to` for the rest. A base keeps its
/// element's top where it is, as far as its top constraint lets it. None for a drag that changes nothing, or what has no such
/// handle.
pub fn command(m: &Model, id: Id, handle: Handle, to: P2, z: f64) -> Option<(&'static str, Value)> {
    const EPS: f64 = 1e-6;
    let vertical = |own_base: f64, own_top: f64, top_level: bool, height: f64, base_offset: f64, top_offset: f64| match handle {
        Handle::Top if (z - own_top).abs() <= EPS => None,
        Handle::Top if top_level => Some(json!({"id": id, "top_offset": top_offset + z - own_top})),
        Handle::Top => Some(json!({"id": id, "height": height + z - own_top})),
        Handle::Base if (z - own_base).abs() <= EPS => None,
        Handle::Base if top_level => Some(json!({"id": id, "base_offset": base_offset + z - own_base})),
        Handle::Base => Some(json!({"id": id, "base_offset": base_offset + z - own_base, "height": height - (z - own_base)})),
        _ => None,
    };
    if let Some(e) = m.elements.get(id).filter(|e| e.run().is_some()) {
        return run_command(m, id, e, handle, to, z);
    }
    match (m.elements.get(id)?, handle) {
        (Element::Wall(w), Handle::Start | Handle::End) => {
            let start = handle == Handle::Start;
            let by = to - if start { w.start } else { w.end };
            (by.length() > EPS).then(|| ("move", json!({"ids": [id], "by": [by.0, by.1], "end": if start { "start" } else { "end" }})))
        }
        (Element::Wall(w), Handle::Column(_) | Handle::Row(_)) => {
            let (way, line, at) = grid_place(m, w, handle, to, z)?;
            let way = if way == crate::curtain::GridWay::Vertical { "vertical" } else { "horizontal" };
            Some(("curtain_grid", json!({"wall": id, "way": way, "line": line, "at": at})))
        }
        (Element::Wall(w), Handle::PatternAlong | Handle::PatternUp | Handle::PatternTurn) => pattern_command(m, id, w, handle, to, z),
        (Element::Wall(w), Handle::Top | Handle::Base) => {
            vertical(m.own_base(w), m.whole_top(w), w.top_level.is_some(), w.height, w.base_offset, w.top_offset).map(|p| ("modify", p))
        }
        (Element::Column(c) | Element::StructuralColumn(c), Handle::Place) => {
            let by = to - c.at;
            (by.length() > EPS).then(|| ("move", json!({"ids": [id], "by": [by.0, by.1]})))
        }
        (Element::Column(c) | Element::StructuralColumn(c), Handle::Top | Handle::Base) => {
            vertical(m.column_own_base(c), m.column_own_top(c), c.top_level.is_some(), c.height, c.base_offset, c.top_offset)
                .map(|p| ("modify", p))
        }
        // A scope box's top or bottom to the height; a side out (or in) to the point, square to itself.
        (Element::ScopeBox(b), Handle::Top) => ((z - b.top).abs() > EPS).then(|| ("modify", json!({"id": id, "top": z}))),
        (Element::ScopeBox(b), Handle::Base) => ((z - b.bottom).abs() > EPS).then(|| ("modify", json!({"id": id, "bottom": z}))),
        (Element::ScopeBox(b), Handle::Face(k)) => {
            let out = arrow(m, id, handle)?;
            let a = *b.outline.get(k)?;
            let by = (to - a).dot(P2(out[0], out[1]));
            (by.abs() > EPS).then(|| ("scope_box_edge", json!({"id": id, "edge": k, "to": [to.0, to.1]})))
        }
        (Element::Wall(_) | Element::Column(_) | Element::StructuralColumn(_) | Element::ScopeBox(_), _) => None,
        (e, _) => drawn_command(m, id, e, handle, to, z),
    }
}

/// How element `id` would stand with `handle` dragged there, as closed outlines in space: a wall's rectangle along its line, a
/// column's outline at its base and its top.
pub fn preview(m: &Model, id: Id, handle: Handle, to: P2, z: f64) -> Vec<Vec<P3>> {
    let mid = |lo: f64, hi: f64| match handle {
        Handle::Top => (lo, z),
        Handle::Base => (z, hi),
        _ => (lo, hi),
    };
    // A run: its centre line, the end held where the drag has it.
    if let Some(g) = m.elements.get(id).and_then(|e| m.run_geom(e)) {
        let moved = |p: P3| match handle {
            Handle::Start | Handle::End => [to.0, to.1, p[2]],
            _ => [p[0], p[1], z - lift(&g)],
        };
        let (a, b) = match handle {
            Handle::Start | Handle::StartHeight => (moved(g.a), g.b),
            _ => (g.a, moved(g.b)),
        };
        return vec![vec![a, b]];
    }
    match m.elements.get(id) {
        Some(Element::Wall(w)) if matches!(handle, Handle::Column(_) | Handle::Row(_)) => {
            let l = crate::curtain::layout(m, w);
            if l.free {
                return free_preview(&l, &grid_lines(m, w), handle, to, z);
            }
            grid_place(m, w, handle, to, z).map(|(way, _, at)| crate::curtain::line_on_face(m, w, way, at).to_vec()).into_iter().collect()
        }
        // A pattern moved: how far, or the line it turns to.
        Some(Element::Wall(w)) if matches!(handle, Handle::PatternAlong | Handle::PatternUp | Handle::PatternTurn) => {
            let l = crate::curtain::layout(m, w);
            let holds = pattern_holds(&l).0;
            let Some(&(_, on)) = holds.iter().find(|(h, _)| *h == handle) else { return Vec::new() };
            let new = match handle {
                Handle::PatternAlong => {
                    let by = l.surface.project(to).0 - l.surface.project(P2(on[0], on[1])).0;
                    let c = face_middle(&l);
                    l.surface.at(c.0 + by, c.1, 0.0)
                }
                _ => [on[0], on[1], z],
            };
            vec![vec![if handle == Handle::PatternTurn { holds[0].1 } else { on }, new]]
        }
        Some(Element::Wall(w)) => {
            let (lo, hi) = mid(m.base_z(w), m.top_z(w));
            let (a, b) = match handle {
                Handle::Start => (to, w.end),
                Handle::End => (w.start, to),
                _ => (w.start, w.end),
            };
            vec![vec![[a.0, a.1, lo], [b.0, b.1, lo], [b.0, b.1, hi], [a.0, a.1, hi]]]
        }
        Some(e @ (Element::Column(c) | Element::StructuralColumn(c))) => {
            let (lo, hi) = m.column_span(e);
            let (lo, hi) = mid(lo, hi);
            let by = if handle == Handle::Place { to - c.at } else { P2(0.0, 0.0) };
            let ring = m.column_outline(e);
            [lo, hi].iter().map(|h| ring.iter().map(|q| [q.0 + by.0, q.1 + by.1, *h]).collect()).collect()
        }
        // A scope box: its outline round its bottom and round its top, the face held where the pointer is.
        Some(Element::ScopeBox(b)) => {
            let (lo, hi) = mid(b.bottom, b.top);
            let ring = match handle {
                Handle::Face(k) => {
                    let (Some(a), Some(out)) = (b.outline.get(k), arrow(m, id, handle)) else { return Vec::new() };
                    b.edge_moved(k, (to - *a).dot(P2(out[0], out[1]))).unwrap_or_else(|| b.outline.clone())
                }
                _ => b.outline.clone(),
            };
            [lo, hi].iter().map(|h| ring.iter().map(|q| [q.0, q.1, *h]).collect()).collect()
        }
        Some(e) => drawn_preview(m, e, handle, to, z),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::Value;

    fn run(s: &mut Session, c: &str, p: Value) -> Value {
        s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
    }

    /// A house's one storey with a level above, a wall to its top level, a column and a roof over them.
    fn house() -> (Session, Id, Id, Id) {
        let mut s = Session::new();
        let ground = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map_or(0, |(id, _)| *id);
        let upper = run(&mut s, "level", json!({"name": "Upper", "elevation": 3000}))["id"].as_u64().unwrap_or_default();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "level": ground, "top_level": upper}))["ids"][0]
            .as_u64()
            .unwrap_or_default();
        let column =
            run(&mut s, "column", json!({"at": [4000, 3000], "level": ground, "top_level": upper}))["id"].as_u64().unwrap_or_default();
        let roof =
            run(&mut s, "roof", json!({"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "level": upper, "slope": 20}))
                ["id"]
                .as_u64()
                .unwrap_or_default();
        (s, wall, column, roof)
    }

    fn apply(s: &mut Session, id: Id, h: Handle, to: P2, z: f64) {
        let (c, p) = command(&s.model, id, h, to, z).expect("a command");
        run(s, c, p);
    }

    #[test]
    fn a_wall_has_its_ends_and_two_arrows_and_loses_an_arrow_once_attached() {
        let (mut s, wall, _, roof) = house();
        let kinds = |s: &Session| of(&s.model, wall).iter().map(|h| h.0).collect::<Vec<_>>();
        assert_eq!(kinds(&s), [Handle::Start, Handle::End, Handle::Top, Handle::Base]);
        // Its ends at its base, on its location line, as Revit has them; and that line, drawn along its base.
        let ends: Vec<P3> = of(&s.model, wall).into_iter().filter(|h| !h.0.vertical()).map(|h| h.1).collect();
        assert_eq!(ends, [[0.0, 0.0, 0.0], [8000.0, 0.0, 0.0]]);
        assert_eq!(location_line(&s.model, wall), [[0.0, 0.0, 0.0], [8000.0, 0.0, 0.0]]);
        run(&mut s, "modify", json!({"id": wall, "attach_top": roof}));
        assert_eq!(kinds(&s), [Handle::Start, Handle::End, Handle::Base]);
    }

    #[test]
    fn dragging_a_wall_s_arrows_changes_its_offsets_and_its_end_moves_it() {
        let (mut s, wall, ..) = house();
        let w = |s: &Session| s.model.wall(wall).cloned().unwrap_or_else(|| panic!("the wall"));
        let at = P2(0.0, 0.0);
        apply(&mut s, wall, Handle::Top, at, 3500.0);
        assert_eq!(w(&s).top_offset, 500.0);
        assert_eq!(s.model.top_z(&w(&s)), 3500.0);
        apply(&mut s, wall, Handle::Base, at, -300.0);
        assert_eq!(w(&s).base_offset, -300.0);
        assert_eq!(s.model.top_z(&w(&s)), 3500.0, "the top stays");
        apply(&mut s, wall, Handle::End, P2(9000.0, 0.0), 0.0);
        assert_eq!(w(&s).end, P2(9000.0, 0.0));
        assert_eq!(w(&s).start, P2(0.0, 0.0));
        assert!(command(&s.model, wall, Handle::Top, at, 3500.0).is_none(), "where it is already");
    }

    #[test]
    fn an_unconnected_wall_s_base_keeps_its_top_by_its_height() {
        let mut s = Session::new();
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "height": 2500}))["ids"][0].as_u64().unwrap_or_default();
        apply(&mut s, wall, Handle::Base, P2(0.0, 0.0), 500.0);
        let w = s.model.wall(wall).cloned().unwrap_or_else(|| panic!("the wall"));
        assert_eq!((w.base_offset, w.height, s.model.top_z(&w)), (500.0, 2000.0, 2500.0));
    }

    #[test]
    fn a_column_s_arrows_change_its_heights_and_its_place_moves_it() {
        let (mut s, _, column, _) = house();
        let span = |s: &Session| s.model.elements.get(column).map_or((0.0, 0.0), |e| s.model.column_span(e));
        assert_eq!(span(&s), (0.0, 3000.0));
        apply(&mut s, column, Handle::Top, P2(0.0, 0.0), 3400.0);
        assert_eq!(span(&s), (0.0, 3400.0), "a top offset over its top level");
        apply(&mut s, column, Handle::Base, P2(0.0, 0.0), 200.0);
        assert_eq!(span(&s), (200.0, 3400.0));
        apply(&mut s, column, Handle::Place, P2(1000.0, 1000.0), 0.0);
        let at = s.model.elements.get(column).and_then(Element::column).map(|c| c.at);
        assert_eq!(at, Some(P2(1000.0, 1000.0)));
    }

    #[test]
    fn a_column_attached_under_a_sloping_roof_follows_it_and_comes_loose_when_it_goes() {
        let (mut s, _, column, roof) = house();
        run(&mut s, "modify", json!({"id": column, "attach_top": roof}));
        let e = s.model.elements.get(column).cloned().unwrap_or_else(|| panic!("the column"));
        let (_, top) = s.model.column_span(&e);
        assert!(top > 3000.0, "under the roof's slope, above its eaves: {top}");
        let prisms = walls::column_prisms(&s.model, &e);
        assert!(!prisms.is_empty());
        let under = |q: P2| walls::underside(&s.model, s.model.elements.id(s.model.guid(roof)).unwrap_or_default(), q);
        for p in &prisms {
            for q in &p.ring {
                let expected = under(*q).unwrap_or_else(|| panic!("the roof is over {q:?}"));
                assert!((p.top.at(*q) - expected).abs() < 1e-6, "{q:?}: {} under {expected}", p.top.at(*q));
            }
        }
        // Its top moves with what it follows, and is its own again when that goes.
        run(&mut s, "delete", json!({"ids": [roof]}));
        let e = s.model.elements.get(column).cloned().unwrap_or_else(|| panic!("the column"));
        assert_eq!(e.column().and_then(|c| c.attach_top), None);
        assert_eq!(s.model.column_span(&e), (0.0, 3000.0));
    }

    #[test]
    fn a_column_attaches_only_to_a_roof_or_a_floor_and_a_footing_never() {
        let (mut s, wall, column, roof) = house();
        assert!(s.execute("modify", &json!({"id": column, "attach_top": wall})).is_err());
        let footing = run(&mut s, "footing", json!({"at": [100, 100]}))["id"].as_u64().unwrap_or_default();
        assert!(s.execute("modify", &json!({"id": footing, "attach_top": roof})).is_err());
        assert!(s.execute("modify", &json!({"id": column, "attach_top": roof})).is_ok());
    }

    /// What FORMAT 20 holds of a column: its top offset and what it's attached to are in the file, by GUID, and a copy follows the
    /// same roof.
    #[test]
    fn an_attached_column_keeps_what_it_follows_through_a_file_and_a_copy() {
        let (mut s, _, column, roof) = house();
        run(&mut s, "modify", json!({"id": column, "attach_top": roof, "top_offset": 150}));
        let held = |m: &crate::model::Model, id: Id| {
            m.elements.get(id).and_then(Element::column).map(|c| (c.top_offset, c.attach_top, c.attach_base))
        };
        let text = serde_json::to_string(&*s.model).unwrap_or_default();
        let (read, left_out) = crate::model::Model::read(&text).unwrap_or_else(|e| panic!("{e}"));
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(held(&read, column), held(&s.model, column));
        assert_eq!(held(&read, column).map(|h| (h.0, h.1.is_some())), Some((150.0, true)));
        run(&mut s, "copy", json!({"ids": [column], "by": [500, 0]}));
        let made: Vec<Id> = s.model.elements.iter().filter(|(id, e)| **id != column && e.column().is_some()).map(|(id, _)| *id).collect();
        assert_eq!(made.len(), 1);
        assert_eq!(held(&s.model, made[0]), held(&s.model, column), "the copy stands under the same roof");
    }

    #[test]
    fn a_dragged_height_lands_on_a_level_within_reach() {
        let (s, ..) = house();
        assert_eq!(settled(&s.model, 2990.0, 20.0), 3000.0);
        assert_eq!(settled(&s.model, 2900.0, 20.0), 2900.0);
    }
}
