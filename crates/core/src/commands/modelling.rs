//! Commands that place many elements from a few, or what goes with others: arrays, parallel runs, caps, runs into a main,
//! hangers, insulation, flexible runs, sweeps along walls, floors and roofs, beam systems, braces, trusses, joined geometry,
//! split with a gap, stacked walls and model text ([`crate::made`] holds the shapes that follow what they are made for).

use super::*;
use crate::made::{self, Along, Array, Hanging, Joint, MAX_PROFILE, Made, Step, TypeSweep, beside};
use crate::model::{Component, Insulation};
use crate::view3d::sub;

/// The most elements one command makes.
pub(super) const MOST: usize = 5000;

pub(super) type P3 = [f64; 3];

/// Number `key` from `lo` to `hi`, or `default`.
pub(super) fn within(c: &str, p: &Value, key: &str, default: f64, lo: f64, hi: f64) -> Result<f64, String> {
    let v = num(c, p, key)?.unwrap_or(default);
    if (lo..=hi).contains(&v) { Ok(v) } else { Err(bad(c, format!("`{key}` is {lo} to {hi}, not {v}"))) }
}

/// Whole number `key` from `lo` to `hi`, or `default`.
pub(super) fn count(c: &str, p: &Value, key: &str, default: usize, lo: usize, hi: usize) -> Result<usize, String> {
    let v = within(c, p, key, default as f64, lo as f64, hi as f64)?;
    if v.fract() == 0.0 { Ok(v as usize) } else { Err(bad(c, format!("`{key}` is a whole number, not {v}"))) }
}

/// The ids a command's reply lists.
pub(super) fn ids_in(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

pub(super) fn array(s: &mut Session, p: &Value) -> R {
    let c = "array";
    only(c, p, &["ids", "id", "mode", "count", "by", "last", "about", "angle", "group"])?;
    let mut ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the elements to repeat: `ids`"));
    }
    let n = count(c, p, "count", 2, 2, 1000)?;
    if ids.len() * n > MOST {
        return Err(bad(c, format!("{n} of {} elements are more than {MOST}", ids.len())));
    }
    let last = flag(c, p, "last")?;
    let mut group = None;
    if flag(c, p, "group")? {
        let made = crate::groups::commands::create_group(s, &json!({"ids": ids}))?;
        let id = made["id"].as_u64().ok_or_else(|| bad(c, "no group could be made of them"))?;
        ids = vec![id];
        group = Some(id);
    }
    let step = match choice(c, p, "mode", &["linear", "radial"], "linear")? {
        "linear" => {
            let (by, dz) = shift_param(c, p)?;
            if by.length() < TOL && dz.abs() < TOL {
                return Err(bad(c, "`by` is how far each copy is from the one before (or, with `last`, the last from the first)"));
            }
            Step::Linear { by: [by.0, by.1, dz] }
        }
        _ => {
            let about = point_req(c, p, "about")?;
            let angle = within(c, p, "angle", 360.0, -360.0, 360.0)?;
            if angle.abs() < 0.01 {
                return Err(bad(c, "`angle` is how far each copy turns from the one before (or, with `last`, the last from the first)"));
            }
            Step::Radial { about, angle }
        }
    };
    let mut array = Array { items: vec![ids.iter().map(|id| s.model.guid(*id)).collect()], step, last };
    let mut made = Vec::new();
    for i in 1..n {
        let new = array_copy(s, &array.step, &ids, array.place(i, n))?;
        array.items.push(new.iter().map(|id| s.model.guid(*id)).collect());
        made.extend(new);
    }
    let m = s.model_mut();
    drop_dead_arrays(m);
    m.arrays.push(array);
    let mut out = json!({"ids": made, "count": n});
    if let Some(g) = group {
        out["group"] = json!(g);
    }
    Ok(out)
}

/// Elements `ids` copied to `place` from where they stand: shifted, or turned about the array's middle.
fn array_copy(s: &mut Session, step: &Step, ids: &[Id], place: P3) -> Result<Vec<Id>, String> {
    Ok(ids_in(&match step {
        Step::Linear { .. } => copy(s, &json!({"ids": ids, "by": place}))?,
        Step::Radial { about, .. } => rotate(s, &json!({"ids": ids, "about": [about.0, about.1], "angle": place[0], "copy": true}))?,
    }))
}

/// Forgets the arrays fewer than two of whose items are left.
fn drop_dead_arrays(m: &mut Model) {
    let live: Vec<Array> =
        m.arrays.iter().filter(|a| a.items.iter().filter(|i| i.iter().any(|g| m.elements.id(*g).is_some())).count() > 1).cloned().collect();
    m.arrays = live;
}

pub(super) fn edit_array(s: &mut Session, p: &Value) -> R {
    let c = "edit_array";
    only(c, p, &["id", "count", "by", "angle", "last", "forget"])?;
    let id = element_id(c, &s.model, p.get("id").unwrap_or(&Value::Null))?;
    let g = s.model.guid(id);
    let k = s
        .model
        .arrays
        .iter()
        .rposition(|a| a.items.iter().flatten().any(|x| *x == g))
        .ok_or_else(|| bad(c, format!("{id} isn't in an array: `array` makes one")))?;
    let old = s.model.arrays[k].clone();
    if flag(c, p, "forget")? {
        s.model_mut().arrays.remove(k);
        return Ok(json!({"ids": [], "count": old.items.len()}));
    }
    let n = count(c, p, "count", old.items.len(), 2, 1000)?;
    let mut new = old.clone();
    if !absent(p.get("last")) {
        new.last = flag(c, p, "last")?;
    }
    match &mut new.step {
        Step::Linear { by } => {
            if !absent(p.get("angle")) {
                return Err(bad(c, "this array is linear: give `by`"));
            }
            if !absent(p.get("by")) {
                let (d, dz) = shift_param(c, p)?;
                *by = [d.0, d.1, dz];
            }
            if by.iter().all(|v| v.abs() < TOL) {
                return Err(bad(c, "`by` is how far its elements stand apart"));
            }
        }
        Step::Radial { angle, .. } => {
            if !absent(p.get("by")) {
                return Err(bad(c, "this array is radial: give `angle`"));
            }
            *angle = within(c, p, "angle", *angle, -360.0, 360.0)?;
            if angle.abs() < 0.01 {
                return Err(bad(c, "`angle` is how far its elements turn from one another"));
            }
        }
    }
    let live = |s: &Session, item: &[Guid]| -> Vec<Id> { item.iter().filter_map(|g| s.model.elements.id(*g)).collect() };
    let gone: Vec<Id> = new.items.iter().skip(n).flat_map(|i| live(s, i)).collect();
    new.items.truncate(n);
    let from = new.items.iter().position(|i| !live(s, i).is_empty()).ok_or_else(|| bad(c, "none of its first elements is left"))?;
    if live(s, &new.items[from]).len() * n > MOST {
        return Err(bad(c, format!("{n} are more than {MOST} elements")));
    }
    if !gone.is_empty() {
        delete(s, &json!({"ids": gone}))?;
    }
    // Each goes from where it stood to where it stands now, what was moved by hand with it.
    for i in 0..new.items.len() {
        let ids = live(s, &new.items[i]);
        let by = sub(new.place(i, n), old.place(i, old.items.len()));
        if ids.is_empty() || by.iter().all(|v| v.abs() < 1e-6) {
            continue;
        }
        match &new.step {
            Step::Linear { .. } => move_elements(s, &json!({"ids": ids, "by": by}))?,
            Step::Radial { about, .. } => rotate(s, &json!({"ids": ids, "about": [about.0, about.1], "angle": by[0]}))?,
        };
    }
    let mut made = Vec::new();
    let source = live(s, &new.items[from]);
    for i in new.items.len()..n {
        let ids = array_copy(s, &new.step, &source, sub(new.place(i, n), new.place(from, n)))?;
        new.items.push(ids.iter().map(|id| s.model.guid(*id)).collect());
        made.extend(ids);
    }
    if let Some(a) = s.model_mut().arrays.get_mut(k) {
        *a = new;
    }
    Ok(json!({"ids": made, "deleted": gone.len(), "count": n}))
}

/// A path runs make: the runs in order, its corners, and whether it closes.
type Path = (Vec<Id>, Vec<P2>, bool);

/// The paths runs `ids` make: each the runs in it in order, and its corners; those joined end to end by a fitting or at a point.
fn paths_of(c: &str, m: &Model, ids: &[Id]) -> Result<Vec<Path>, String> {
    struct End {
        run: usize,
        end: bool,
        at: P3,
    }
    let mut runs = Vec::new();
    for id in ids {
        let e = m.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let (Some(r), Some(g)) = (e.run(), m.run_geom(e)) else {
            // Fittings picked with their runs are made anew.
            if matches!(e, Element::Component(_)) {
                continue;
            }
            return Err(bad(c, format!("{id} is a {}, not a pipe, a duct, a conduit or a cable tray", e.category())));
        };
        if g.vertical() || r.end_offset.is_some_and(|z| (z - r.offset).abs() > TOL) {
            return Err(bad(c, format!("{id} isn't level: parallel runs are made of level ones")));
        }
        runs.push((*id, r.clone(), g));
    }
    if runs.is_empty() {
        return Err(bad(c, "give the runs to go along: `ids`"));
    }
    let near = |a: P3, b: P3| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) < 1.5;
    let ends: Vec<End> = runs
        .iter()
        .enumerate()
        .flat_map(|(i, (_, _, g))| [End { run: i, end: false, at: g.a }, End { run: i, end: true, at: g.b }])
        .collect();
    let fittings: Vec<Vec<P3>> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Component(k) => Some(m.component_connectors(k).into_iter().filter_map(|(_, at, _)| at).collect::<Vec<_>>()),
            _ => None,
        })
        .filter(|ports| ports.len() == 2)
        .collect();
    // Which end each end goes on to.
    let next = |i: usize| -> Option<usize> {
        let e = &ends[i];
        let same = |j: usize| {
            let (a, b) = (&runs[e.run].1, &runs[ends[j].run].1);
            ends[j].run != e.run && a.type_name == b.type_name && a.level == b.level && (a.offset - b.offset).abs() < TOL
        };
        (0..ends.len()).filter(|j| same(*j)).find(|j| {
            near(e.at, ends[*j].at)
                || fittings.iter().any(|ports| ports.iter().any(|p| near(*p, e.at)) && ports.iter().any(|p| near(*p, ends[*j].at)))
        })
    };
    let mut done = vec![false; runs.len()];
    let mut out = Vec::new();
    // Paths first from their open ends, then what is left, which closes on itself.
    let order: Vec<usize> = (0..ends.len()).filter(|i| next(*i).is_none()).chain(0..ends.len()).collect();
    for start in order {
        if done[ends[start].run] {
            continue;
        }
        let first = ends[start].at;
        let (mut path, mut pts, mut at, mut closed) = (Vec::new(), vec![P2(first[0], first[1])], start, false);
        loop {
            let run = ends[at].run;
            done[run] = true;
            path.push(runs[run].0);
            let out_end = if ends[at].end { at - 1 } else { at + 1 };
            let here = P2(ends[out_end].at[0], ends[out_end].at[1]);
            let Some(j) = next(out_end) else {
                pts.push(here);
                break;
            };
            let (g, h) = (&runs[run].2, &runs[ends[j].run].2);
            let flat = |p: P3| P2(p[0], p[1]);
            let corner =
                geom::line_intersection(flat(g.a), flat(g.b), flat(h.a), flat(h.b)).unwrap_or_else(|| (here + flat(ends[j].at)) * 0.5);
            if done[ends[j].run] {
                closed = j == start;
                if closed && let Some(p) = pts.first_mut() {
                    *p = corner;
                } else {
                    pts.push(here);
                }
                break;
            }
            pts.push(corner);
            at = j;
        }
        out.push((path, pts, closed));
    }
    Ok(out)
}

pub(super) fn parallel_runs(s: &mut Session, p: &Value) -> R {
    let c = "parallel_runs";
    only(c, p, &["ids", "id", "count", "spacing", "side", "rows", "row_spacing", "fittings"])?;
    let ids = ids_param(c, &s.model, p)?;
    let across = count(c, p, "count", 2, 1, 100)?;
    let up = count(c, p, "rows", 1, 1, 100)?;
    let spacing = within(c, p, "spacing", 500.0, 1.0, 100_000.0)?;
    let row = within(c, p, "row_spacing", 500.0, -100_000.0, 100_000.0)?;
    let side = if choice(c, p, "side", &["left", "right"], "right")? == "left" { -1.0 } else { 1.0 };
    if across * up < 2 {
        return Err(bad(c, "`count` across times `rows` up is how many there are with the first: give 2 or more"));
    }
    let paths = paths_of(c, &s.model, &ids)?;
    if paths.iter().map(|(r, ..)| r.len()).sum::<usize>() * across * up > MOST {
        return Err(bad(c, format!("that makes more than {MOST} runs")));
    }
    let (mut made, mut fittings, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for (path, pts, closed) in paths {
        let Some(e) = path.first().and_then(|id| s.model.elements.get(*id)).cloned() else { continue };
        let Some(r) = e.run() else { continue };
        let want = flag_or(c, p, "fittings", crate::fittings::category(e.category()).is_some())?;
        for j in 0..up {
            for i in 0..across {
                if i + j == 0 {
                    continue;
                }
                let line: Vec<Value> = beside(&pts, closed, side * spacing * i as f64).iter().map(|q| json!([q.0, q.1])).collect();
                let mut q = json!({"points": line, "closed": closed, "type": r.type_name, "level": r.level, "offset": r.offset + row * j as f64,
                    "justify": r.justify, "system": r.system});
                if want && crate::fittings::category(e.category()).is_some() {
                    q["fittings"] = json!(true);
                }
                let done = chain(s, &q, e.category())?;
                let new = ids_in(&done);
                for id in &new {
                    if let Some(x) = s.model_mut().elements.get_mut(*id).and_then(Element::run_mut) {
                        (x.insulation, x.params) = (r.insulation.clone(), r.params.clone());
                    }
                }
                made.extend(new);
                fittings.extend(done["fittings"].as_array().cloned().unwrap_or_default());
                notes.extend(done["notes"].as_array().cloned().unwrap_or_default());
            }
        }
    }
    Ok(json!({"ids": made, "fittings": fittings, "notes": notes}))
}

/// The ends of run `id` nothing is joined to.
fn open_ends(m: &Model, id: Id) -> Vec<bool> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let Some(g) = m.run_geom(e) else { return Vec::new() };
    let near = |a: P3, b: P3| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) < 1.5;
    [(false, g.a), (true, g.b)]
        .into_iter()
        .filter(|(_, at)| {
            !m.elements.iter().any(|(o, x)| match x {
                Element::Component(k) => m.component_connectors(k).into_iter().any(|(_, q, _)| q.is_some_and(|q| near(q, *at))),
                x if *o != id && x.category() == e.category() => m.run_geom(x).is_some_and(|h| {
                    let l = h.length().max(1e-9);
                    let d: P3 = std::array::from_fn(|i| (h.b[i] - h.a[i]) / l);
                    let t = (0..3).map(|i| (at[i] - h.a[i]) * d[i]).sum::<f64>().clamp(0.0, l);
                    near(std::array::from_fn(|i| h.a[i] + d[i] * t), *at)
                }),
                _ => false,
            })
        })
        .map(|(end, _)| end)
        .collect()
}

pub(super) fn cap_open_ends(s: &mut Session, p: &Value) -> R {
    let c = "cap_open_ends";
    only(c, p, &["ids", "id"])?;
    let ids = ids_param(c, &s.model, p)?;
    let mut made = Vec::new();
    for id in ids {
        let Some(e) = s.model.elements.get(id) else { continue };
        if crate::fittings::category(e.category()).is_none() {
            continue;
        }
        let Some(level) = e.run().map(|r| r.level) else { continue };
        for end in open_ends(&s.model, id) {
            let run = s.model.guid(id);
            made.push(made::put(s, Made::Cap { run, end }, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?);
        }
    }
    if made.is_empty() {
        return Err(bad(c, "none of them has an open end: give pipes, ducts or cable trays that end on nothing"));
    }
    Ok(json!({"ids": made}))
}

pub(super) fn connect_into(s: &mut Session, p: &Value) -> R {
    let c = "connect_into";
    only(c, p, &["id", "ids", "run", "type"])?;
    let m = &s.model;
    let run = element_id(c, m, p.get("run").unwrap_or(&Value::Null))?;
    if absent(p.get("ids")) {
        let id = element_id(c, m, p.get("id").unwrap_or(&Value::Null))?;
        return connect_one(s, p, id, run);
    }
    // One after the other, each into the piece of the run beside it: a tee splits it.
    let ids = ids_param(c, m, p)?;
    let (category, line) = m
        .elements
        .get(run)
        .and_then(|e| Some((e.category(), m.run_geom(e)?)))
        .ok_or_else(|| bad(c, format!("{run} isn't a pipe, a duct or a cable tray")))?;
    let (mut made, mut fittings, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    for id in &ids {
        let m = &s.model;
        let Some(Element::Component(comp)) = m.elements.get(*id) else {
            return Err(bad(c, format!("{id} isn't a component: give fixtures, terminals or equipment with connectors")));
        };
        let at = comp.at;
        let flat = |q: P3| P2(q[0], q[1]);
        let on = |q: P3| {
            let (d, l) = (sub(line.b, line.a), line.length().max(1e-9));
            let t = (view3d::dot(sub(q, line.a), d) / (l * l)).clamp(0.0, 1.0);
            let r = sub(q, view3d::add(line.a, view3d::mul(d, t)));
            view3d::dot(r, r) < 4.0
        };
        let piece = m
            .elements
            .iter()
            .filter(|(_, e)| e.category() == category)
            .filter_map(|(x, e)| Some((*x, m.run_geom(e)?)))
            .filter(|(_, g)| on(g.a) && on(g.b))
            .min_by(|(_, x), (_, y)| {
                geom::dist_to_segment(at, flat(x.a), flat(x.b)).total_cmp(&geom::dist_to_segment(at, flat(y.a), flat(y.b)))
            })
            .map_or(run, |(x, _)| x);
        // What can't be joined is said, and the rest are.
        let before = Arc::clone(&s.model);
        match connect_one(s, p, *id, piece) {
            Ok(v) => {
                made.extend(ids_in(&v));
                fittings.extend(v["fittings"].as_array().into_iter().flatten().filter_map(Value::as_u64));
                notes.extend(v["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
            }
            Err(e) => {
                s.model = before;
                notes.push(e.trim_start_matches("connect_into: ").to_string());
            }
        }
    }
    if made.is_empty() {
        return Err(bad(c, notes.first().cloned().unwrap_or_else(|| "give the components to join: `ids`".into())));
    }
    made.retain(|id| s.model.elements.contains_key(*id));
    fittings.retain(|id| s.model.elements.contains_key(*id));
    Ok(json!({"ids": made, "fittings": fittings, "notes": notes}))
}

/// Component `id` joined to run `main` by its free connector nearest it.
fn connect_one(s: &mut Session, p: &Value, id: Id, main: Id) -> R {
    let c = "connect_into";
    let m = &s.model;
    let Some(Element::Component(comp)) = m.elements.get(id) else {
        return Err(bad(c, format!("{id} isn't a component: give a fixture, a terminal or equipment with a connector")));
    };
    let e = m.elements.get(main).ok_or_else(|| bad(c, format!("no element {main}")))?;
    let category = e.category();
    let (Some(r), Some(g), Some(t)) = (e.run().cloned(), m.run_geom(e), m.run_type(e).cloned()) else {
        return Err(bad(c, format!("{main} is a {category}, not a pipe, a duct or a cable tray")));
    };
    if crate::fittings::category(category).is_none() {
        return Err(bad(c, format!("a {category} takes no branch")));
    }
    let near = |a: P3, b: P3| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) < 1.5;
    let taken =
        |at: P3| m.elements.values().any(|x| x.category() == category && m.run_geom(x).is_some_and(|h| near(h.a, at) || near(h.b, at)));
    let flat = |q: P3| P2(q[0], q[1]);
    let free: Vec<(crate::family::ConnectorValues, P3, P3)> = m
        .component_connectors(comp)
        .into_iter()
        .filter_map(|(k, at, way)| Some((k, at?, way?)))
        .filter(|(k, at, _)| k.kind.run_category() == Some(category) && !taken(*at))
        .collect();
    let (k, at, way) = free
        .into_iter()
        .min_by(|a, b| {
            geom::dist_to_segment(flat(a.1), flat(g.a), flat(g.b)).total_cmp(&geom::dist_to_segment(flat(b.1), flat(g.a), flat(g.b)))
        })
        .ok_or_else(|| bad(c, format!("{id} has no free {category} connector")))?;
    // The way there: out of the connector, up or down to the main's height, and square to it.
    let foot = |q: P2| -> Result<(P2, f64), String> {
        if g.vertical() {
            return Ok((flat(g.a), q.0 * 0.0));
        }
        let (a, b) = (flat(g.a), flat(g.b));
        let u = (b - a).unit();
        let l = a.dist(b);
        let along = (q - a).dot(u);
        if along < TOL || along > l - TOL {
            return Err(bad(c, format!("{id} isn't beside {main}: square to it, the run would miss its end")));
        }
        Ok((a + u * along, g.a[2] + (g.b[2] - g.a[2]) * along / l))
    };
    let size = k.size.unwrap_or(t.width).max(1.0);
    let mut route: Vec<P3> = vec![at];
    let start = if way[2].abs() > 0.7 {
        flat(at)
    } else {
        let stub = (size * 1.5).max(150.0);
        let d = P2(way[0], way[1]).unit();
        flat(at) + d * stub
    };
    let (mut end, mut z) = foot(start)?;
    if g.vertical() {
        z = at[2];
    }
    if way[2].abs() > 0.7 {
        if (z - at[2]) * way[2] < TOL {
            return Err(bad(c, format!("{id}'s connector faces {}, away from {main}", if way[2] > 0.0 { "up" } else { "down" })));
        }
        route.push([at[0], at[1], z]);
    } else {
        let d = P2(way[0], way[1]).unit();
        // Straight on where it faces the main at its height.
        let ahead = (end - flat(at)).unit().dot(d) > 0.9999 && (z - at[2]).abs() < 1.0;
        if !ahead {
            route.push([start.0, start.1, at[2]]);
            if (z - at[2]).abs() >= 1.0 {
                route.push([start.0, start.1, z]);
            }
        } else {
            end = foot(flat(at))?.0;
            z = at[2];
        }
    }
    route.push([end.0, end.1, z]);
    route.dedup_by(|a, b| near(*a, *b));
    if route.len() < 2 {
        return Err(bad(c, format!("{id}'s connector is on {main} already")));
    }
    let name = match string(c, p, "type")? {
        Some(n) => n,
        None => {
            let (round, w, d) = match (category, k.height) {
                (_, Some(h)) => (false, size, h),
                ("cabletray", None) => (false, size, t.depth),
                _ => (true, size, size),
            };
            crate::run_props::type_for(s, category, (&r.type_name, t), round, w, d)
        }
    };
    let elevation = s.model.elevation(r.level);
    let mut made = Vec::new();
    for w in route.windows(2) {
        let q = json!({"points": [[w[0][0], w[0][1]], [w[1][0], w[1][1]]], "type": name, "level": r.level, "offset": hundredth(w[0][2] - elevation),
            "end_offset": hundredth(w[1][2] - elevation), "justify": "centre", "system": r.system});
        made.extend(ids_in(&chain(s, &q, category)?));
    }
    let placed = crate::fittings::place(s, &made, &crate::fittings::Options::default())?;
    Ok(json!({"ids": made, "fittings": placed.fittings, "notes": placed.notes}))
}

pub(super) fn hanger(s: &mut Session, p: &Value) -> R {
    let c = "hanger";
    only(c, p, &["ids", "id", "spacing", "first", "shape", "rod", "top", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    let spacing = within(c, p, "spacing", 1500.0, 100.0, 100_000.0)?;
    let first = within(c, p, "first", 300.0, 0.0, 100_000.0)?;
    let rod = within(c, p, "rod", 10.0, 4.0, 50.0)?;
    let top = num(c, p, "top")?;
    let material = made_material(c, &s.model, p)?;
    let shape = choice(c, p, "shape", &["auto", "clevis", "trapeze"], "auto")?.to_string();
    let (mut made, mut left) = (Vec::new(), Vec::new());
    for id in ids {
        let m = &s.model;
        let Some(e) = m.elements.get(id) else { continue };
        let (Some(r), Some(g)) = (e.run(), m.run_geom(e)) else { continue };
        if !matches!(e.category(), "pipe" | "duct" | "conduit" | "cabletray") || g.vertical() {
            continue;
        }
        let (l, level, run) = (g.length(), r.level, m.guid(id));
        let shape = match shape.as_str() {
            "clevis" if !g.round => return Err(bad(c, format!("{id} isn't round: a clevis hangs a round run, a trapeze any"))),
            "clevis" => Hanging::Clevis,
            "auto" if g.round => Hanging::Clevis,
            _ => Hanging::Trapeze,
        };
        // One near each end, and between them no further apart than asked.
        let (a, b) = if l > 2.0 * first + 1.0 { (first, l - first) } else { (l / 2.0, l / 2.0) };
        let n = ((b - a) / spacing).ceil() as usize;
        if made.len() + n > MOST {
            return Err(bad(c, format!("that makes more than {MOST} hangers: space them wider")));
        }
        for i in 0..=n {
            let at = hundredth(if n == 0 { a } else { a + (b - a) * i as f64 / n as f64 });
            let h = Made::Hanger { run, at, shape, rod, top, material: material.clone() };
            match made::put(s, h, level, [0.0; 3], 0.0) {
                Ok(id) => made.push(id),
                Err(e) => left.push(format!("{id}: {e}")),
            }
        }
    }
    if made.is_empty() {
        return Err(bad(c, left.first().cloned().unwrap_or_else(|| "give level pipes, ducts, conduits or cable trays to hang".into())));
    }
    Ok(json!({"ids": made, "notes": left}))
}

/// Material `material` of `p`, one of the project's; empty when none is given.
pub(super) fn made_material(c: &str, m: &Model, p: &Value) -> Result<String, String> {
    match string(c, p, "material")? {
        Some(n) if n.is_empty() || m.materials.contains_key(&n) => Ok(n),
        Some(n) => Err(bad(c, format!("there's no material `{n}`"))),
        None => Ok(String::new()),
    }
}

pub(super) fn insulation(s: &mut Session, p: &Value) -> R {
    let c = "insulation";
    only(c, p, &["ids", "id", "thickness", "material", "lining"])?;
    let ids = ids_param(c, &s.model, p)?;
    let material = made_material(c, &s.model, p)?;
    let (thickness, lining) = (num(c, p, "thickness")?, num(c, p, "lining")?);
    if thickness.is_none() && lining.is_none() {
        return Err(bad(c, "give `thickness`, mm (0 takes it off), or `lining`"));
    }
    let mut done = Vec::new();
    for id in ids {
        let Some(e) = s.model.elements.get(id) else { continue };
        if !matches!(e.category(), "pipe" | "duct") {
            if matches!(e, Element::Component(_)) {
                continue;
            }
            return Err(bad(c, format!("{id} is a {}, not a pipe or a duct", e.category())));
        }
        if lining.is_some_and(|l| l > 0.0) && e.category() != "duct" {
            return Err(bad(c, "`lining` is a duct's"));
        }
        let Some(r) = s.model_mut().elements.get_mut(id).and_then(Element::run_mut) else { continue };
        let now = r.insulation.clone().unwrap_or_default();
        let new = Insulation {
            thickness: thickness.unwrap_or(now.thickness),
            lining: lining.unwrap_or(now.lining),
            material: if material.is_empty() { now.material } else { material.clone() },
        };
        r.insulation = (new.thickness != 0.0 || new.lining != 0.0).then_some(new);
        done.push(id);
    }
    if done.is_empty() {
        return Err(bad(c, "give the pipes or ducts to insulate: `ids`"));
    }
    Ok(json!({"ids": done}))
}

fn flex(s: &mut Session, p: &Value, run: &str) -> R {
    let c = if run == "duct" { "flex_duct" } else { "flex_pipe" };
    only(c, p, &["points", "diameter", "level", "offset", "connect", "material", "system"])?;
    let level = level_param(c, &s.model, p, "level")?;
    let base = s.model.elevation(level);
    let offset = within(c, p, "offset", 0.0, -MAX_COORD, MAX_COORD)?;
    let list = p.get("points").and_then(Value::as_array).ok_or_else(|| bad(c, "`points` is [[x, y] or [x, y, z], …]"))?;
    if !(2..=MAX_PROFILE).contains(&list.len()) {
        return Err(bad(c, format!("`points` is 2 to {MAX_PROFILE} points")));
    }
    let mut pts: Vec<P3> = Vec::new();
    for v in list {
        let q = match point(v) {
            Some(q) => [q.0, q.1, base + offset],
            None => point3(v).map(|q| [q[0], q[1], q[2] + base]).ok_or_else(|| bad(c, format!("{v} isn't a point [x, y] or [x, y, z]")))?,
        };
        pts.push(q);
    }
    let mut ends: [Option<Joint>; 2] = [None, None];
    let mut size = None;
    if flag_or(c, p, "connect", true)? {
        for (i, end) in ends.iter_mut().enumerate() {
            let k = if i == 0 { 0 } else { pts.len() - 1 };
            // Drawn in plan, an end is at the height of what it is drawn to.
            let z = (list[k].as_array().map(Vec::len) == Some(3)).then_some(pts[k][2]);
            if let Some((j, at)) = made::joint_at(&s.model, run, P2(pts[k][0], pts[k][1]), z, 50.0) {
                *end = Some(j);
                pts[k] = at;
                size = size.or_else(|| joint_size(&s.model, &j));
            }
        }
        // The points between go from the one height to the other.
        let (n, z0, z1) = (pts.len(), pts[0][2], pts[pts.len() - 1][2]);
        for (i, q) in pts.iter_mut().enumerate().take(n - 1).skip(1) {
            if list[i].as_array().map(Vec::len) == Some(2) {
                q[2] = z0 + (z1 - z0) * i as f64 / (n - 1) as f64;
            }
        }
    }
    let diameter = match num(c, p, "diameter")? {
        Some(d) => d,
        None => size.unwrap_or(if run == "duct" { 200.0 } else { 25.0 }),
    };
    let o = pts[0];
    let made = Made::Flex {
        run: run.into(),
        points: pts.iter().map(|q| std::array::from_fn(|i| hundredth(q[i] - o[i]))).collect(),
        diameter,
        ends,
        material: made_material(c, &s.model, p)?,
        system: string(c, p, "system")?.unwrap_or_default(),
    };
    let id = made::put(s, made, level, o, 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id], "diameter": diameter, "joined": ends.iter().filter(|e| e.is_some()).count()}))
}

/// The diameter of what `j` is.
fn joint_size(m: &Model, j: &Joint) -> Option<f64> {
    match m.elements.get(j.element)? {
        Element::Component(k) => m.component_connectors(k).into_iter().nth(j.port)?.0.size,
        e => m.run_type(e).map(|t| t.width),
    }
}

pub(super) fn flex_duct(s: &mut Session, p: &Value) -> R {
    flex(s, p, "duct")
}

pub(super) fn flex_pipe(s: &mut Session, p: &Value) -> R {
    flex(s, p, "pipe")
}

/// A sweep of `name` along elements `ids`, `profile` the default one, `w` by `h`.
#[allow(clippy::too_many_arguments)]
fn sweep(s: &mut Session, p: &Value, c: &str, name: &str, category: &str, profile: &str, (w, h): (f64, f64), along: Along) -> R {
    let ids = ids_param(c, &s.model, p)?;
    let m = &s.model;
    let mut level = None;
    for id in &ids {
        let e = m.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        if e.category() != category {
            return Err(bad(c, format!("{id} is a {}, not a {category}", e.category())));
        }
        level = level.or(match e {
            Element::Wall(w) => Some(w.level),
            Element::Floor(f) => Some(f.level),
            Element::Roof(r) => Some(r.level),
            _ => None,
        });
    }
    let level = level.ok_or_else(|| bad(c, format!("give the {category}s it runs along: `ids`")))?;
    let (w, h) = (within(c, p, "width", w, 1.0, 5000.0)?, within(c, p, "depth", h, 1.0, 5000.0)?);
    let ring = match p.get("profile") {
        v if absent(v) => made::profile(profile, w, h),
        Some(Value::String(n)) => Some(
            made::profile(n, w, h).ok_or_else(|| bad(c, format!("`profile` is one of {}, or its points", made::PROFILES.join(", "))))?,
        ),
        _ => Some(points(c, p, "profile")?),
    };
    let edges = match p.get("edges") {
        v if absent(v) => Vec::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(c, "`edges` is a list of edge numbers, from 0"))?,
        None => Vec::new(),
    };
    let from_top = flag(c, p, "from_top")?;
    let cut = c == "wall_reveal";
    if cut && ring.as_ref().is_some_and(|r| r.iter().any(|q| q.0 < 0.0)) {
        return Err(bad(c, "a reveal's `profile` goes in from the face: its first numbers are 0 or more"));
    }
    let made = Made::Sweep {
        name: name.into(),
        hosts: ids.iter().map(|id| m.guid(*id)).collect(),
        along,
        edges,
        profile: ring.unwrap_or_default(),
        height: within(c, p, "height", 0.0, -100_000.0, 100_000.0)?,
        from_top,
        out: within(c, p, "out", 0.0, -5000.0, 5000.0)?,
        material: made_material(c, m, p)?,
        cut,
        of: None,
    };
    if matches!(c, "wall_sweep" | "wall_reveal") && flag(c, p, "in_type")? {
        let sweep = TypeSweep::from(&made).ok_or_else(|| bad(c, "nothing to run along"))?;
        made.check().map_err(|e| bad(c, e))?;
        let names: BTreeSet<String> = ids.iter().filter_map(|id| m.wall(*id)).map(|w| w.type_name.clone()).collect();
        if let Some(n) = names.iter().find(|n| m.types.wall.get(*n).is_none_or(|t| t.curtain.is_some())) {
            return Err(bad(c, format!("`{n}` is a curtain wall's type: it has no sweeps")));
        }
        for n in &names {
            if let Some(t) = s.model_mut().types.wall.get_mut(n) {
                if t.sweeps.len() >= made::MOST_TYPE_SWEEPS {
                    return Err(bad(c, format!("`{n}` has {} sweeps, the most a type has", t.sweeps.len())));
                }
                t.sweeps.push(sweep.clone());
            }
        }
        return Ok(json!({"ids": ids, "types": names}));
    }
    let id = made::put(s, made, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn wall_sweep(s: &mut Session, p: &Value) -> R {
    let c = "wall_sweep";
    only(c, p, &["ids", "id", "side", "profile", "width", "depth", "height", "from_top", "out", "material", "in_type"])?;
    let along = if choice(c, p, "side", &["exterior", "interior"], "exterior")? == "exterior" { Along::Exterior } else { Along::Interior };
    sweep(s, p, c, "Wall Sweep", "wall", "rectangle", (20.0, 100.0), along)
}

pub(super) fn wall_reveal(s: &mut Session, p: &Value) -> R {
    let c = "wall_reveal";
    only(c, p, &["ids", "id", "side", "profile", "width", "depth", "height", "from_top", "in_type"])?;
    let along = if choice(c, p, "side", &["exterior", "interior"], "exterior")? == "exterior" { Along::Exterior } else { Along::Interior };
    let deep = within(c, p, "width", 20.0, 1.0, 5000.0)?;
    for id in ids_param(c, &s.model, p)? {
        let thick = s.model.wall(id).map_or(f64::INFINITY, |w| s.model.thickness(w));
        if deep > thick - 1.0 {
            return Err(bad(c, format!("`width` is how deep it goes in: less than the {} mm wall {id} is thick", hundredth(thick))));
        }
    }
    sweep(s, p, c, "Wall Reveal", "wall", "rectangle", (20.0, 20.0), along)
}

pub(super) fn slab_edge(s: &mut Session, p: &Value) -> R {
    let c = "slab_edge";
    only(c, p, &["ids", "id", "edges", "profile", "width", "depth", "height", "out", "material"])?;
    sweep(s, p, c, "Slab Edge", "floor", "slab_edge", (150.0, 300.0), Along::Slab)
}

pub(super) fn fascia(s: &mut Session, p: &Value) -> R {
    let c = "fascia";
    only(c, p, &["ids", "id", "edges", "profile", "width", "depth", "height", "out", "material"])?;
    sweep(s, p, c, "Fascia", "roof", "fascia", (20.0, 200.0), Along::Roof)
}

pub(super) fn gutter(s: &mut Session, p: &Value) -> R {
    let c = "gutter";
    only(c, p, &["ids", "id", "edges", "profile", "width", "depth", "height", "out", "material"])?;
    sweep(s, p, c, "Gutter", "roof", "gutter", (125.0, 125.0), Along::Eaves)
}

/// Sloped Glazing: roofs turned to glass, with mullions over them that follow them.
pub(super) fn sloped_glazing(s: &mut Session, p: &Value) -> R {
    let c = "sloped_glazing";
    only(c, p, &["ids", "id", "across", "up", "width", "depth", "glass", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    let glass = within(c, p, "glass", 24.0, 2.0, 500.0)?;
    let m = &s.model;
    let mut roofs = Vec::new();
    for id in ids {
        let Some(Element::Roof(r)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a roof"))) };
        let g = m.guid(id);
        let glazed = |e: &Element| matches!(e, Element::Component(k) if matches!(k.made.as_deref(), Some(Made::Mullions { hosts, .. }) if hosts.contains(&g)));
        if m.elements.values().any(glazed) {
            return Err(bad(c, format!("roof {id} has its mullions already: `edit_made` changes them")));
        }
        roofs.push((id, r.level));
    }
    let (_, level) = *roofs.first().ok_or_else(|| bad(c, "give the roofs to glaze: `ids`"))?;
    let made = Made::Mullions {
        hosts: roofs.iter().map(|(id, _)| m.guid(*id)).collect(),
        across: within(c, p, "across", 1000.0, 0.0, 100_000.0)?,
        up: within(c, p, "up", 2000.0, 0.0, 100_000.0)?,
        width: within(c, p, "width", 50.0, 5.0, 1000.0)?,
        depth: within(c, p, "depth", 150.0, 5.0, 2000.0)?,
        material: made_material(c, m, p)?,
    };
    let pane = m.language.word("Glass").to_string();
    let pane = if m.materials.contains_key(&pane) { pane } else { String::new() };
    let layer = crate::model::Layer { material: pane, thickness: glass, ..Default::default() };
    let kind = RoofType { thickness: glass, layers: vec![layer], framing: None };
    let name = format!("Sloped Glazing {}", hundredth(glass));
    let m = s.model_mut();
    m.types.roof.entry(name.clone()).or_insert(kind);
    for (id, _) in &roofs {
        if let Some(Element::Roof(r)) = m.elements.get_mut(*id) {
            r.type_name.clone_from(&name);
        }
    }
    let id = made::put(s, made, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id], "type": name}))
}

pub(super) fn model_text(s: &mut Session, p: &Value) -> R {
    let c = "model_text";
    only(c, p, &["text", "at", "level", "offset", "angle", "size", "depth", "font", "bold", "flat", "material"])?;
    let level = level_param(c, &s.model, p, "level")?;
    let at = point_req(c, p, "at")?;
    let z = s.model.elevation(level) + within(c, p, "offset", 0.0, -MAX_COORD, MAX_COORD)?;
    let made = Made::Text {
        text: string(c, p, "text")?.ok_or_else(|| bad(c, "`text` is required"))?,
        size: num(c, p, "size")?.unwrap_or(300.0),
        depth: num(c, p, "depth")?.unwrap_or(50.0),
        font: string(c, p, "font")?.unwrap_or_else(|| crate::text::SANS.into()),
        bold: flag(c, p, "bold")?,
        flat: flag(c, p, "flat")?,
        material: made_material(c, &s.model, p)?,
    };
    let angle = angle_param(c, p, "angle")?.unwrap_or(0.0);
    let id = made::put(s, made, level, [at.0, at.1, z], angle).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn edit_made(s: &mut Session, p: &Value) -> R {
    let c = "edit_made";
    let ids = ids_param(c, &s.model, p)?;
    let fields = p.as_object().ok_or_else(|| bad(c, "params must be {ids, …fields}"))?;
    for id in &ids {
        let m = &s.model;
        let Some(Element::Component(Component { made: Some(made), .. })) = m.elements.get(*id) else {
            return Err(bad(
                c,
                format!("{id} isn't a sweep, a slab edge, a fascia, a gutter, a roof's mullions, a hanger, a flexible run or a model text"),
            ));
        };
        let mut v = serde_json::to_value(made).map_err(|e| bad(c, e))?;
        let sweeps = matches!(**made, Made::Sweep { .. });
        for (k, val) in fields.iter().filter(|(k, _)| !matches!(k.as_str(), "ids" | "id") && !(sweeps && *k == "width")) {
            // A profile by name keeps its size unless `width` and `depth` say another.
            if k == "profile" && val.is_string() || k == "depth" && v["kind"] == "sweep" {
                continue;
            }
            // A form's own sizes are its solid's.
            if let Some(o) = v.get_mut("solid").and_then(Value::as_object_mut)
                && k != "shape"
                && o.contains_key(k)
            {
                o.insert(k.clone(), val.clone());
                continue;
            }
            // How a grid lies is its own too.
            if matches!(**made, Made::Skin { .. } | Made::Cladding { .. }) && matches!(k.as_str(), "angle" | "pattern") {
                let was = v.get("lay").cloned().unwrap_or_else(|| json!({}));
                v["lay"] = if was.is_object() { was } else { json!({}) };
                match k.as_str() {
                    "angle" => v["lay"]["angle"] = val.clone(),
                    _ => v["lay"]["diagrid"] = json!(choice(c, p, "pattern", &["grid", "diagrid"], "grid")? == "diagrid"),
                }
                continue;
            }
            let ends = k == "ends" && !matches!(**made, Made::Plates { .. });
            let shape = k == "shape" && matches!(**made, Made::Form { .. });
            // A mesh's and a connection's sizes are their own.
            let sizes = match &**made {
                Made::Mesh { .. } => "mesh",
                Made::Joint { .. } => "sizes",
                _ => "",
            };
            if let Some(o) = v.get_mut(sizes).and_then(Value::as_object_mut)
                && matches!(
                    k.as_str(),
                    "wires" | "spacing" | "cover" | "angle" | "thickness" | "length" | "width" | "height" | "rows" | "bolt"
                )
            {
                let new = match k.as_str() {
                    "wires" | "spacing" if val.is_number() => json!([val, val]),
                    "rows" => json!(count(c, p, "rows", 0, 0, 50)?),
                    _ => val.clone(),
                };
                o.insert(k.clone(), new);
                continue;
            }
            if ends
                || shape
                || matches!(
                    k.as_str(),
                    "kind" | "run" | "hosts" | "host" | "wall" | "column" | "beam" | "by" | "side" | "solid" | "support" | "end"
                )
            {
                return Err(bad(c, format!("`{k}` doesn't change: delete it and place another")));
            }
            v[k.as_str()] = val.clone();
        }
        if let Made::Sweep { profile, name, .. } = &**made
            && ["profile", "width", "depth"].iter().any(|k| fields.get(*k).is_some_and(|v| !v.is_array()))
        {
            let span = |f: fn(&P2) -> f64| {
                let (lo, hi) = profile.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
                (hi - lo).max(1e-6)
            };
            let (w0, h0) = (span(|q| q.0), span(|q| q.1));
            let (w, h) = (within(c, p, "width", w0, 1.0, 5000.0)?, within(c, p, "depth", h0, 1.0, 5000.0)?);
            let ring = match string(c, p, "profile")? {
                Some(n) => made::profile(&n, w, h)
                    .ok_or_else(|| bad(c, format!("`profile` is one of {}, or its points", made::PROFILES.join(", "))))?,
                None if name == "Gutter" && profile.len() == 8 => made::profile("gutter", w, h).unwrap_or_default(),
                None => profile.iter().map(|q| P2(q.0 * w / w0, q.1 * h / h0)).collect(),
            };
            v["profile"] = json!(ring);
        }
        let new: Made = serde_json::from_value(v).map_err(|e| bad(c, format!("{id}: {e}")))?;
        new.check().map_err(|e| bad(c, e))?;
        let material = new.clone().material_mut().map(|s| s.clone()).unwrap_or_default();
        if let Made::Skin { pane, .. } = &new
            && !pane.is_empty()
            && !m.materials.contains_key(pane)
        {
            return Err(bad(c, format!("there's no material `{pane}`")));
        }
        if let Made::Cladding { metal, .. } = &new
            && !metal.is_empty()
            && !m.materials.contains_key(metal)
        {
            return Err(bad(c, format!("there's no material `{metal}`")));
        }
        if !material.is_empty() && !m.materials.contains_key(&material) {
            return Err(bad(c, format!("there's no material `{material}`")));
        }
        if let Some(Element::Component(k)) = s.model_mut().elements.get_mut(*id) {
            k.made = Some(Box::new(new));
        }
    }
    Ok(json!({"ids": ids}))
}

pub(super) fn beam_system(s: &mut Session, p: &Value) -> R {
    let c = "beam_system";
    only(c, p, &["boundary", "floor", "direction", "spacing", "count", "type", "level", "offset", "justify", "group"])?;
    let m = &s.model;
    let (ring, level) = if absent(p.get("floor")) {
        (points(c, p, "boundary")?, level_param(c, m, p, "level")?)
    } else {
        let id = element_id(c, m, p.get("floor").unwrap_or(&Value::Null))?;
        let Some(Element::Floor(f)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a floor"))) };
        (f.boundary.clone(), f.level)
    };
    if ring.len() < 3 || geom::area(&ring).abs() < 1.0 {
        return Err(bad(c, "`boundary` is 3 points or more round an area"));
    }
    // Along the shorter way, unless told.
    let angle = match angle_param(c, p, "direction")? {
        Some(a) => a,
        None => {
            let longest = geom::ring_edges(&ring).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1)));
            longest.map_or(0.0, |(a, b)| (b.1 - a.1).atan2(b.0 - a.0).to_degrees() + 90.0)
        }
    };
    let u = crate::model::heading(angle);
    let v = u.perp();
    let (lo, hi) = ring.iter().map(|q| q.dot(v)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    let rows: Vec<f64> = if absent(p.get("count")) {
        let spacing = within(c, p, "spacing", 1200.0, 50.0, 100_000.0)?;
        let n = (((hi - lo - 2.0) / spacing).ceil() as usize).saturating_sub(1);
        if n > MOST {
            return Err(bad(c, format!("that is more than {MOST} beams: space them wider")));
        }
        // Centred, the boundary no further from the first and the last than they are from their neighbours.
        let edge = (hi - lo - n.saturating_sub(1) as f64 * spacing) / 2.0;
        (0..n).map(|i| lo + edge + spacing * i as f64).collect()
    } else {
        let n = count(c, p, "count", 1, 1, MOST)?;
        (1..=n).map(|i| lo + (hi - lo) * i as f64 / (n + 1) as f64).collect()
    };
    let mut made = Vec::new();
    for y in rows {
        let mut cuts: Vec<f64> = geom::ring_edges(&ring)
            .filter_map(|(a, b)| {
                let (da, db) = (a.dot(v) - y, b.dot(v) - y);
                ((da < 0.0) != (db < 0.0)).then(|| a.dot(u) + (b.dot(u) - a.dot(u)) * da / (da - db))
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
        for w in cuts.as_chunks::<2>().0 {
            if w[1] - w[0] < 10.0 {
                continue;
            }
            let (a, b) = (micron(u * w[0] + v * y), micron(u * w[1] + v * y));
            let mut q = json!({"points": [[a.0, a.1], [b.0, b.1]], "level": level, "offset": num(c, p, "offset")?.unwrap_or(0.0)});
            for k in ["type", "justify"] {
                if let Some(x) = p.get(k) {
                    q[k] = x.clone();
                }
            }
            made.extend(ids_in(&chain(s, &q, "beam")?));
        }
    }
    if made.is_empty() {
        return Err(bad(c, "no beam fits in the boundary: space them closer"));
    }
    grouped(s, c, p, made)
}

/// `made`, put in a group when `group` asks.
pub(super) fn grouped(s: &mut Session, c: &str, p: &Value, made: Vec<Id>) -> R {
    let mut out = json!({"ids": made});
    if flag(c, p, "group")? {
        out["group"] = crate::groups::commands::create_group(s, &json!({"ids": made}))?["id"].clone();
    }
    Ok(out)
}

pub(super) fn brace(s: &mut Session, p: &Value) -> R {
    let c = "brace";
    only(c, p, &["start", "end", "columns", "bottom", "top", "level", "type", "cross"])?;
    let m = &s.model;
    let (a, b, level, bottom, top) = if absent(p.get("columns")) {
        let level = level_param(c, m, p, "level")?;
        let base = m.elevation(level);
        let next = m.elements.values().filter_map(|e| match e {
            Element::Level(l) if l.elevation > base + 1.0 => Some(l.elevation - base),
            _ => None,
        });
        let up = next.min_by(f64::total_cmp).unwrap_or(3000.0);
        (point_req(c, p, "start")?, point_req(c, p, "end")?, level, num(c, p, "bottom")?.unwrap_or(0.0), num(c, p, "top")?.unwrap_or(up))
    } else {
        let list = p["columns"].as_array().filter(|a| a.len() == 2).ok_or_else(|| bad(c, "`columns` is two columns' ids"))?;
        let mut ends = Vec::new();
        for v in list {
            let id = element_id(c, m, v)?;
            let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
            let k = e.column().filter(|_| e.category() != "footing").ok_or_else(|| bad(c, format!("{id} isn't a column")))?;
            ends.push((k.at, k.level, m.column_span(e)));
        }
        let [(a, level, (a0, a1)), (b, _, (b0, b1))] = ends.as_slice() else { return Err(bad(c, "`columns` is two columns' ids")) };
        let base = m.elevation(*level);
        (*a, *b, *level, num(c, p, "bottom")?.unwrap_or(a0.max(*b0) - base), num(c, p, "top")?.unwrap_or(a1.min(*b1) - base))
    };
    if a.dist(b) < 10.0 || top - bottom < 10.0 {
        return Err(bad(c, "a brace goes from the bottom of one place to the top of another beside it"));
    }
    let mut made = Vec::new();
    for (from, to) in [(a, b), (b, a)].into_iter().take(if flag(c, p, "cross")? { 2 } else { 1 }) {
        let mut q =
            json!({"points": [[from.0, from.1], [to.0, to.1]], "level": level, "offset": bottom, "end_offset": top, "justify": "centre"});
        if let Some(t) = p.get("type") {
            q["type"] = t.clone();
        }
        made.extend(ids_in(&chain(s, &q, "beam")?));
    }
    Ok(json!({"ids": made}))
}

pub(super) fn truss(s: &mut Session, p: &Value) -> R {
    let c = "truss";
    only(c, p, &["start", "end", "level", "offset", "height", "rise", "panels", "shape", "chord", "web", "group"])?;
    let (a, b) = (point_req(c, p, "start")?, point_req(c, p, "end")?);
    let span = a.dist(b);
    if span < 500.0 {
        return Err(bad(c, "`start` and `end` are at least 500 mm apart"));
    }
    let height = within(c, p, "height", hundredth(span / 10.0), 50.0, 50_000.0)?;
    let rise = within(c, p, "rise", 0.0, 0.0, 50_000.0)?;
    let shape = choice(c, p, "shape", &["pratt", "howe", "warren"], "pratt")?;
    // Its panels about square, an even number of them.
    let usual = ((span / height / 2.0).round() as usize * 2).clamp(2, 40);
    let n = count(c, p, "panels", usual, 2, 100)?;
    if shape != "warren" && n % 2 == 1 {
        return Err(bad(c, "a Pratt or a Howe truss has an even number of `panels`"));
    }
    let offset = num(c, p, "offset")?.unwrap_or(0.0);
    let level = level_param(c, &s.model, p, "level")?;
    let at = |i: f64| a + (b - a) * (i / n as f64);
    // The top chord, `rise` higher in the middle than at its ends.
    let top = |i: f64| offset + height + rise * (1.0 - (2.0 * i / n as f64 - 1.0).abs());
    let mut bars: Vec<(P2, f64, P2, f64, &str)> = Vec::new();
    bars.push((a, offset, b, offset, "chord"));
    if rise > 0.0 {
        let mid = n as f64 / 2.0;
        bars.push((a, top(0.0), at(mid), top(mid), "chord"));
        bars.push((at(mid), top(mid), b, top(n as f64), "chord"));
    } else {
        bars.push((a, top(0.0), b, top(0.0), "chord"));
    }
    for i in 0..n {
        let (x, y) = (i as f64, (i + 1) as f64);
        // Pratt: diagonals fall toward the middle; Howe: they rise to it; Warren: they turn at each panel.
        let falls = match shape {
            "pratt" => i < n / 2,
            "howe" => i >= n / 2,
            _ => i % 2 == 1,
        };
        bars.push(if falls { (at(x), top(x), at(y), offset, "web") } else { (at(x), offset, at(y), top(y), "web") });
    }
    if shape != "warren" {
        bars.extend((0..=n).map(|i| (at(i as f64), offset, at(i as f64), top(i as f64), "web")));
    } else {
        bars.extend([0, n].map(|i| (at(i as f64), offset, at(i as f64), top(i as f64), "web")));
    }
    // Left to itself it is of steel tubes a tenth of its height across, not of the deep beams last drawn.
    let beams = &s.model.types.runs.get("beam");
    let usual = beams.and_then(|t| t.get("Steel Tube 150")).filter(|_| absent(p.get("chord"))).cloned().map(|mut t| {
        t.width = (height / 100.0).round().clamp(5.0, 15.0) * 10.0;
        t.depth = t.width;
        (format!("Steel Tube {}", t.width), t)
    });
    if let Some((name, t)) = &usual
        && beams.is_none_or(|b| !b.contains_key(name))
    {
        s.model_mut().types.runs.entry("beam".into()).or_default().insert(name.clone(), t.clone());
    }
    let mut made = Vec::new();
    for (from, z0, to, z1, part) in bars {
        let mut q = json!({"points": [[from.0, from.1], [to.0, to.1]], "level": level, "offset": hundredth(z0), "end_offset": hundredth(z1), "justify": "centre"});
        if let Some(t) = p.get(part).or_else(|| p.get("chord")) {
            q["type"] = t.clone();
        } else if let Some((name, _)) = &usual {
            q["type"] = json!(name);
        }
        if from.dist(to) < TOL {
            made.push(post(s, c, q["type"].as_str(), made.first().copied(), (from, level, z0, z1), (b - a).unit())?);
            continue;
        }
        made.extend(ids_in(&chain(s, &q, "beam")?));
    }
    // Its bars meet at their centre lines: none is cut back against another.
    for id in &made {
        if let Some(r) = s.model_mut().elements.get_mut(*id).and_then(Element::run_mut) {
            r.join = false;
        }
    }
    grouped(s, c, p, made)
}

/// An upright bar of a truss from `z0` to `z1` over its level: a structural column of a type with the section of beam type `name`
/// (or of beam `like`), its width across the truss.
fn post(
    s: &mut Session,
    c: &str,
    name: Option<&str>,
    like: Option<Id>,
    (at, level, z0, z1): (P2, Guid, f64, f64),
    along: P2,
) -> Result<Id, String> {
    if let Some(name) = name {
        from_catalogue(s, &json!({"type": name}), "beam");
    }
    let m = s.model_mut();
    let name = name.map(str::to_string).or_else(|| Some(m.run_of(like?)?.type_name.clone())).unwrap_or_default();
    let t = m.types.runs.get("beam").and_then(|t| t.get(&name)).cloned().ok_or_else(|| bad(c, format!("no beam type `{name}`")))?;
    let section = ColumnType { width: t.width, depth: if t.round { t.width } else { t.depth }, round: t.round, profile: t.profile };
    let own = m.types.structural_column.iter().find(|(_, k)| **k == section).map(|(n, _)| n.clone());
    let own = own.unwrap_or_else(|| {
        let taken = m.types.structural_column.contains_key(&name);
        let new = if taken { format!("{name} (truss)") } else { name };
        m.types.structural_column.insert(new.clone(), section);
        new
    });
    let angle = along.1.atan2(along.0).to_degrees() + 90.0;
    let done = structural_column(
        s,
        &json!({"at": [at.0, at.1], "type": own, "level": level, "base_offset": hundredth(z0), "height": hundredth(z1 - z0), "angle": hundredth(angle)}),
    )?;
    done["id"].as_u64().ok_or_else(|| bad(c, "no post could be made"))
}

/// How much stronger what `e` is of is than others it overlaps: Join Geometry leaves the stronger whole.
fn strength(e: &Element) -> u8 {
    match e.category() {
        "structuralcolumn" => 7,
        "footing" | "stripfooting" => 6,
        "floor" => 5,
        "roof" => 4,
        "beam" => 3,
        "wall" => 2,
        "column" => 2,
        "ceiling" => 1,
        _ => 0,
    }
}

pub(super) fn join_geometry(s: &mut Session, p: &Value) -> R {
    let c = "join_geometry";
    only(c, p, &["ids"])?;
    let ids = ids_param(c, &s.model, p)?;
    if !(2..=200).contains(&ids.len()) {
        return Err(bad(c, "give 2 to 200 elements to join: `ids`"));
    }
    // Those whose boxes touch.
    type Boxed = (Id, u8, Option<(P3, P3)>);
    let boxes: Vec<Boxed> = ids
        .iter()
        .map(|id| {
            let pts: Vec<P3> = view3d::element_triangles(&s.model, *id).into_iter().flat_map(|(t, _)| t).collect();
            let k = s.model.elements.get(*id).map_or(0, strength);
            (*id, k, view3d::bounds(pts.into_iter()).map(|[a, b]| (a, b)))
        })
        .collect();
    let mut pairs = Vec::new();
    for (i, (a, ka, ba)) in boxes.iter().enumerate() {
        for (b, kb, bb) in &boxes[i + 1..] {
            let (Some((alo, ahi)), Some((blo, bhi))) = (ba, bb) else { continue };
            if (0..3).all(|k| alo[k] < bhi[k] - 0.01 && blo[k] < ahi[k] - 0.01) {
                // The weaker is cut; of two alike, the one given later.
                let (cut, by) = if ka < kb { (*a, *b) } else { (*b, *a) };
                if !joined(&s.model, cut, by) {
                    cut_geometry(s, &json!({"cut": cut, "by": by}))?;
                }
                pairs.push([cut, by]);
            }
        }
    }
    if pairs.is_empty() {
        return Err(bad(c, "none of them overlap: there's nothing to join"));
    }
    Ok(json!({"joined": pairs}))
}

/// Whether one of `a` and `b` cuts the other.
fn joined(m: &Model, a: Id, b: Id) -> bool {
    let (a, b) = (m.guid(a), m.guid(b));
    m.cuts.contains(&[a, b]) || m.cuts.contains(&[b, a])
}

/// The pairs of `ids` that are joined, as the model holds them: what is cut, then what cuts it.
fn joins_among(c: &str, m: &Model, p: &Value) -> Result<Vec<[Guid; 2]>, String> {
    let ids: BTreeSet<Guid> = ids_param(c, m, p)?.into_iter().map(|id| m.guid(id)).collect();
    let one = ids.len() == 1;
    let found: Vec<[Guid; 2]> = m
        .cuts
        .iter()
        .filter(|[a, b]| if one { ids.contains(a) || ids.contains(b) } else { ids.contains(a) && ids.contains(b) })
        .copied()
        .collect();
    if found.is_empty() { Err(bad(c, "they aren't joined")) } else { Ok(found) }
}

pub(super) fn unjoin_geometry(s: &mut Session, p: &Value) -> R {
    let c = "unjoin_geometry";
    only(c, p, &["ids", "id"])?;
    let pairs = joins_among(c, &s.model, p)?;
    let m = s.model_mut();
    pairs.iter().for_each(|k| {
        m.cuts.remove(k);
    });
    Ok(json!({"unjoined": pairs.len()}))
}

pub(super) fn switch_join_order(s: &mut Session, p: &Value) -> R {
    let c = "switch_join_order";
    only(c, p, &["ids", "id"])?;
    let pairs = joins_among(c, &s.model, p)?;
    let m = s.model_mut();
    for [a, b] in &pairs {
        m.cuts.remove(&[*a, *b]);
        m.cuts.insert([*b, *a]);
    }
    Ok(json!({"switched": pairs.len()}))
}

pub(super) fn split_with_gap(s: &mut Session, p: &Value) -> R {
    let c = "split_with_gap";
    only(c, p, &["id", "at", "gap"])?;
    let id = element_id(c, &s.model, p.get("id").unwrap_or(&Value::Null))?;
    let at = point_req(c, p, "at")?;
    let gap = within(c, p, "gap", 25.0, 1.0, 10_000.0)?;
    if s.model.wall(id).is_some_and(|w| w.arc != 0.0) {
        return Err(bad(c, "a curved wall is split without a gap: use `split`"));
    }
    if s.model.wall(id).is_none() && s.model.run_of(id).is_none() {
        return Err(bad(c, format!("{id} isn't a wall or a run")));
    }
    let done = split(s, &json!({"id": id, "at": [at.0, at.1]}))?;
    let [first, second] = ids_in(&done)[..] else { return Err(bad(c, "it didn't split in two")) };
    let half = gap / 2.0;
    let short = |a: P2, b: P2| -> Result<P2, String> {
        let l = a.dist(b);
        if l < half + 10.0 { Err(bad(c, "split further from its ends")) } else { Ok(micron(b + (a - b) * (half / l))) }
    };
    let m = s.model_mut();
    for (id, at_end) in [(first, true), (second, false)] {
        match m.elements.get_mut(id) {
            Some(Element::Wall(w)) => {
                if at_end {
                    w.end = short(w.start, w.end)?;
                } else {
                    w.start = short(w.end, w.start)?;
                }
            }
            Some(e) => {
                let Some(r) = e.run_mut() else { continue };
                let l = r.start.dist(r.end);
                let k = half / l.max(1e-9);
                let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
                if at_end {
                    r.end = short(r.start, r.end)?;
                    r.end_offset = r.end_offset.map(|_| hundredth(z1 + (z0 - z1) * k));
                } else {
                    r.start = short(r.end, r.start)?;
                    if r.end_offset.is_some() {
                        r.offset = hundredth(z0 + (z1 - z0) * k);
                    }
                }
            }
            None => {}
        }
    }
    // What stands in the second goes on standing where it was.
    let moved: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Door(o) | Element::Window(o) if m.same(o.host, second)))
        .map(|(id, _)| *id)
        .collect();
    for id in moved {
        if let Some(Element::Door(o) | Element::Window(o)) = m.elements.get_mut(id) {
            o.offset -= half;
        }
    }
    Ok(json!({"ids": [first, second]}))
}

pub(super) fn stacked_wall(s: &mut Session, p: &Value) -> R {
    let c = "stacked_wall";
    only(c, p, &["points", "closed", "level", "base_offset", "location", "parts", "group", "one"])?;
    let parts = p.get("parts").and_then(Value::as_array).filter(|a| (2..=20).contains(&a.len()));
    let parts = parts.ok_or_else(|| bad(c, "`parts` is 2 to 20 of {type, height}, from the bottom up"))?;
    let level = level_param(c, &s.model, p, "level")?;
    let base = s.model.elevation(level);
    let mut z = num(c, p, "base_offset")?.unwrap_or(0.0);
    // The last goes on up to the level over it, unless it is given a height.
    let over = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Level(l) if l.elevation > base + 1.0 => Some(l.elevation - base),
            _ => None,
        })
        .min_by(f64::total_cmp);
    // One wall of a stacked wall type: of the one there is with these parts, else of a new one.
    if flag(c, p, "one")? {
        let mut stack = Vec::new();
        for part in parts {
            only(c, part, &["type", "height"])?;
            let usual = || s.model.default_type("wall").map(String::from);
            let name = string(c, part, "type")?.or_else(usual).ok_or_else(|| bad(c, "the project has no wall types"))?;
            stack.push(crate::stacks::StackPart { type_name: name, height: num(c, part, "height")? });
        }
        let total: f64 = stack.iter().filter_map(|x| x.height).sum();
        let all = stack.iter().all(|x| x.height.is_some());
        // The last takes what is left of the wall's height.
        if all && let Some(x) = stack.last_mut() {
            x.height = None;
        }
        let have = s.model.types.wall.iter().find(|(_, t)| t.stack == stack).map(|(n, _)| n.clone());
        let name = match have {
            Some(n) => n,
            None => {
                let base = stack.iter().map(|x| x.type_name.as_str()).collect::<Vec<_>>().join(" + ");
                let base: String = base.chars().take(100).collect();
                let name = (1..).map(|i| if i == 1 { base.clone() } else { format!("{base} {i}") });
                let name = name.take(10_000).find(|n| !s.model.types.wall.contains_key(n)).unwrap_or(base);
                super::edit_type(s, &json!({"category": "wall", "name": name, "stack": stack}))?;
                name
            }
        };
        let height = if all { total } else { over.map_or(total + 3000.0, |o| o - z) };
        if !all && height <= total {
            return Err(bad(
                c,
                format!("the parts are {total} mm high, more than there is up to the next level: give the last its height"),
            ));
        }
        let mut q = json!({"points": p["points"], "level": level, "base_offset": z, "height": height, "type": name});
        for k in ["closed", "location"] {
            if let Some(v) = p.get(k) {
                q[k] = v.clone();
            }
        }
        return wall(s, &q);
    }
    let mut made = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        only(c, part, &["type", "height"])?;
        let height = match num(c, part, "height")? {
            Some(h) => h,
            None if i + 1 == parts.len() => over.unwrap_or(z + 3000.0) - z,
            None => return Err(bad(c, "every part but the last needs its `height`")),
        };
        if !(10.0..=100_000.0).contains(&height) {
            return Err(bad(c, format!("part {} would be {height} mm high: from 10 to 100000", i + 1)));
        }
        let mut q = json!({"points": p["points"], "level": level, "base_offset": z, "height": height});
        for k in ["closed", "location"] {
            if let Some(v) = p.get(k) {
                q[k] = v.clone();
            }
        }
        if let Some(t) = part.get("type") {
            q["type"] = t.clone();
        }
        made.extend(ids_in(&wall(s, &q)?));
        z += height;
    }
    grouped(s, c, p, made)
}
