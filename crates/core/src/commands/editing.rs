//! Commands that edit many elements at once: split at levels, divided into parts, merged again, spaced evenly, copied along a path,
//! walls taken apart into their layers, saved selections; and what is laid out from a few numbers: grids, levels, walls and railings
//! round slabs, finishes round rooms, openings along a wall, cut and fill.

use super::modelling::{MOST, count, grouped, ids_in, within};
use super::outdoor::{path_of, walls_in};
use super::*;
use crate::model::Wall;

/// `ids`, at least `least` of them.
fn some(c: &str, m: &Model, p: &Value, least: usize) -> Result<Vec<Id>, String> {
    let ids = ids_param(c, m, p)?;
    if ids.len() < least {
        return Err(bad(c, if least > 1 { "select two elements or more: `ids`" } else { "give the elements: `ids`" }));
    }
    Ok(ids)
}

/// The levels strictly between heights `lo` and `hi`, by height.
fn levels_between(m: &Model, lo: f64, hi: f64) -> Vec<(Guid, f64)> {
    let mut out: Vec<(Guid, f64)> =
        m.levels().into_iter().map(|(id, l)| (m.guid(id), l.elevation)).filter(|(_, z)| *z > lo + 10.0 && *z < hi - 10.0).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.dedup_by(|a, b| (a.1 - b.1).abs() < 1.0);
    out
}

pub(super) fn split_at_levels(s: &mut Session, p: &Value) -> R {
    let c = "split_at_levels";
    only(c, p, &["ids", "id"])?;
    let ids = some(c, &s.model, p, 1)?;
    refuse_pinned(c, &s.model, &ids, "split")?;
    let (mut made, mut whole) = (Vec::new(), Vec::new());
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).cloned().ok_or_else(|| bad(c, format!("no element {id}")))?;
        let (lo, hi) = match &e {
            Element::Wall(w) if !w.profile.is_empty() || w.panel_of.is_some() || w.slant != 0.0 => {
                return Err(bad(c, format!("wall {id} leans, has a profile of its own or is a curtain wall's panel: split it by hand")));
            }
            Element::Wall(w) => (m.own_base(w), m.own_top(w)),
            Element::Column(_) | Element::StructuralColumn(_) => m.column_span(&e),
            _ => return Err(bad(c, format!("{id} is a {}: walls and columns split at levels", e.category()))),
        };
        let cuts = levels_between(m, lo, hi);
        if cuts.is_empty() {
            whole.push(id);
            continue;
        }
        // What stands in the wall goes with the piece its middle is in; one across a level is in the way.
        let mut openings = Vec::new();
        for (oid, o) in &m.elements {
            let (Element::Door(h) | Element::Window(h)) = o else { continue };
            if !m.same(h.host, id) {
                continue;
            }
            let foot = lo + h.sill;
            let head = foot + m.opening_type(o).map_or(0.0, |t| t.height);
            if let Some((_, z)) = cuts.iter().find(|(_, z)| *z > foot + 1.0 && *z < head - 1.0) {
                return Err(bad(c, format!("{} {oid} crosses the level at {z}: the wall can't split there", o.category())));
            }
            openings.push((*oid, foot, cuts.iter().rposition(|(_, z)| *z <= foot + 1.0).map(|i| i + 1).unwrap_or(0)));
        }
        let mut pieces = vec![id];
        for i in 0..=cuts.len() {
            let mut piece = e.clone();
            let (level, base) = if i == 0 { (None, lo) } else { (Some(cuts[i - 1].0), cuts[i - 1].1) };
            let top = cuts.get(i);
            match &mut piece {
                Element::Wall(w) => {
                    if let Some(level) = level {
                        (w.level, w.base_offset, w.attach_base) = (level, 0.0, None);
                    }
                    if let Some((top, _)) = top {
                        (w.top_level, w.top_offset, w.attach_top) = (Some(*top), 0.0, None);
                    } else if w.top_level.is_none() {
                        w.height = hundredth(hi - base);
                    }
                    massing::detach(&mut w.params);
                }
                Element::Column(k) | Element::StructuralColumn(k) => {
                    if let Some(level) = level {
                        (k.level, k.base_offset, k.attach_base) = (level, 0.0, None);
                    }
                    if let Some((top, _)) = top {
                        (k.top_level, k.top_offset, k.attach_top) = (Some(*top), 0.0, None);
                    } else if k.top_level.is_none() {
                        k.height = hundredth(hi - base);
                    }
                }
                _ => {}
            }
            let m = s.model_mut();
            if i == 0 {
                m.elements.insert(id, piece);
            } else {
                pieces.push(m.insert(piece));
            }
        }
        for (oid, foot, i) in openings.into_iter().filter(|o| o.2 > 0) {
            let host = s.model.guid(pieces[i]);
            if let Some(Element::Door(o) | Element::Window(o)) = s.model_mut().elements.get_mut(oid) {
                (o.host, o.sill) = (host, hundredth(foot - cuts[i - 1].1));
            }
        }
        made.extend(pieces);
    }
    Ok(json!({"ids": made, "whole": whole}))
}

/// Where the cuts of a length `l` go: `count` equal parts, or parts at most `spacing` long, equal or, `rest`, each whole and the last
/// what is left.
fn cuts(c: &str, p: &Value, l: f64) -> Result<Vec<f64>, String> {
    let (n, spacing) = (!absent(p.get("count")), !absent(p.get("spacing")));
    if n == spacing {
        return Err(bad(c, "give `count`, how many equal parts, or `spacing`, how long each is"));
    }
    if n {
        let n = count(c, p, "count", 2, 2, 1000)?;
        return Ok((1..n).map(|i| l * i as f64 / n as f64).collect());
    }
    let d = within(c, p, "spacing", 1000.0, 50.0, 1_000_000.0)?;
    let parts = (l / d - 1e-6).ceil().max(1.0);
    if parts > 1000.0 {
        return Err(bad(c, "that is more than 1000 parts: space them wider"));
    }
    Ok(if flag(c, p, "rest")? {
        (1..parts as usize).map(|i| d * i as f64).collect()
    } else {
        (1..parts as usize).map(|i| l * i as f64 / parts).collect()
    })
}

pub(super) fn divide(s: &mut Session, p: &Value) -> R {
    let c = "divide";
    only(c, p, &["ids", "id", "count", "spacing", "rest", "gap", "across", "angle"])?;
    let ids = some(c, &s.model, p, 1)?;
    let gap = within(c, p, "gap", 0.0, 0.0, 1000.0)?;
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).cloned().ok_or_else(|| bad(c, format!("no element {id}")))?;
        if let Element::Floor(f) = &e {
            made.extend(divide_floor(s, p, id, f)?);
            continue;
        }
        // From its start, each cut in the piece left over.
        let places: Vec<(P2, Option<f64>)> = match &e {
            Element::Wall(w) => {
                if gap > 0.0 && w.arc != 0.0 {
                    return Err(bad(c, "a curved wall is divided without a `gap`"));
                }
                let axis = Axis::of(w);
                cuts(c, p, axis.length())?.into_iter().map(|x| (axis.at(x, 0.0), None)).collect()
            }
            _ => {
                let g = m.run_geom(&e).ok_or_else(|| bad(c, format!("{id} is a {}: walls, runs and floors are divided", e.category())))?;
                let l = g.length();
                let at = |x: f64| [0, 1, 2].map(|k| g.a[k] + (g.b[k] - g.a[k]) * x / l.max(1e-9));
                cuts(c, p, l)?.into_iter().map(at).map(|q| (P2(q[0], q[1]), g.vertical().then_some(q[2]))).collect()
            }
        };
        made.push(id);
        let mut piece = id;
        for (q, z) in places {
            piece = cut_at(s, piece, q, z, gap)?;
            made.push(piece);
        }
    }
    if made.len() > MOST {
        return Err(bad(c, format!("that is more than {MOST} parts")));
    }
    Ok(json!({"ids": made}))
}

/// Wall or run `id` split at `at`, `gap` between: the id of the far piece.
fn cut_at(s: &mut Session, id: Id, at: P2, z: Option<f64>, gap: f64) -> Result<Id, String> {
    let done = if gap >= 1.0 && z.is_none() {
        modelling::split_with_gap(s, &json!({"id": id, "at": [at.0, at.1], "gap": gap}))?
    } else {
        let mut q = json!({"id": id, "at": [at.0, at.1]});
        if let Some(z) = z {
            q["z"] = json!(z);
        }
        split(s, &q)?
    };
    ids_in(&done).last().copied().ok_or_else(|| bad("divide", "it didn't split"))
}

/// Floor `id` cut into bays: `count` or `spacing` along `angle` (its longest side's way), and `across` it too where given.
fn divide_floor(s: &mut Session, p: &Value, id: Id, f: &Floor) -> Result<Vec<Id>, String> {
    let c = "divide";
    let longest = geom::ring_edges(&f.boundary).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1)));
    let own = longest.map_or(0.0, |(a, b)| (b.1 - a.1).atan2(b.0 - a.0).to_degrees());
    let u = crate::model::heading(angle_param(c, p, "angle")?.unwrap_or(own));
    let mut pieces = vec![id];
    let mut ways = vec![(u, cuts_on(c, p, f, u, None)?)];
    if !absent(p.get("across")) {
        let d = within(c, p, "across", 1000.0, 50.0, 1_000_000.0)?;
        ways.push((u.perp(), cuts_on(c, p, f, u.perp(), Some(d))?));
    }
    for (u, at) in ways {
        for x in at {
            for id in pieces.clone() {
                let Some(Element::Floor(f)) = s.model.elements.get(id) else { continue };
                let (lo, hi) =
                    f.boundary.iter().map(|q| q.dot(u)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
                if x <= lo + 1.0 || x >= hi - 1.0 {
                    continue;
                }
                let (a, b) = (u * x, u * x + u.perp() * 1000.0);
                let done = split(s, &json!({"id": id, "at": [a.0, a.1], "to": [b.0, b.1]}))?;
                pieces.extend(ids_in(&done).into_iter().filter(|k| *k != id));
                if pieces.len() > 1000 {
                    return Err(bad(c, "that is more than 1000 panels: make them larger"));
                }
            }
        }
    }
    Ok(pieces)
}

fn cuts_on(c: &str, p: &Value, f: &Floor, u: P2, spacing: Option<f64>) -> Result<Vec<f64>, String> {
    let (lo, hi) = f.boundary.iter().map(|q| q.dot(u)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let own;
    let p = match spacing {
        Some(d) => {
            own = json!({"spacing": d, "rest": p.get("rest").cloned().unwrap_or(Value::Null)});
            &own
        }
        None => p,
    };
    Ok(cuts(c, p, hi - lo)?.into_iter().map(|x| lo + x).collect())
}

pub(super) fn merge(s: &mut Session, p: &Value) -> R {
    let c = "merge";
    only(c, p, &["ids"])?;
    let mut ids = some(c, &s.model, p, 2)?;
    refuse_pinned(c, &s.model, &ids, "merge")?;
    ids.dedup();
    let m = &s.model;
    let all = |f: fn(&Element) -> bool| ids.iter().all(|id| m.elements.get(*id).is_some_and(f));
    if all(|e| matches!(e, Element::Wall(_))) {
        return merge_walls(s, &ids);
    }
    if all(|e| matches!(e, Element::Floor(_))) {
        return merge_floors(s, &ids);
    }
    if all(|e| e.run().is_some()) {
        return merge_runs(s, &ids);
    }
    Err(bad(c, "all of them are walls, or floors, or runs of one kind"))
}

/// Ends on one line, `ends` each (from, to) with what they belong to: in order along it, or why they are on none.
fn in_line(c: &str, ends: &[(Id, P2, P2)], gap: f64) -> Result<(P2, P2, Vec<Id>), String> {
    let (first, u) = ends
        .iter()
        .max_by(|a, b| a.1.dist(a.2).total_cmp(&b.1.dist(b.2)))
        .map(|e| (e.1, (e.2 - e.1).unit()))
        .ok_or_else(|| bad(c, "nothing to merge"))?;
    let mut spans: Vec<(f64, f64, Id)> = Vec::new();
    for (id, a, b) in ends {
        for q in [a, b] {
            if (*q - first).dot(u.perp()).abs() > 1.0 {
                return Err(bad(c, format!("{id} isn't in line with the others: Align them first")));
            }
        }
        let (x, y) = ((*a - first).dot(u), (*b - first).dot(u));
        spans.push((x.min(y), x.max(y), *id));
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut reach = f64::NEG_INFINITY;
    for (i, (lo, hi, id)) in spans.iter().enumerate() {
        if i > 0 && *lo > reach + gap {
            return Err(bad(c, format!("{id} is {:.0} mm from the one before: they touch, or are at most {gap:.0} mm apart", lo - reach)));
        }
        reach = reach.max(*hi);
    }
    let lo = spans.first().map_or(0.0, |x| x.0);
    Ok((micron(first + u * lo), micron(first + u * reach), spans.into_iter().map(|x| x.2).collect()))
}

/// The most two pieces of one wall or run stand apart to be merged, mm: a joint's width.
const JOINT: f64 = 100.0;

fn merge_walls(s: &mut Session, ids: &[Id]) -> R {
    let c = "merge";
    let m = &s.model;
    let walls: Vec<(Id, Wall)> = ids.iter().filter_map(|id| Some((*id, m.wall(*id)?.clone()))).collect();
    let Some((keep, first)) = walls.first().cloned() else { return Err(bad(c, "nothing to merge")) };
    for (id, w) in &walls {
        if w.arc != 0.0 || !w.profile.is_empty() || w.panel_of.is_some() {
            return Err(bad(c, format!("wall {id} is curved, has a profile of its own or is a panel: straight walls merge")));
        }
        let same = w.type_name == first.type_name
            && w.location == first.location
            && w.slant == first.slant
            && (m.own_base(w) - m.own_base(&first)).abs() < 1.0
            && (m.own_top(w) - m.own_top(&first)).abs() < 1.0;
        if !same {
            return Err(bad(c, format!("wall {id} differs from wall {keep} in its type, its height or its location line")));
        }
    }
    let ends: Vec<_> = walls.iter().map(|(id, w)| (*id, w.start, w.end)).collect();
    let (mut a, mut b, _) = in_line(c, &ends, JOINT)?;
    // The way the first runs, so its exterior stays out.
    let u = (first.end - first.start).unit();
    if (b - a).dot(u) < 0.0 {
        (a, b) = (b, a);
    }
    if let Some((id, _)) = walls.iter().find(|(_, w)| (w.end - w.start).dot(u) < 0.0) {
        return Err(bad(c, format!("wall {id} runs the other way, its exterior on the other side: flip it first")));
    }
    let host = m.guid(keep);
    // Its openings where they stand.
    let mut moved = Vec::new();
    for (oid, e) in &m.elements {
        let (Element::Door(o) | Element::Window(o)) = e else { continue };
        if let Some((_, w)) = walls.iter().find(|(id, _)| m.same(o.host, *id)) {
            moved.push((*oid, (w.start - a).dot(u)));
        }
    }
    let gone: Vec<Id> = ids.iter().copied().filter(|id| *id != keep).collect();
    let others: Vec<(Guid, Guid)> = gone.iter().map(|id| (m.guid(*id), host)).collect();
    let m = s.model_mut();
    for (oid, by) in moved {
        if let Some(Element::Door(o) | Element::Window(o)) = m.elements.get_mut(oid) {
            (o.host, o.offset) = (host, o.offset + by);
        }
    }
    if let Some(Element::Wall(w)) = m.elements.get_mut(keep) {
        (w.start, w.end) = (a, b);
    }
    rehost_made(m, &others);
    delete_ids(s, &gone)?;
    Ok(json!({"ids": [keep]}))
}

/// What is made for elements now merged into another is made for that.
fn rehost_made(m: &mut Model, to: &[(Guid, Guid)]) {
    let ids: Vec<Id> =
        m.elements.iter().filter(|(_, e)| matches!(e, Element::Component(k) if k.made.is_some())).map(|(id, _)| *id).collect();
    for id in ids {
        let Some(Element::Component(k)) = m.elements.get_mut(id) else { continue };
        let Some(made) = k.made.as_deref_mut() else { continue };
        if !made.hosts().iter().any(|h| to.iter().any(|(a, _)| a == h)) {
            continue;
        }
        made.on_copies(&|g| Some(to.iter().find(|(a, _)| *a == g).map_or(g, |(_, b)| *b)));
        if let crate::made::Made::Sweep { hosts, .. }
        | crate::made::Made::Form { hosts, .. }
        | crate::made::Made::Skin { hosts, .. }
        | crate::made::Made::Cladding { hosts, .. }
        | crate::made::Made::Mullions { hosts, .. } = made
        {
            let mut seen = BTreeSet::new();
            hosts.retain(|h| seen.insert(*h));
        }
    }
}

fn merge_runs(s: &mut Session, ids: &[Id]) -> R {
    let c = "merge";
    let m = &s.model;
    let Some(keep) = ids.first().copied() else { return Err(bad(c, "nothing to merge")) };
    let first = m.elements.get(keep).cloned().ok_or_else(|| bad(c, "nothing to merge"))?;
    let (Some(r), Some(g)) = (first.run().cloned(), m.run_geom(&first)) else { return Err(bad(c, format!("{keep} isn't a run"))) };
    if g.vertical() {
        return Err(bad(c, "upright runs aren't merged: draw one"));
    }
    let base = m.elevation(r.level);
    let mut ends = Vec::new();
    let mut heights: Vec<(P2, f64)> = Vec::new();
    for id in ids {
        let e = m.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let Some(q) = e.run() else { return Err(bad(c, format!("{id} isn't a run"))) };
        if e.category() != first.category() || q.type_name != r.type_name || q.system != r.system || q.justify != r.justify {
            return Err(bad(c, format!("{id} differs from {keep} in its kind, its type or its system")));
        }
        ends.push((*id, q.start, q.end));
        let z = m.elevation(q.level) - base;
        heights.extend([(q.start, z + q.offset), (q.end, z + q.end_offset.unwrap_or(q.offset))]);
    }
    let (mut a, mut b, _) = in_line(c, &ends, JOINT)?;
    if (b - a).dot(r.end - r.start) < 0.0 {
        (a, b) = (b, a);
    }
    let at = |p: P2| heights.iter().min_by(|x, y| x.0.dist(p).total_cmp(&y.0.dist(p))).map_or(r.offset, |x| x.1);
    let (za, zb, l) = (at(a), at(b), a.dist(b).max(1e-9));
    for (q, z) in &heights {
        if (za + (zb - za) * q.dist(a) / l - z).abs() > 2.0 {
            return Err(bad(c, "they aren't at one height, nor on one slope"));
        }
    }
    let gone: Vec<Id> = ids.iter().copied().filter(|id| *id != keep).collect();
    let to: Vec<(Guid, Guid)> = gone.iter().map(|id| (m.guid(*id), m.guid(keep))).collect();
    // The unions that stood between them, both their ends on the line within it.
    let spots: Vec<P2> = ends.iter().flat_map(|e| [e.1, e.2]).filter(|q| q.dist(a) > 1.0 && q.dist(b) > 1.0).collect();
    let u = (b - a).unit();
    let unions: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| {
            let Element::Component(k) = e else { return false };
            let ports: Vec<P2> = m.component_connectors(k).into_iter().filter_map(|(_, at, _)| at).map(|p| P2(p[0], p[1])).collect();
            ports.len() == 2 && ports.iter().all(|q| (*q - a).dot(u.perp()).abs() < 2.0 && spots.iter().any(|x| x.dist(*q) < 2.0))
        })
        .map(|(id, _)| *id)
        .collect();
    let m = s.model_mut();
    if let Some(x) = m.elements.get_mut(keep).and_then(Element::run_mut) {
        (x.start, x.end, x.offset) = (a, b, hundredth(za));
        x.end_offset = ((za - zb).abs() > 0.01).then(|| hundredth(zb));
        x.imported = None;
    }
    rehost_made(m, &to);
    let gone: Vec<Id> = gone.into_iter().chain(unions).collect();
    delete_ids(s, &gone)?;
    Ok(json!({"ids": [keep]}))
}

fn merge_floors(s: &mut Session, ids: &[Id]) -> R {
    let c = "merge";
    let m = &s.model;
    let floors: Vec<(Id, Floor)> = ids
        .iter()
        .filter_map(|id| match m.elements.get(*id) {
            Some(Element::Floor(f)) => Some((*id, f.clone())),
            _ => None,
        })
        .collect();
    let Some((keep, first)) = floors.first().cloned() else { return Err(bad(c, "nothing to merge")) };
    for (id, f) in &floors {
        if f.slope != 0.0 || !f.shape.is_empty() {
            return Err(bad(c, format!("floor {id} slopes or has a shaped top: flat floors merge")));
        }
        if f.type_name != first.type_name || (m.elevation(f.level) + f.offset - m.elevation(first.level) - first.offset).abs() > 0.5 {
            return Err(bad(c, format!("floor {id} differs from floor {keep} in its type or its height")));
        }
    }
    let rings: Vec<Vec<P2>> = floors.iter().map(|(_, f)| f.boundary.clone()).collect();
    let mut out: Vec<Vec<P2>> = crate::stairs::united(&rings);
    out.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
    let Some(outer) = out.first().cloned() else { return Err(bad(c, "they make no outline")) };
    let mut openings: Vec<Vec<P2>> = floors.iter().flat_map(|(_, f)| f.openings.clone()).collect();
    for r in out.iter().skip(1) {
        // Another outline apart from the first, or a hole they close between them.
        let mid = geom::triangulate(r).first().map(|t| t.map(|i| r[i])).map(|[a, b, c]| (a + b + c) * (1.0 / 3.0));
        if mid.is_some_and(|q| geom::contains(&outer, q)) {
            openings.push(r.clone());
        } else {
            return Err(bad(c, "they don't all touch: floors that share an edge merge"));
        }
    }
    let gone: Vec<Id> = ids.iter().copied().filter(|id| *id != keep).collect();
    let to: Vec<(Guid, Guid)> = gone.iter().map(|id| (m.guid(*id), m.guid(keep))).collect();
    let m = s.model_mut();
    if let Some(Element::Floor(f)) = m.elements.get_mut(keep) {
        (f.boundary, f.openings) = (tidy(&outer), openings);
        f.sketch = Vec::new();
    }
    rehost_made(m, &to);
    delete_ids(s, &gone)?;
    Ok(json!({"ids": [keep]}))
}

/// The box in plan round element `id`.
fn box_of(m: &Model, id: Id) -> Option<([f64; 3], [f64; 3])> {
    let e = m.elements.get(id)?;
    if let Element::Grid(g) = e {
        let (a, b) = (g.start, g.end);
        return Some(([a.0.min(b.0), a.1.min(b.1), 0.0], [a.0.max(b.0), a.1.max(b.1), 0.0]));
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for (t, _) in crate::view3d::element_triangles(m, id) {
        for q in t {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(q[k]), hi[k].max(q[k]));
            }
        }
    }
    lo.iter().all(|v| v.is_finite()).then_some((lo, hi))
}

pub(super) fn distribute(s: &mut Session, p: &Value) -> R {
    let c = "distribute";
    only(c, p, &["ids", "along", "spacing", "gaps"])?;
    let ids = some(c, &s.model, p, 2)?;
    let mut at = Vec::new();
    for id in &ids {
        let e = s.model.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        // An opening along its own wall.
        let q = match e {
            Element::Door(o) | Element::Window(o) => {
                let (w, axis) = s.model.wall(o.host).map(|w| (w, Axis::of(w))).ok_or_else(|| bad(c, format!("{id} has no wall")))?;
                let _ = w;
                let half = s.model.opening_type(e).map_or(0.0, |t| t.width / 2.0);
                let q = axis.at(s.model.opening_middle(o).0, 0.0);
                ([q.0 - half, q.1 - half, 0.0], [q.0 + half, q.1 + half, 0.0])
            }
            _ => box_of(&s.model, *id).ok_or_else(|| bad(c, format!("{id} has no place in the model")))?,
        };
        at.push((*id, q));
    }
    let mid = |b: &([f64; 3], [f64; 3]), k: usize| (b.0[k] + b.1[k]) / 2.0;
    let spread = |k: usize| {
        let (lo, hi) = at.iter().map(|x| mid(&x.1, k)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
        hi - lo
    };
    // The way they are spread the most: a line at any angle between the two farthest apart.
    let way = choice(c, p, "along", &["auto", "x", "y", "z", "line"], "auto")?;
    let axis: [f64; 3] = match way {
        "x" => [1.0, 0.0, 0.0],
        "y" => [0.0, 1.0, 0.0],
        "z" => [0.0, 0.0, 1.0],
        _ if way == "auto" && spread(1) < spread(0) * 0.05 => [1.0, 0.0, 0.0],
        _ if way == "auto" && spread(0) < spread(1) * 0.05 => [0.0, 1.0, 0.0],
        _ => {
            let mut far = (0.0, [1.0, 0.0, 0.0]);
            for (i, a) in at.iter().enumerate().take(500) {
                for b in at.iter().skip(i + 1).take(500) {
                    let d = P2(mid(&b.1, 0) - mid(&a.1, 0), mid(&b.1, 1) - mid(&a.1, 1));
                    if d.length() > far.0 {
                        let u = d.unit();
                        far = (d.length(), [u.0, u.1, 0.0]);
                    }
                }
            }
            far.1
        }
    };
    let on = |b: &([f64; 3], [f64; 3])| (0..3).map(|k| mid(b, k) * axis[k]).sum::<f64>();
    let half = |b: &([f64; 3], [f64; 3])| (0..3).map(|k| (b.1[k] - b.0[k]) / 2.0 * axis[k].abs()).sum::<f64>();
    at.sort_by(|a, b| on(&a.1).total_cmp(&on(&b.1)));
    let n = at.len();
    let (first, last) = (on(&at[0].1), on(&at[n - 1].1));
    let gaps = flag(c, p, "gaps")?;
    let given = if absent(p.get("spacing")) { None } else { Some(within(c, p, "spacing", 1000.0, 0.0, 1_000_000.0)?) };
    if given.is_none() && n < 3 {
        return Err(bad(c, "three or more are spaced evenly between the first and the last; two take `spacing`"));
    }
    let sizes: Vec<f64> = at.iter().map(|x| half(&x.1) * 2.0).collect();
    let clear = given.unwrap_or_else(|| {
        let inner: f64 = sizes.iter().sum::<f64>() - (sizes[0] + sizes[n - 1]) / 2.0;
        (last - first - inner) / (n - 1) as f64
    });
    let step = given.unwrap_or((last - first) / (n - 1) as f64);
    let mut to = first;
    let mut moved = Vec::new();
    for i in 0..n {
        if i > 0 {
            to += if gaps { sizes[i - 1] / 2.0 + clear + sizes[i] / 2.0 } else { step };
        }
        let d = to - on(&at[i].1);
        if d.abs() < 0.005 {
            continue;
        }
        let by = axis.map(|a| hundredth(a * d));
        move_elements(
            s,
            &if by[2] == 0.0 { json!({"ids": [at[i].0], "by": [by[0], by[1]]}) } else { json!({"ids": [at[i].0], "by": by}) },
        )?;
        moved.push(at[i].0);
    }
    Ok(json!({"ids": moved, "spacing": hundredth(if gaps { clear } else { step })}))
}

pub(super) fn array_path(s: &mut Session, p: &Value) -> R {
    let c = "array_path";
    only(c, p, &["ids", "id", "points", "count", "spacing", "turn", "from", "group"])?;
    let ids = some(c, &s.model, p, 1)?;
    let (pts, closed) = path_of(c, p)?;
    let turn = flag_or(c, p, "turn", true)?;
    let ring: Vec<P2> = pts.iter().copied().chain(closed.then(|| pts.first().copied()).flatten()).collect();
    let long: f64 = ring.windows(2).map(|w| w[0].dist(w[1])).sum();
    let gaps = if absent(p.get("count")) {
        (long / within(c, p, "spacing", 3000.0, 10.0, 1_000_000.0)? - 1e-6).ceil().clamp(1.0, 1e6) as usize
    } else {
        count(c, p, "count", 2, 2, 1000)? - usize::from(!closed)
    };
    let n = gaps + usize::from(!closed);
    if n * ids.len() > MOST {
        return Err(bad(c, format!("{n} of {} elements are more than {MOST}", ids.len())));
    }
    let along = |mut left: f64| {
        let mut at = (ring[0], (ring[1] - ring[0]).unit());
        for w in ring.windows(2) {
            let l = w[0].dist(w[1]);
            let u = (w[1] - w[0]).unit();
            at = (w[0] + u * left.min(l), u);
            if left <= l + 1e-6 {
                break;
            }
            left -= l;
        }
        at
    };
    let (start, way) = along(0.0);
    // They stand at the path's start as they are to `from`: there, unless told.
    let from = point_opt(c, p, "from")?.unwrap_or(start);
    let mut made = Vec::new();
    for i in 0..n {
        let (at, u) = along(long * i as f64 / gaps as f64);
        let by = at - from;
        let here = by.length() < 0.01;
        let angle = if turn { crate::model::normalize_angle((way.cross(u)).atan2(way.dot(u)).to_degrees()) } else { 0.0 };
        if here && angle.abs() < 0.001 {
            continue;
        }
        let new = if here { Vec::new() } else { ids_in(&copy(s, &json!({"ids": ids, "by": [hundredth(by.0), hundredth(by.1)]}))?) };
        let new = if angle.abs() < 0.001 {
            new
        } else if here {
            ids_in(&rotate(s, &json!({"ids": ids, "about": [at.0, at.1], "angle": angle, "copy": true}))?)
        } else {
            rotate(s, &json!({"ids": new, "about": [at.0, at.1], "angle": angle}))?;
            new
        };
        made.extend(new);
    }
    let mut out = grouped(s, c, p, made)?;
    out["spacing"] = json!(hundredth(long / gaps as f64));
    Ok(out)
}

pub(super) fn create_parts(s: &mut Session, p: &Value) -> R {
    let c = "create_parts";
    only(c, p, &["ids", "id"])?;
    let ids = walls_in(c, &s.model, p)?;
    refuse_pinned(c, &s.model, &ids, "take apart")?;
    let (mut made, mut whole) = (Vec::new(), Vec::new());
    for id in ids {
        let m = &s.model;
        let Some(w) = m.wall(id).cloned() else { continue };
        let Some(t) = m.types.wall.get(&w.type_name).cloned() else { continue };
        if t.layers.iter().filter(|l| l.thickness > 0.0).count() < 2 || t.curtain.is_some() {
            whole.push(id);
            continue;
        }
        if w.arc != 0.0 || !w.profile.is_empty() || w.panel_of.is_some() {
            return Err(bad(c, format!("wall {id} is curved, has a profile of its own or is a panel: straight walls are taken apart")));
        }
        let left = (w.end - w.start).unit().perp();
        let (ext, _) = crate::walls::faces(m, &w);
        // The layer that carries keeps the wall, its id and what stands in it.
        let core = t
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.thickness > 0.0)
            .max_by(|a, b| {
                let key = |l: &crate::model::Layer| (l.function == crate::model::Function::Structure, l.thickness);
                let (x, y) = (key(a.1), key(b.1));
                x.0.cmp(&y.0).then(x.1.total_cmp(&y.1))
            })
            .map_or(0, |(i, _)| i);
        let host = m.guid(id);
        let openings: Vec<(Id, f64, f64, f64, f64)> = m
            .elements
            .iter()
            .filter_map(|(oid, e)| {
                let (Element::Door(o) | Element::Window(o)) = e else { return None };
                let size = m.opening_type(e).filter(|_| o.host == host)?;
                Some((*oid, m.opening_middle(o).0, o.sill, size.width, size.height))
            })
            .collect();
        let (base, level) = (m.own_base(&w), w.level);
        let mut from = ext;
        let mut layers = Vec::new();
        for (i, l) in t.layers.iter().enumerate() {
            let mid = from - l.thickness / 2.0;
            from -= l.thickness;
            if l.thickness <= 0.0 {
                continue;
            }
            let name =
                format!("{} {} {}", m.language.word("Part"), if l.material.is_empty() { "-" } else { &l.material }, hundredth(l.thickness));
            layers.push((i, name, mid, l.clone()));
        }
        for (i, name, mid, l) in layers {
            if !s.model.types.wall.contains_key(&name) {
                let mut one = l.clone();
                (one.id, one.guid, one.variable, one.framed) = (Default::default(), Default::default(), false, false);
                let of = crate::model::WallType {
                    thickness: l.thickness,
                    layers: vec![one],
                    curtain: None,
                    framing: None,
                    sweeps: Vec::new(),
                    stack: Vec::new(),
                };
                s.model_mut().types.wall.insert(name.clone(), of);
            }
            let mut part = w.clone();
            (part.start, part.end) = (micron(w.start + left * mid), micron(w.end + left * mid));
            (part.type_name, part.location) = (name, Location::Centre);
            massing::detach(&mut part.params);
            if i == core {
                s.model_mut().elements.insert(id, Element::Wall(part));
                made.push(id);
                continue;
            }
            (part.join, part.room_bounding) = (false, false);
            let new = s.model_mut().insert(Element::Wall(part));
            // Open where the wall's doors and windows are.
            for (_, x, sill, width, height) in &openings {
                let foot = w.start + (w.end - w.start).unit() * *x + left * mid;
                let u = (w.end - w.start).unit() * (*width / 2.0);
                let n = left * (l.thickness / 2.0 + 5.0);
                let ring =
                    [foot - u - n, foot + u - n, foot + u + n, foot - u + n].map(|q| P2(hundredth(q.0 - foot.0), hundredth(q.1 - foot.1)));
                let solid = crate::made::Solid::Extrusion { ring: ring.to_vec(), holes: Vec::new(), height: *height };
                let of = crate::made::Made::Form {
                    name: s.model.language.word("Opening").to_string(),
                    solid,
                    void: true,
                    hosts: vec![s.model.guid(new)],
                    class: String::new(),
                    material: String::new(),
                };
                crate::made::put(s, of, level, [foot.0, foot.1, base + sill], 0.0).map_err(|e| bad(c, e))?;
            }
            made.push(new);
        }
    }
    Ok(json!({"ids": made, "whole": whole}))
}

/// The most saved selections a project holds.
const MOST_SETS: usize = 1000;

pub(super) fn selection_set(s: &mut Session, p: &Value) -> R {
    let c = "selection_set";
    only(c, p, &["name", "ids", "rename", "delete"])?;
    let name = string(c, p, "name")?.map(|n| n.trim().to_string());
    let Some(name) = name else {
        let m = &s.model;
        let sets: Vec<Value> = m
            .selection_sets
            .iter()
            .map(|(n, of)| json!({"name": n, "ids": of.iter().filter_map(|g| m.elements.id(*g)).collect::<Vec<_>>()}))
            .collect();
        return Ok(json!({"sets": sets}));
    };
    if name.is_empty() || name.len() > 100 {
        return Err(bad(c, "`name` is 1 to 100 characters"));
    }
    if flag(c, p, "delete")? {
        s.model_mut().selection_sets.remove(&name).ok_or_else(|| bad(c, format!("there's no saved selection `{name}`")))?;
        return Ok(json!({"deleted": name}));
    }
    if let Some(to) = string(c, p, "rename")? {
        let to = to.trim().to_string();
        if to.is_empty() || to.len() > 100 || s.model.selection_sets.contains_key(&to) {
            return Err(bad(c, format!("`{to}` is taken, or isn't 1 to 100 characters")));
        }
        let m = s.model_mut();
        let of = m.selection_sets.remove(&name).ok_or_else(|| bad(c, format!("there's no saved selection `{name}`")))?;
        m.selection_sets.insert(to.clone(), of);
        return Ok(json!({"name": to}));
    }
    if absent(p.get("ids")) {
        let m = &s.model;
        let of = m.selection_sets.get(&name).ok_or_else(|| bad(c, format!("there's no saved selection `{name}`")))?;
        return Ok(json!({"name": name, "ids": of.iter().filter_map(|g| m.elements.id(*g)).collect::<Vec<_>>()}));
    }
    let ids = some(c, &s.model, p, 1)?;
    if s.model.selection_sets.len() >= MOST_SETS && !s.model.selection_sets.contains_key(&name) {
        return Err(bad(c, format!("a project holds at most {MOST_SETS} saved selections")));
    }
    let of = ids.iter().map(|id| s.model.guid(*id)).collect();
    s.model_mut().selection_sets.insert(name.clone(), of);
    Ok(json!({"name": name, "ids": ids}))
}

/// Spacings: a list of mm, each a number or `n*mm`, or text of them, as `6000, 3*7200, 4500`.
fn spacings(c: &str, p: &Value, key: &str) -> Result<Vec<f64>, String> {
    let wrong = || bad(c, format!("`{key}` is distances in mm, each a number or `3*7200`: [6000, \"3*7200\"] or \"6000, 3*7200\""));
    let parts: Vec<String> = match p.get(key) {
        v if absent(v) => return Ok(Vec::new()),
        Some(Value::String(t)) => t.split([',', ';', ' ']).map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect(),
        Some(Value::Array(a)) => a.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), String::from)).collect(),
        Some(v @ Value::Number(_)) => vec![v.to_string()],
        _ => return Err(wrong()),
    };
    let mut out = Vec::new();
    for t in parts {
        let (n, d) = t.split_once(['*', 'x']).map_or(("1", t.as_str()), |(n, d)| (n.trim(), d.trim()));
        let (n, d): (usize, f64) = (n.parse().map_err(|_| wrong())?, d.parse().map_err(|_| wrong())?);
        if !(1.0..=1_000_000.0).contains(&d) || n == 0 || n + out.len() > 500 {
            return Err(wrong());
        }
        out.extend(std::iter::repeat_n(d, n));
    }
    Ok(out)
}

pub(super) fn grid_system(s: &mut Session, p: &Value) -> R {
    let c = "grid_system";
    only(c, p, &["at", "across", "up", "angle", "past", "columns", "column_type", "level", "numbers_up"])?;
    let (xs, ys) = (spacings(c, p, "across")?, spacings(c, p, "up")?);
    if xs.is_empty() && ys.is_empty() {
        return Err(bad(
            c,
            "give `across`, the distances between the grids that run up the page, `up`, those between the ones across it, or both",
        ));
    }
    let o = point_opt(c, p, "at")?.unwrap_or_default();
    let past = within(c, p, "past", 2000.0, 0.0, 100_000.0)?;
    let u = crate::model::heading(angle_param(c, p, "angle")?.unwrap_or(0.0));
    let v = u.perp();
    let sums = |d: &[f64]| {
        std::iter::once(0.0)
            .chain(d.iter().scan(0.0, |t, x| {
                *t += x;
                Some(*t)
            }))
            .collect::<Vec<f64>>()
    };
    let (gx, gy) = (if xs.is_empty() { Vec::new() } else { sums(&xs) }, if ys.is_empty() { Vec::new() } else { sums(&ys) });
    let (w, h) = (gx.last().copied().unwrap_or(10_000.0), gy.last().copied().unwrap_or(10_000.0));
    // Numbers across the page and letters up it, or the other way about, going on from those there are.
    let swap = flag(c, p, "numbers_up")?;
    let taken: BTreeSet<String> =
        s.model.elements.values().filter_map(|e| if let Element::Grid(g) = e { Some(g.name.clone()) } else { None }).collect();
    let mut numbers = (1..).map(|n: usize| n.to_string()).filter(|n| !taken.contains(n)).collect_first();
    let mut letters = (0..).map(letter).filter(|n| !taken.contains(n)).collect_first();
    let mut made = Vec::new();
    let mut put = |s: &mut Session, a: P2, b: P2, name: Option<String>| -> Result<(), String> {
        let (a, b) = (micron(a), micron(b));
        let mut q = json!({"start": [a.0, a.1], "end": [b.0, b.1]});
        if let Some(n) = name {
            q["name"] = json!(n);
        }
        made.extend(grid(s, &q)?["id"].as_u64());
        Ok(())
    };
    for x in &gx {
        let name = if swap { letters.next() } else { numbers.next() };
        put(s, o + u * *x - v * past, o + u * *x + v * (h + past), name)?;
    }
    for y in &gy {
        let name = if swap { numbers.next() } else { letters.next() };
        put(s, o + v * *y - u * past, o + v * *y + u * (w + past), name)?;
    }
    let mut columns = Vec::new();
    if flag(c, p, "columns")? {
        for x in &gx {
            for y in &gy {
                let q = micron(o + u * *x + v * *y);
                let mut k = json!({"at": [q.0, q.1], "angle": u.1.atan2(u.0).to_degrees()});
                for (from, to) in [("column_type", "type"), ("level", "level")] {
                    if let Some(x) = p.get(from).filter(|v| !v.is_null()) {
                        k[to] = x.clone();
                    }
                }
                columns.extend(structural_column(s, &k)?["id"].as_u64());
            }
        }
    }
    Ok(json!({"ids": made, "columns": columns}))
}

/// The first 2000 of an endless list, one at a time.
trait First: Iterator<Item = String> + Sized {
    fn collect_first(self) -> std::vec::IntoIter<String> {
        self.take(2000).collect::<Vec<_>>().into_iter()
    }
}
impl<T: Iterator<Item = String>> First for T {}

/// Grid letters: A to Z without I and O, then AA, AB, …
fn letter(n: usize) -> String {
    const L: &[u8; 24] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    let one = |k: usize| char::from(L[k % 24]);
    if n < 24 { one(n).to_string() } else { format!("{}{}", one(n / 24 - 1), one(n)) }
}

pub(super) fn level_system(s: &mut Session, p: &Value) -> R {
    let c = "level_system";
    only(c, p, &["heights", "from", "names", "views"])?;
    let up = spacings(c, p, "heights")?;
    if up.is_empty() {
        return Err(bad(c, "`heights` is each storey's height in mm, from the lowest up: \"3600, 5*3000\""));
    }
    let top = s.model.levels().into_iter().map(|(_, l)| l.elevation).fold(f64::NEG_INFINITY, f64::max);
    let mut z =
        if absent(p.get("from")) { if top.is_finite() { top } else { 0.0 } } else { within(c, p, "from", 0.0, -MAX_COORD, MAX_COORD)? };
    let there = |s: &Session, z: f64| s.model.levels().into_iter().any(|(_, l)| (l.elevation - z).abs() < 1.0);
    let names: Vec<String> = match p.get("names") {
        v if absent(v) => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`names` is a list of names"))?,
        None => Vec::new(),
    };
    let mut names = names.into_iter();
    let (mut made, mut kept) = (Vec::new(), Vec::new());
    for h in std::iter::once(0.0).chain(up) {
        z = hundredth(z + h);
        if there(s, z) {
            kept.push(z);
            continue;
        }
        let mut q = json!({"elevation": z});
        if let Some(n) = names.next() {
            q["name"] = json!(n);
        }
        made.extend(level(s, &q)?["id"].as_u64());
    }
    Ok(json!({"ids": made, "kept": kept}))
}

/// A slab's outline, its openings, its level and the height of its top over it.
type Slab = (Vec<P2>, Vec<Vec<P2>>, Guid, f64);

/// Slab `id`, level.
fn slab(c: &str, m: &Model, id: Id) -> Result<Slab, String> {
    match m.elements.get(id) {
        Some(Element::Floor(f)) if f.slope == 0.0 && f.shape.is_empty() => Ok((f.boundary.clone(), f.openings.clone(), f.level, f.offset)),
        Some(Element::Floor(_)) => Err(bad(c, format!("floor {id} slopes: its edge is drawn by hand"))),
        Some(Element::Roof(_)) => {
            // A flat roof's edge at its top.
            let faces = crate::made::forms::faces(m, id, crate::made::Faces::Top).map_err(|e| bad(c, e))?;
            let flat = faces
                .into_iter()
                .filter(|f| f.out[2] > 0.9999)
                .max_by(|a, b| {
                    let area = |f: &crate::made::forms::Face| {
                        f.loops.first().map_or(0.0, |r| geom::area(&r.iter().map(|q| P2(q[0], q[1])).collect::<Vec<_>>()).abs())
                    };
                    area(a).total_cmp(&area(b))
                })
                .ok_or_else(|| bad(c, format!("roof {id} has no flat top: a coping, a gutter or a railing is drawn by hand on it")))?;
            let z = flat.loops.first().and_then(|r| r.first()).map_or(0.0, |q| q[2]);
            let mut rings: Vec<Vec<P2>> = flat.loops.iter().map(|r| r.iter().map(|q| micron(P2(q[0], q[1]))).collect()).collect();
            rings.sort_by(|a, b| geom::area(b).abs().total_cmp(&geom::area(a).abs()));
            let level = m.elements.get(id).and_then(|e| m.level_of(e)).ok_or_else(|| bad(c, format!("{id} has no level")))?;
            let outer = if rings.is_empty() { Vec::new() } else { rings.remove(0) };
            Ok((outer, rings, level, hundredth(z - m.elevation(level))))
        }
        _ => Err(bad(c, format!("{id} isn't a floor or a flat roof"))),
    }
}

pub(super) fn edge_barrier(s: &mut Session, p: &Value) -> R {
    let c = "edge_barrier";
    only(c, p, &["ids", "id", "kind", "type", "height", "inset", "openings", "edges"])?;
    let ids = some(c, &s.model, p, 1)?;
    let wall_kind = choice(c, p, "kind", &["wall", "railing"], "wall")? == "wall";
    let height = within(c, p, "height", 1000.0, 50.0, 100_000.0)?;
    let edges: Vec<usize> = match p.get("edges") {
        v if absent(v) => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`edges` is a list of edges, counted from 0"))?,
        None => Vec::new(),
    };
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let (outer, holes, level, offset) = slab(c, m, id)?;
        // Walls stand on the edge, inside it; a railing 100 mm in.
        let thick = if wall_kind {
            let t = type_param(c, p, m, "wall")?;
            m.types.wall.get(&t).map_or(200.0, |t| t.thickness)
        } else {
            0.0
        };
        let inset = within(c, p, "inset", if wall_kind { 0.0 } else { 100.0 }, -10_000.0, 10_000.0)? + thick / 2.0;
        let mut rings = vec![(outer, 1.0)];
        if flag(c, p, "openings")? {
            rings.extend(holes.into_iter().map(|h| (h, -1.0)));
        }
        for (mut ring, way) in rings {
            // Clockwise, so a wall's exterior, to its left, looks out over the edge.
            if (geom::area(&ring) > 0.0) == (way > 0.0) {
                ring.reverse();
            }
            let line = crate::made::beside(&ring, true, inset);
            let runs: Vec<(Vec<P2>, bool)> = if edges.is_empty() {
                vec![(line, true)]
            } else {
                let n = line.len();
                if let Some(e) = edges.iter().find(|e| **e >= n) {
                    return Err(bad(c, format!("slab {id} has {n} edges, counted from 0: there is no {e}")));
                }
                edges.iter().map(|e| (vec![line[*e], line[(*e + 1) % n]], false)).collect()
            };
            for (line, closed) in runs {
                let mut pts: Vec<Value> = line.iter().map(|q| json!([hundredth(q.0), hundredth(q.1)])).collect();
                let mut q = json!({"level": level, "base_offset": offset});
                if let Some(t) = p.get("type").filter(|v| !v.is_null()) {
                    q["type"] = t.clone();
                }
                if wall_kind {
                    (q["points"], q["closed"], q["height"], q["room_bounding"]) = (json!(pts), json!(closed), json!(height), json!(false));
                    made.extend(ids_in(&wall(s, &q)?));
                } else {
                    if closed && let Some(f) = pts.first().cloned() {
                        pts.push(f);
                    }
                    q["path"] = json!(pts);
                    let r = railing(s, &q)?;
                    made.extend(r["id"].as_u64());
                    made.extend(ids_in(&r));
                }
            }
        }
    }
    Ok(json!({"ids": made}))
}

pub(super) fn finish_walls(s: &mut Session, p: &Value) -> R {
    let c = "finish_walls";
    only(c, p, &["ids", "id", "type", "height", "base_offset"])?;
    let ids = some(c, &s.model, p, 1)?;
    let t = type_param(c, p, &s.model, "wall")?;
    let thick = s.model.types.wall.get(&t).map_or(0.0, |t| t.thickness);
    if thick > 150.0 {
        return Err(bad(c, format!("wall type `{t}` is {thick} mm thick: a finish is thinner than 150 mm; give its `type`")));
    }
    let base = within(c, p, "base_offset", 0.0, -100_000.0, 100_000.0)?;
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let Some(Element::Room(r)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a room"))) };
        let region =
            m.room_region_at(r, crate::model::RoomArea::Finish).ok_or_else(|| bad(c, format!("room {id} is not enclosed by walls")))?;
        let level = r.level;
        let height = within(c, p, "height", hundredth(m.room_height(r).max(100.0)), 10.0, 100_000.0)?;
        let rings: Vec<Vec<P2>> = std::iter::once(region.outer.clone()).chain(region.holes.iter().cloned()).collect();
        let foot = m.elevation(level) + base;
        // What stands in the walls it lies on: the hole each goes through.
        let openings: Vec<(P2, f64, f64, f64, f64)> = m
            .elements
            .values()
            .filter_map(|e| {
                let (Element::Door(o) | Element::Window(o)) = e else { return None };
                let (w, size) = (m.wall(o.host)?, m.opening_type(e)?);
                let axis = Axis::of(w);
                Some((axis.at(m.opening_middle(o).0, 0.0), size.width, m.own_base(w) + o.sill, size.height, m.thickness(w)))
            })
            .collect();
        for (k, mut ring) in rings.into_iter().enumerate() {
            // Its exterior to the wall behind it: clockwise round the room, the other way round what stands free in it.
            if (geom::area(&ring) > 0.0) == (k == 0) {
                ring.reverse();
            }
            let line = crate::made::beside(&ring, true, thick / 2.0 + 0.5);
            let pts: Vec<Value> = line.iter().map(|q| json!([hundredth(q.0), hundredth(q.1)])).collect();
            let q = json!({"points": pts, "closed": true, "type": t, "level": level, "base_offset": base, "height": height, "room_bounding": false});
            for id in ids_in(&wall(s, &q)?) {
                made.push(id);
                let Some(w) = s.model.wall(id).cloned() else { continue };
                let u = (w.end - w.start).unit();
                let l = w.start.dist(w.end);
                for (at, width, sill, high, behind) in &openings {
                    let (x, d) = ((*at - w.start).dot(u), (*at - w.start).dot(u.perp()));
                    if x + width / 2.0 < 1.0
                        || x - width / 2.0 > l - 1.0
                        || d < -1.0
                        || d > behind + thick + 5.0
                        || sill + high < foot
                        || *sill > foot + height
                    {
                        continue;
                    }
                    let on = w.start + u * x;
                    let (a, n) = (u * (width / 2.0), u.perp() * (thick / 2.0 + 5.0));
                    let ring: Vec<P2> = [P2(0.0, 0.0) - a - n, a - n, a + n, n - a].map(|q| P2(hundredth(q.0), hundredth(q.1))).to_vec();
                    // Down past its foot where a door goes to the floor.
                    let from = if *sill <= foot + 1.0 { foot - 10.0 } else { *sill };
                    let of = crate::made::Made::Form {
                        name: s.model.language.word("Opening").to_string(),
                        solid: crate::made::Solid::Extrusion { ring, holes: Vec::new(), height: hundredth(sill + high - from) },
                        void: true,
                        hosts: vec![s.model.guid(id)],
                        class: String::new(),
                        material: String::new(),
                    };
                    crate::made::put(s, of, level, [on.0, on.1, from], 0.0).map_err(|e| bad(c, e))?;
                }
            }
        }
    }
    Ok(json!({"ids": made}))
}

pub(super) fn openings_along(s: &mut Session, p: &Value) -> R {
    let c = "openings_along";
    only(c, p, &["ids", "id", "kind", "type", "family", "count", "spacing", "margin", "sill"])?;
    let ids = walls_in(c, &s.model, p)?;
    let windows = choice(c, p, "kind", &["window", "door"], "window")? == "window";
    let margin = within(c, p, "margin", 0.0, 0.0, 100_000.0)?;
    let mut made = Vec::new();
    for id in ids {
        let l = s.model.wall(id).map_or(0.0, |w| Axis::of(w).length()) - 2.0 * margin;
        if l < 100.0 {
            return Err(bad(c, format!("wall {id} is shorter than its margins")));
        }
        // Each in the middle of its share of the wall.
        let n = if absent(p.get("count")) {
            (l / within(c, p, "spacing", 3000.0, 100.0, 1_000_000.0)?).floor().clamp(1.0, 1001.0) as usize
        } else {
            count(c, p, "count", 1, 1, 1000)?
        };
        if n > 1000 {
            return Err(bad(c, "that is more than 1000: space them wider"));
        }
        for i in 0..n {
            let mut q = json!({"wall": id, "offset": hundredth(margin + l * (i as f64 + 0.5) / n as f64)});
            for k in ["type", "family", "sill"] {
                if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
                    q[k] = v.clone();
                }
            }
            made.extend(if windows { window(s, &q)? } else { door(s, &q)? }["id"].as_u64());
        }
    }
    Ok(json!({"ids": made}))
}

pub(super) fn cut_and_fill(s: &mut Session, p: &Value) -> R {
    let c = "cut_and_fill";
    only(c, p, &["existing", "proposed", "step", "boundary"])?;
    let m = &s.model;
    let id_of = |key: &str| element_id(c, m, p.get(key).unwrap_or(&Value::Null));
    let (a, b) = (id_of("existing")?, id_of("proposed")?);
    if a == b {
        return Err(bad(c, "`existing` and `proposed` are two grounds"));
    }
    let of = |id: Id| -> Result<Vec<P2>, String> {
        match m.elements.get(id) {
            Some(Element::Toposolid(t)) => Ok(t.boundary.clone()),
            _ => Err(bad(c, format!("{id} isn't a toposolid"))),
        }
    };
    let (ra, rb) = (of(a)?, of(b)?);
    let clip = if absent(p.get("boundary")) { None } else { Some(points(c, p, "boundary")?).filter(|r| r.len() > 2) };
    let bounds = |r: &[P2]| geom::ring_box(r, 0.0);
    let (x, y) = (bounds(&ra), bounds(&rb));
    let (lo, hi) = (P2(x[0].max(y[0]), x[1].max(y[1])), P2(x[2].min(y[2]), x[3].min(y[3])));
    if hi.0 - lo.0 < 1.0 || hi.1 - lo.1 < 1.0 {
        return Err(bad(c, "the two grounds don't overlap"));
    }
    let auto = ((hi.0 - lo.0) * (hi.1 - lo.1) / 40_000.0).sqrt().max(100.0);
    let step = within(c, p, "step", hundredth(auto), 50.0, 100_000.0)?;
    let (nx, ny) = (((hi.0 - lo.0) / step).ceil(), ((hi.1 - lo.1) / step).ceil());
    if nx * ny > 250_000.0 {
        return Err(bad(c, format!("a `step` of {step} mm makes {:.0} squares: more than 250000", nx * ny)));
    }
    let solids = crate::view3d::solids(m);
    let top = |id: Id| solids.iter().find(|x| x.owner() == id).ok_or_else(|| bad(c, format!("{id} has no shape")));
    let (sa, sb) = (top(a)?, top(b)?);
    let (dx, dy) = ((hi.0 - lo.0) / nx, (hi.1 - lo.1) / ny);
    let (mut cut, mut fill, mut area, mut deepest, mut highest) = (0.0, 0.0, 0.0, 0.0_f64, 0.0_f64);
    for i in 0..nx as usize {
        for j in 0..ny as usize {
            let q = P2(lo.0 + dx * (i as f64 + 0.5), lo.1 + dy * (j as f64 + 0.5));
            if !sa.over(q) || !sb.over(q) || clip.as_ref().is_some_and(|r| !geom::contains(r, q)) {
                continue;
            }
            let d = sb.z_at(q).1 - sa.z_at(q).1;
            area += dx * dy;
            if d > 0.0 {
                fill += d * dx * dy;
            } else {
                cut -= d * dx * dy;
            }
            (deepest, highest) = (deepest.min(d), highest.max(d));
        }
    }
    let m3 = |v: f64| (v / 1e9 * 1000.0).round() / 1000.0;
    Ok(json!({"cut_m3": m3(cut), "fill_m3": m3(fill), "net_m3": m3(fill - cut), "area_m2": (area / 1e6 * 100.0).round() / 100.0,
        "deepest_cut": hundredth(-deepest), "highest_fill": hundredth(highest), "step": hundredth(dx.max(dy))}))
}
