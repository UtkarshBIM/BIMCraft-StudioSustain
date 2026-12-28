//! A fitting, an accessory or inline equipment placed by hand on a run: aligned to it and sized from it, then joined, the runs
//! cut back or brought to its connectors, so nothing is left to connect one by one.

use super::follow::ports;
use super::*;
use crate::model::Model;

/// How far along its line a run's end is brought to a connector, mm.
const REACH: f64 = 1500.0;

/// The run of `category` under `at` in plan: the nearest whose section it is in, or whose end it is beside, and how far along
/// it, 0 to 1.
fn under(m: &Model, category: &str, at: P2) -> Option<(Id, crate::runs::Geom, f64)> {
    let big = crate::model::MAX_COORD;
    let mut best: Option<(f64, Id, crate::runs::Geom, f64)> = None;
    let mut ids = std::collections::BTreeSet::new();
    let near = crate::walls::RunsNear::new(m);
    ids.extend(near.runs_near(at, -big, big));
    ids.extend(near.runs_near_box([at.0, at.1, at.0, at.1], 300.0, -big, big));
    for id in ids {
        let Some(e) = m.elements.get(id).filter(|e| e.category() == category) else { continue };
        let Some(g) = m.run_geom(e) else { continue };
        let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
        let l2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
        if l2 < 1.0 {
            continue;
        }
        let t = (((at.0 - a.0) * (b.0 - a.0) + (at.1 - a.1) * (b.1 - a.1)) / l2).clamp(0.0, 1.0);
        let d = P2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t).dist(at);
        let reach = if t <= 0.0 || t >= 1.0 { (g.width / 2.0).max(300.0) } else { g.width / 2.0 };
        if d <= reach + JOINT && best.as_ref().is_none_or(|(bd, ..)| d < *bd) {
            best = Some((d, id, g, t));
        }
    }
    best.map(|(_, id, g, t)| (id, g, t))
}

/// A pipe's, a duct's or a cable tray's fitting, accessory or inline equipment placed by hand (`component` with `on_run`) where
/// its kind of run is under `at`: on that run's centre line, at its height, turned along it (and `angle` more), and of its
/// size, a type of the family whose sizing parameters (the ones its connector's size and height name) are the run's, made
/// after the type asked for when the family has none. Params as they were where no run is there; else the run too.
pub(crate) fn on_run(s: &mut Session, p: &Value) -> Result<(Value, Option<Id>), String> {
    let mut out = p.clone();
    if let Some(o) = out.as_object_mut() {
        o.remove("on_run");
    }
    let m = &s.model;
    let Some(name) = p.get("family").and_then(Value::as_str) else { return Ok((out, None)) };
    let Some(fam) = m.families.get(name) else { return Ok((out, None)) };
    let Some(k) = fam.connectors.iter().find(|k| k.kind.sectioned()) else { return Ok((out, None)) };
    let Some(run_category) = k.kind.run_category() else { return Ok((out, None)) };
    let at = p.get("at").and_then(Value::as_array).and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    let Some(at) = at.filter(|q| q.0.is_finite() && q.1.is_finite()) else { return Ok((out, None)) };
    let Some((rid, g, t)) = under(m, run_category, at) else { return Ok((out, None)) };
    let Some(level) = m.elements.get(rid).and_then(Element::run).map(|r| r.level) else { return Ok((out, None)) };
    let foot = add(g.a, mul(sub(g.b, g.a), t));
    let h = |x: f64| (x * 100.0).round() / 100.0 + 0.0;
    out["at"] = json!([h(foot[0]), h(foot[1])]);
    if let Some(l) = m.elements.id(level) {
        out["level"] = json!(l);
    }
    out["offset"] = json!(h(foot[2] - m.elevation(level)));
    let along = (g.b[1] - g.a[1]).atan2(g.b[0] - g.a[0]).to_degrees();
    let turn = p.get("angle").and_then(Value::as_f64).filter(|x| x.is_finite()).unwrap_or(0.0);
    out["angle"] = json!(h(crate::model::normalize_angle(along + turn)));
    let asked = p.get("type").and_then(Value::as_str);
    let (w, d) = if g.round { (g.width, g.width) } else { (g.width, g.depth) };
    let (instance, ty) = fit(s, name, asked, g.round, w, d);
    if !instance.is_empty() {
        let mut params = out.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
        params.extend(instance);
        out["params"] = Value::Object(params);
    }
    if let Some(t) = ty {
        out["type"] = json!(t);
    }
    Ok((out, Some(rid)))
}

/// What makes family `name` the size of a run (`w` by `d`; round, `w` across): the values of a component of it, and its type
/// (one it has, else one made after `asked`), by the parameters its first connector's size and height name.
pub(super) fn fit(
    s: &mut Session,
    name: &str,
    asked: Option<&str>,
    round: bool,
    w: f64,
    d: f64,
) -> (serde_json::Map<String, Value>, Option<String>) {
    use crate::family::Expr;
    let mut instance = serde_json::Map::new();
    let Some(fam) = s.model.families.get(name) else { return (instance, None) };
    let Some(k) = fam.connectors.iter().find(|k| k.kind.sectioned()) else { return (instance, None) };
    let h = |x: f64| (x * 100.0).round() / 100.0 + 0.0;
    let named = |e: &Option<Expr>| match e {
        Some(Expr::Formula(f)) => fam.parameters.iter().find(|q| q.name == f.trim()),
        _ => None,
    };
    let want: Vec<(&crate::family::Parameter, f64)> = match (named(&k.size), named(&k.height)) {
        (Some(p), Some(q)) if !round => vec![(p, w), (q, d)],
        (Some(p), None) if round => vec![(p, w)],
        _ => Vec::new(),
    };
    let mut by_type: Vec<(String, f64)> = Vec::new();
    for (q, v) in want {
        if q.instance {
            instance.insert(q.name.clone(), json!(h(v)));
        } else if !by_type.iter().any(|(n, _)| *n == q.name) {
            by_type.push((q.name.clone(), h(v)));
        }
    }
    if by_type.is_empty() {
        return (instance, None);
    }
    let default_of = |n: &str| fam.parameters.iter().find(|q| q.name == n).and_then(|q| q.value.as_f64());
    let value_in = |values: &BTreeMap<String, Value>, n: &str| values.get(n).and_then(Value::as_f64).or_else(|| default_of(n));
    let fits = |values: &BTreeMap<String, Value>| by_type.iter().all(|(n, v)| value_in(values, n).is_some_and(|x| (x - v).abs() < 0.01));
    // The type asked for, where it is of the size; else the first that is.
    if let Some(t) = asked.filter(|t| fam.types.get(*t).is_some_and(fits)) {
        return (instance, Some(t.to_string()));
    }
    if let Some((t, _)) = fam.types.iter().find(|(_, values)| fits(values)) {
        return (instance, Some(t.clone()));
    }
    if fam.types.len() >= crate::family::MAX_TYPES {
        return (instance, None);
    }
    // Made after the type asked for, else the one nearest in size.
    let apart =
        |values: &BTreeMap<String, Value>| -> f64 { by_type.iter().filter_map(|(n, v)| Some((value_in(values, n)? - v).abs())).sum() };
    let nearest = || fam.types.values().min_by(|a, b| apart(a).total_cmp(&apart(b)));
    let mut values = asked.and_then(|t| fam.types.get(t)).or_else(nearest).cloned().unwrap_or_default();
    for (n, v) in &by_type {
        values.insert(n.clone(), json!(v));
    }
    let label = if round { format!("Ø{}", num(w)) } else { format!("{} x {}", num(w), num(d)) };
    let mut type_name = label.clone();
    let mut n = 2;
    while fam.types.contains_key(&type_name) {
        type_name = format!("{label} ({n})");
        n += 1;
    }
    if let Some(f) = s.model_mut().families.get_mut(name) {
        f.types.insert(type_name.clone(), values);
    }
    (instance, Some(type_name))
}

/// Whether a connector of a component but `not` is at `p`.
fn taken(m: &Model, level: crate::ids::Guid, p: P3, not: Id) -> bool {
    joints_at(m, level, p).iter().any(|f| *f != not)
}

/// Component `id` with its angle turned `by` degrees.
fn turned(c: &Component, by: f64) -> Component {
    Component { angle: crate::model::normalize_angle(c.angle + by), ..c.clone() }
}

/// Component `c` moved by `d`.
fn moved(c: &Component, d: P3) -> Component {
    Component { at: P2(c.at.0 + d[0], c.at.1 + d[1]), offset: ((c.offset + d[2]) * 100.0).round() / 100.0, ..c.clone() }
}

/// Joins component `id`, a fitting, an accessory or inline equipment, to run `host` (none: the one under it) and to the others
/// it reaches. One a run goes through (a tee, a transition, a valve) stands where it is: the run is cut there, a part to each
/// side; another (an elbow, a cap) goes to the run's nearest end, turned to face it, and, where another run ends there across
/// it, to where their lines meet. A run whose line passes through one of its other connectors is brought to it. Why it
/// couldn't be, else none.
pub(crate) fn join(s: &mut Session, id: Id, host: Option<Id>) -> Result<Option<String>, String> {
    let m = &s.model;
    let Some(Element::Component(c)) = m.elements.get(id).cloned() else { return Err(format!("{id} is no fitting")) };
    if c.tilt.is_some() || c.host.is_some() || c.adaptive.is_some() {
        return Ok(Some(format!("{id} is tilted or on a host: it isn't joined to a run")));
    }
    let Some(cat) = ports(m, &c).first().map(|p| p.0) else { return Ok(Some(format!("{id} has no connector for a run"))) };
    let of = |m: &Model, c: &Component| -> Vec<(P3, P3)> { ports(m, c).into_iter().filter(|p| p.0 == cat).map(|p| (p.1, p.2)).collect() };
    let level = c.level;
    let found = host.or_else(|| under(m, cat, c.at).map(|u| u.0));
    let Some((host, g)) = found.and_then(|h| Some((h, m.run_geom(m.elements.get(h)?)?))) else {
        return Ok(Some(format!("{id}: there is no {cat} under it to join")));
    };
    let l = g.length();
    let x = mul(sub(g.b, g.a), 1.0 / l.max(JOINT));
    if l < 2.0 * JOINT || x[2].abs() > 0.02 {
        return Ok(Some(format!("{id}: {host} is too steep for it to be turned to")));
    }
    if pinned(m, &[host]) {
        return Ok(Some(format!("{host} is pinned: {id} isn't joined to it")));
    }
    let straight = |a: P3, b: P3| dot(a, b) > 0.9998;
    let through = |q: &[(P3, P3)]| -> Option<(usize, usize)> {
        let i = q.iter().position(|p| straight(p.1, mul(x, -1.0)))?;
        let line = |p: P3| len(sub(sub(p, q[i].0), mul(x, dot(sub(p, q[i].0), x)))) <= JOINT;
        let j = q.iter().position(|p| straight(p.1, x) && line(p.0))?;
        Some((i, j))
    };
    // The ends of other runs of its kind near it, joined to nothing.
    let reach = REACH + 2.0 * g.width;
    let free: Vec<End> = crate::walls::RunsNear::new(m)
        .runs_near_box([c.at.0, c.at.1, c.at.0, c.at.1], reach, g.z_span().0, g.z_span().1)
        .into_iter()
        .filter(|o| *o != host && !pinned(m, &[*o]))
        .filter_map(|o| Some((o, m.elements.get(o).filter(|e| e.category() == cat).and_then(|e| m.run_geom(e))?)))
        .filter(|(_, g)| g.length() > JOINT)
        .flat_map(|(o, g)| ends(o, &g))
        .filter(|e| !taken(m, level, e.point, id))
        .collect();
    let q = of(m, &c);
    if let Some((i, _)) = through(&q) {
        // Slid along the run, or turned round on it, to a branch that waits for one of its other connectors.
        let mut best: Option<(f64, Component)> = None;
        for turn in [0.0, 180.0] {
            let t = turned(&c, turn);
            let q = of(m, &t);
            for p in q.iter().filter(|p| dot(p.1, x).abs() < 0.9) {
                for e in free.iter().filter(|e| straight(e.away, p.1)) {
                    let w = sub(e.point, p.0);
                    let rest = sub(w, mul(e.away, dot(w, e.away)));
                    let n = cross(x, e.away);
                    let slide = dot(cross(rest, e.away), n) / dot(n, n).max(1e-9);
                    let score = slide.abs() + if turn == 0.0 { 0.0 } else { 0.5 };
                    if len(sub(rest, sub(mul(x, slide), mul(e.away, slide * dot(x, e.away))))) <= JOINT
                        && slide.abs() <= e.width.max(g.width)
                        && dot(w, e.away).abs() <= reach
                        && best.as_ref().is_none_or(|b| score < b.0)
                    {
                        best = Some((score, moved(&t, mul(x, slide))));
                    }
                }
            }
        }
        let c = best.map_or(c, |b| b.1);
        // Its middle on the run's line.
        let q = of(m, &c);
        let (i, j) = through(&q).unwrap_or((i, i));
        let w = sub(q[i].0, g.a);
        let c = moved(&c, mul(sub(w, mul(x, dot(w, x))), -1.0));
        let (lo, hi) = (dot(sub(q[i].0, g.a), x), dot(sub(q[j].0, g.a), x));
        let on = |t: f64| add(g.a, mul(x, t));
        let (before, after) = (lo > JOINT, hi < l - JOINT);
        if !(before || after) || hi < 0.0 || lo > l {
            return Ok(Some(format!("{host} is too short for {id}")));
        }
        for (end, cut) in [(g.a, !before), (g.b, !after)] {
            if cut && taken(m, level, end, id) {
                return Ok(Some(format!("{id}: too near the fitting at {host}'s end to go between them")));
            }
        }
        s.model_mut().elements.insert(id, Element::Component(c));
        let m = s.model_mut();
        if before && after {
            let rest = split(m, host, (lo + hi) / 2.0 / l).ok_or_else(|| format!("{host} could not be split"))?;
            crate::run_props::put_end(m, host, true, on(lo));
            crate::run_props::put_end(m, rest, false, on(hi));
        } else {
            crate::run_props::put_end(m, host, before, on(if before { lo } else { hi }));
        }
    } else {
        let near = |e: &End| P2(e.point[0], e.point[1]).dist(c.at);
        let [a, b] = ends(host, &g);
        let e = if near(&a) <= near(&b) { a } else { b };
        if taken(m, level, e.point, id) {
            return Ok(Some(format!("{host} already has a fitting at that end")));
        }
        let angle = |v: P3| v[1].atan2(v[0]).to_degrees();
        // The run that ends there across it, and how the fitting stands best: facing the one, then the other.
        let corner = free.iter().find(|o| {
            dot(o.away, e.away).abs() < 0.99 && P2(o.point[0], o.point[1]).dist(P2(e.point[0], e.point[1])) <= e.width.max(o.width) + JOINT
        });
        let mut best: Option<(f64, Component, usize, Option<usize>)> = None;
        for (i, p) in q.iter().enumerate().filter(|(_, p)| p.1[2].abs() < 0.02) {
            let turn = crate::model::normalize_angle(angle(e.away) - angle(p.1));
            let turn = if turn > 180.0 { turn - 360.0 } else { turn };
            for mirrored in [false, true] {
                let mut t = turned(&c, turn);
                if mirrored {
                    // Turned over about the line of that connector.
                    let own = angle(p.1) - c.angle;
                    t = Component { mirrored: !c.mirrored, angle: crate::model::normalize_angle(t.angle + 2.0 * own), ..t };
                }
                let q = of(m, &t);
                if !q.get(i).is_some_and(|p| dot(p.1, e.away) > 0.999) {
                    continue;
                }
                let other = corner.and_then(|o| q.iter().enumerate().position(|(k, p)| k != i && dot(p.1, o.away) > 0.999));
                let score =
                    turn.abs() + if mirrored { 400.0 } else { 0.0 } + if corner.is_some() && other.is_none() { 1000.0 } else { 0.0 };
                if best.as_ref().is_none_or(|b| score < b.0) {
                    best = Some((score, t, i, other));
                }
            }
        }
        let Some((_, t, i, other)) = best else { return Ok(Some(format!("{id} has no connector that faces {host}"))) };
        let q = of(m, &t);
        let by = match other.zip(corner) {
            Some((j, o)) => {
                let meet = |p: P3, d: P3, r: P3, f: P3| -> P3 {
                    let k = d[0] * f[1] - d[1] * f[0];
                    let w = sub(r, p);
                    add(p, mul(d, (w[0] * f[1] - w[1] * f[0]) / if k.abs() < 1e-9 { 1.0 } else { k }))
                };
                sub(meet(e.point, e.away, o.point, o.away), meet(q[i].0, q[i].1, q[j].0, q[j].1))
            }
            None => sub(e.point, q[i].0),
        };
        let t = moved(&t, by);
        let at = of(m, &t).get(i).map_or(e.point, |p| p.0);
        if dot(sub(at, e.point), e.away) > e.length - JOINT {
            return Ok(Some(format!("{host} is too short for {id}")));
        }
        let m = s.model_mut();
        m.elements.insert(id, Element::Component(t));
        crate::run_props::put_end(m, host, e.at_end, at);
    }
    // The runs that wait for its other connectors, brought to them.
    let Some(Element::Component(c)) = s.model.elements.get(id).cloned() else { return Ok(None) };
    for (p, way) in of(&s.model, &c) {
        if runs(&s.model, cat, p).iter().any(|(o, g)| ends(*o, g).iter().any(|e| len(sub(e.point, p)) <= JOINT)) {
            continue;
        }
        let best = free
            .iter()
            .filter_map(|e| end_of(&s.model, e.id, e.at_end))
            .filter(|e| straight(e.away, way))
            .filter(|e| {
                let w = sub(p, e.point);
                let along = dot(w, e.away);
                len(sub(w, mul(e.away, along))) <= JOINT && along.abs() <= reach && along < e.length - JOINT
            })
            .min_by(|a, b| len(sub(a.point, p)).total_cmp(&len(sub(b.point, p))));
        if let Some(e) = best {
            crate::run_props::put_end(s.model_mut(), e.id, e.at_end, p);
        }
    }
    resize(s, &c, cat);
    Ok(None)
}

/// The runs at component `c`'s connectors of another size, whose other ends are free, put on a type of the connector's size:
/// past a transition a duct goes on in the smaller size.
fn resize(s: &mut Session, c: &Component, cat: &str) {
    for (k, at, _) in s.model.component_connectors(c) {
        let (Some(at), Some(w)) = (at.filter(|_| k.kind.run_category() == Some(cat)), k.size) else { continue };
        let found = runs(&s.model, cat, at).into_iter().flat_map(|(o, g)| ends(o, &g)).find(|e| len(sub(e.point, at)) <= JOINT);
        let Some(e) = found else { continue };
        let (round, d) = (k.height.is_none(), k.height.unwrap_or(w));
        if e.round == round && (e.width - w).abs() < 0.5 && (e.size().1 - d).abs() < 0.5 {
            continue;
        }
        let m = &s.model;
        let Some(far) = end_of(m, e.id, !e.at_end) else { continue };
        let alone = !runs(m, cat, far.point).iter().any(|(o, g)| *o != e.id && ends(*o, g).iter().any(|x| far.meets(x)));
        let sizes = (1.0..=5000.0).contains(&w) && (1.0..=5000.0).contains(&d);
        if !alone || !sizes || !joints_at(m, c.level, far.point).is_empty() || !super::tap::taps_on(m, e.id).is_empty() {
            continue;
        }
        let Some((name, ty)) = m.elements.get(e.id).and_then(|x| Some((x.run()?.type_name.clone(), m.run_type(x)?.clone()))) else {
            continue;
        };
        let ty = crate::run_props::type_for(s, cat, (&name, ty), round, w, d);
        let m = s.model_mut();
        if let Some(r) = m.elements.get_mut(e.id).and_then(Element::run_mut) {
            r.type_name = ty;
        }
        // Its middle where it was, whatever it hangs by.
        crate::run_props::put_end(m, e.id, !e.at_end, far.point);
        crate::run_props::put_end(m, e.id, e.at_end, at);
    }
}
