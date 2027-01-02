//! Commands that model what no type makes: forms drawn in the project and voids that cut (Revit's Model In-Place), walls embedded in
//! others, curtain systems, regions of a face, columns' heads, beams' plates, slanted columns, downpipes and model lines. The shapes
//! are [`crate::made::forms`]'; what follows its host is kept by [`crate::made`].

use super::modelling::{P3, count, made_material, within};
use super::*;
use crate::made::{self, CLASSES, Faces, Head, Lay, Made, Side, Solid};

/// The points of `key`, each [x, y] or [x, y, z]; a z left out is 0.
fn path3(c: &str, p: &Value, key: &str) -> Result<Vec<P3>, String> {
    let list = p.get(key).and_then(Value::as_array).ok_or_else(|| bad(c, format!("`{key}` is a list of points [x, y] or [x, y, z]")))?;
    if list.len() > 5000 {
        return Err(bad(c, format!("`{key}` is at most 5000 points")));
    }
    let of = |v: &Value| -> Option<P3> {
        let n: Vec<f64> = v.as_array()?.iter().map(Value::as_f64).collect::<Option<_>>()?;
        let q = match n.as_slice() {
            [x, y] => [*x, *y, 0.0],
            [x, y, z] => [*x, *y, *z],
            _ => return None,
        };
        q.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD).then_some(q)
    };
    let pts: Option<Vec<P3>> = list.iter().map(of).collect();
    pts.ok_or_else(|| bad(c, format!("`{key}` is points [x, y] or [x, y, z] in mm, each within {MAX_COORD}")))
}

/// A ring drawn in plan, less a last point on its first.
fn outline(c: &str, p: &Value, key: &str) -> Result<Vec<P2>, String> {
    let mut ring = points(c, p, key)?;
    ring.dedup_by(|a, b| a.dist(*b) < 0.5);
    if ring.len() > 3 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.dist(*b) < 0.5) {
        ring.pop();
    }
    if ring.len() < 3 || geom::area(&ring).abs() < 1.0 {
        return Err(bad(c, format!("`{key}` is 3 points or more round an area")));
    }
    Ok(ring)
}

/// A section about its middle: `profile` as points, or by name `width` by `depth`.
fn section(c: &str, p: &Value, name: &str, w: f64, d: f64) -> Result<Vec<P2>, String> {
    if p.get("profile").is_some_and(Value::is_array) {
        return outline(c, p, "profile");
    }
    let name = choice(c, p, "profile", &["round", "rectangle", "half_round", "triangle"], name)?;
    let (w, d) = (within(c, p, "width", w, 1.0, 20_000.0)?, within(c, p, "depth", d, 1.0, 20_000.0)?);
    let round = |from: f64, turn: f64, n: usize| -> Vec<P2> {
        (0..n).map(|i| (from + turn * i as f64 / n as f64).to_radians()).map(|a| P2(w / 2.0 * a.cos(), d / 2.0 * a.sin())).collect()
    };
    Ok(match name {
        "round" => round(0.0, 360.0, 24),
        "half_round" => {
            let mut r = round(0.0, 180.0, 12);
            r.push(P2(-w / 2.0, 0.0));
            r
        }
        "triangle" => vec![P2(-w / 2.0, -d / 2.0), P2(w / 2.0, -d / 2.0), P2(0.0, d / 2.0)],
        _ => vec![P2(-w / 2.0, -d / 2.0), P2(w / 2.0, -d / 2.0), P2(w / 2.0, d / 2.0), P2(-w / 2.0, d / 2.0)],
    })
}

/// `ring` about `o`, to a hundredth of a millimetre.
fn about(ring: &[P2], o: P2) -> Vec<P2> {
    ring.iter().map(|q| P2(hundredth(q.0 - o.0), hundredth(q.1 - o.1))).collect()
}

fn middle(ring: &[P2]) -> P2 {
    let c = geom::centroid(ring);
    P2(c.0.round(), c.1.round())
}

/// What a void cuts: `ids`, each of a kind that can be cut, by GUID.
fn cut_hosts(c: &str, m: &Model, p: &Value) -> Result<Vec<Guid>, String> {
    let ids = ids_param(c, m, p)?;
    for id in &ids {
        let e = m.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let takes = e.run().is_some()
            || matches!(e.category(), "wall" | "floor" | "ceiling" | "roof" | "toposolid" | "column" | "structuralcolumn" | "footing");
        if !takes {
            return Err(bad(
                c,
                format!("{id} is a {}: a void cuts walls, slabs, roofs, columns, footings, the ground and runs", e.category()),
            ));
        }
    }
    Ok(ids.iter().map(|id| m.guid(*id)).collect())
}

pub(super) fn model_in_place(s: &mut Session, p: &Value) -> R {
    let c = "model_in_place";
    only(
        c,
        p,
        &[
            "shape", "boundary", "holes", "height", "scale", "twist", "lean", "at", "profile", "angle", "points", "closed", "width",
            "depth", "void", "ids", "name", "class", "material", "level", "offset",
        ],
    )?;
    let m = &s.model;
    let level = level_param(c, m, p, "level")?;
    let offset = within(c, p, "offset", 0.0, -MAX_COORD, MAX_COORD)?;
    let shape = choice(c, p, "shape", &["extrusion", "blend", "revolve", "sweep"], "extrusion")?;
    let height = within(c, p, "height", 3000.0, 1.0, 1_000_000.0)?;
    let base = m.elevation(level) + offset;
    let (solid, at): (Solid, P3) = match shape {
        "revolve" => {
            let at = point_req(c, p, "at")?;
            let (r, angle) = (within(c, p, "width", 2000.0, 2.0, 1_000_000.0)? / 2.0, within(c, p, "angle", 360.0, 1.0, 360.0)?);
            let arc = |from: f64, to: f64| (0..=12).map(move |i| (from + (to - from) * f64::from(i) / 12.0).to_radians());
            let ring = if p.get("profile").is_some_and(Value::is_array) {
                outline(c, p, "profile")?
            } else {
                match choice(c, p, "profile", &["cylinder", "cone", "dome", "sphere", "ring", "bowl"], "dome")? {
                    "cylinder" => vec![P2(0.0, 0.0), P2(r, 0.0), P2(r, height), P2(0.0, height)],
                    "cone" => vec![P2(0.0, 0.0), P2(r, 0.0), P2(0.0, height)],
                    "sphere" => arc(-90.0, 90.0).map(|a| P2((r * a.cos()).max(0.0), r + r * a.sin())).collect(),
                    "ring" => {
                        let t = within(c, p, "depth", r / 2.0, 1.0, r)? / 2.0;
                        (0..24).map(|i| f64::from(i) * 15.0_f64.to_radians()).map(|a| P2(r - t + t * a.cos(), t + t * a.sin())).collect()
                    }
                    "bowl" => {
                        let t = within(c, p, "depth", (r / 10.0).max(1.0), 1.0, r / 1.5)?;
                        let inner = (r - t).max(0.1);
                        let deep = (height - t).max(0.1);
                        arc(-90.0, 0.0)
                            .map(|a| P2((r * a.cos()).max(0.0), height + height * a.sin()))
                            .chain(arc(0.0, -90.0).map(|a| P2((inner * a.cos()).max(0.0), height + deep * a.sin())))
                            .collect()
                    }
                    _ => {
                        std::iter::once(P2(0.0, 0.0)).chain(arc(0.0, 90.0).map(|a| P2((r * a.cos()).max(0.0), height * a.sin()))).collect()
                    }
                }
            };
            (Solid::Revolve { ring: about(&ring, P2(0.0, 0.0)), angle }, [at.0, at.1, base])
        }
        "sweep" => {
            let mut pts = path3(c, p, "points")?;
            let near = |a: P3, b: P3| (0..3).all(|k| (a[k] - b[k]).abs() < 1.0);
            let shut = pts.len() > 3 && pts.first().zip(pts.last()).is_some_and(|(a, b)| near(*a, *b));
            if shut {
                pts.pop();
            }
            let closed = shut || flag(c, p, "closed")?;
            let ring = section(c, p, "round", 200.0, 200.0)?;
            let first = pts.first().copied().ok_or_else(|| bad(c, "`points` is the way it runs: 2 points or more"))?;
            let path = pts.iter().map(|q| [hundredth(q[0] - first[0]), hundredth(q[1] - first[1]), hundredth(q[2])]).collect();
            (Solid::Sweep { path, closed, ring: about(&ring, P2(0.0, 0.0)) }, [first[0], first[1], base])
        }
        _ => {
            let ring = outline(c, p, "boundary")?;
            let o = middle(&ring);
            let holes: Vec<Vec<P2>> = match p.get("holes") {
                v if absent(v) => Vec::new(),
                Some(v) => v
                    .as_array()
                    .filter(|a| a.len() <= 200)
                    .ok_or_else(|| bad(c, "`holes` is at most 200 rings of points"))?
                    .iter()
                    .map(|h| outline(c, &json!({"holes": h}), "holes").map(|r| about(&r, o)))
                    .collect::<Result<_, _>>()?,
                None => Vec::new(),
            };
            let ring = about(&ring, o);
            let solid = if shape == "blend" {
                if !holes.is_empty() {
                    return Err(bad(c, "a blend takes no `holes`: cut them with a void"));
                }
                Solid::Blend {
                    ring,
                    height,
                    scale: within(c, p, "scale", 1.0, 0.0, 100.0)?,
                    twist: within(c, p, "twist", 0.0, -3600.0, 3600.0)?,
                    lean: point_opt(c, p, "lean")?.unwrap_or_default(),
                }
            } else {
                Solid::Extrusion { ring, holes, height }
            };
            (solid, [o.0, o.1, base])
        }
    };
    let void = flag(c, p, "void")?;
    let hosts = if absent(p.get("ids")) { Vec::new() } else { cut_hosts(c, m, p)? };
    if void && hosts.is_empty() {
        return Err(bad(c, "a void cuts something: give `ids`, the elements it goes through"));
    }
    if !void && !hosts.is_empty() {
        return Err(bad(c, "`ids` is what a void cuts: give `void` too"));
    }
    let names: Vec<&str> = CLASSES.iter().map(|(n, ..)| *n).collect();
    let class = choice(c, p, "class", &names, "generic")?.to_string();
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None if void => m.language.word("Void").to_string(),
        None => m.language.word("In-Place Form").to_string(),
    };
    let made = Made::Form { name, solid, void, hosts, class, material: made_material(c, m, p)? };
    let id = made::put(s, made, level, at, 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

/// Puts a void through `hosts`.
#[allow(clippy::too_many_arguments)]
fn cut(s: &mut Session, c: &str, name: &str, solid: Solid, hosts: Vec<Guid>, level: Guid, at: P3, angle: f64) -> Result<Id, String> {
    let name = s.model.language.word(name).to_string();
    let made = Made::Form { name, solid, void: true, hosts, class: String::new(), material: String::new() };
    made::put(s, made, level, at, angle).map_err(|e| bad(c, e))
}

pub(super) fn cut_openings(s: &mut Session, p: &Value) -> R {
    let c = "cut_openings";
    only(c, p, &["ids", "id", "boundary", "from", "to", "level"])?;
    let hosts = cut_hosts(c, &s.model, p)?;
    if hosts.is_empty() {
        return Err(bad(c, "give what it goes through: `ids`"));
    }
    let ring = outline(c, p, "boundary")?;
    let level = level_param(c, &s.model, p, "level")?;
    // Through all of them, unless told from where to where.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for g in &hosts {
        let Some(id) = s.model.elements.id(*g) else { continue };
        for (t, _) in crate::view3d::element_triangles(&s.model, id) {
            for q in t {
                (lo, hi) = (lo.min(q[2]), hi.max(q[2]));
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return Err(bad(c, "they have no shape to cut"));
    }
    let base = s.model.elevation(level);
    let from = if absent(p.get("from")) { lo - 100.0 } else { base + within(c, p, "from", 0.0, -MAX_COORD, MAX_COORD)? };
    let to = if absent(p.get("to")) { hi + 100.0 } else { base + within(c, p, "to", 0.0, -MAX_COORD, MAX_COORD)? };
    if to - from < 1.0 {
        return Err(bad(c, "`to` is over `from`"));
    }
    let o = middle(&ring);
    let solid = Solid::Extrusion { ring: about(&ring, o), holes: Vec::new(), height: hundredth(to - from) };
    let id = cut(s, c, "Opening", solid, hosts, level, [o.0, o.1, hundredth(from)], 0.0)?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn wall_niche(s: &mut Session, p: &Value) -> R {
    let c = "wall_niche";
    only(c, p, &["id", "at", "width", "height", "sill", "depth", "side"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").unwrap_or(&Value::Null))?;
    let w = m.wall(id).ok_or_else(|| bad(c, format!("{id} isn't a wall")))?;
    let at = point_req(c, p, "at")?;
    let thick = m.thickness(w);
    let (width, height) = (within(c, p, "width", 600.0, 10.0, 100_000.0)?, within(c, p, "height", 900.0, 10.0, 100_000.0)?);
    let sill = within(c, p, "sill", 900.0, 0.0, 100_000.0)?;
    let depth = within(c, p, "depth", hundredth(thick / 2.0), 1.0, 100_000.0)?;
    if depth >= thick {
        return Err(bad(c, format!("wall {id} is {thick:.0} mm thick: a niche is shallower, and a Wall Opening goes through")));
    }
    let side = if choice(c, p, "side", &["exterior", "interior"], "interior")? == "exterior" { Side::Exterior } else { Side::Interior };
    let (o, u, n) = made::forms::wall_frame(m, id, side).map_err(|e| bad(c, e))?;
    let along = (at - P2(o[0], o[1])).dot(P2(u[0], u[1]));
    let long = w.start.dist(w.end);
    if along - width / 2.0 < 0.0 || along + width / 2.0 > long {
        return Err(bad(c, "the niche reaches past the wall's end"));
    }
    let (u, n) = (P2(u[0], u[1]), P2(n[0], n[1]));
    let foot = P2(o[0], o[1]) + u * along;
    let ring = [-width / 2.0, width / 2.0].map(|x| foot + u * x);
    let ring = [ring[0] + n * 10.0, ring[1] + n * 10.0, ring[1] - n * depth, ring[0] - n * depth];
    let (level, z, host) = (w.level, o[2] + sill, m.guid(id));
    let solid = Solid::Extrusion { ring: about(&ring, foot), holes: Vec::new(), height };
    let id = cut(s, c, "Niche", solid, vec![host], level, [foot.0, foot.1, z], 0.0)?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn beam_opening(s: &mut Session, p: &Value) -> R {
    let c = "beam_opening";
    only(c, p, &["ids", "id", "at", "count", "width", "height", "profile", "up"])?;
    let ids = ids_param(c, &s.model, p)?;
    let (w, h) = (within(c, p, "width", 200.0, 5.0, 20_000.0)?, within(c, p, "height", 200.0, 5.0, 20_000.0)?);
    let round = choice(c, p, "profile", &["round", "rectangle"], "round")? == "round";
    let up = within(c, p, "up", 0.0, -10_000.0, 10_000.0)?;
    let n = count(c, p, "count", 1, 1, 200)?;
    let ring = section(c, &json!({"profile": if round { "round" } else { "rectangle" }, "width": w, "depth": h}), "round", w, h)?;
    if ids.is_empty() {
        return Err(bad(c, "give the beams: `ids`"));
    }
    if n > 1 && !absent(p.get("at")) {
        return Err(bad(c, "`at` is one opening's place, `count` how many evenly along: give one of them"));
    }
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let g = m.run_geom(e).filter(|g| !g.vertical()).ok_or_else(|| bad(c, format!("{id} isn't a beam")))?;
        let level = m.level_of(e).ok_or_else(|| bad(c, format!("{id} has no level")))?;
        if h + 2.0 * up.abs() >= g.depth {
            return Err(bad(c, format!("beam {id} is {:.0} mm deep: an opening {h:.0} mm high doesn't fit in it there", g.depth)));
        }
        let (l, d) = (g.length(), sub3(g.b, g.a));
        let way = P2(d[0], d[1]).unit();
        let places: Vec<f64> = if n == 1 && !absent(p.get("at")) {
            let at = point_req(c, p, "at")?;
            vec![(at - P2(g.a[0], g.a[1])).dot(way) / P2(d[0], d[1]).length().max(1e-9) * l]
        } else {
            (1..=n).map(|i| l * i as f64 / (n + 1) as f64).collect()
        };
        let host = m.guid(id);
        let across = way.perp();
        let half = g.width / 2.0 + 50.0;
        for x in places {
            if x - w / 2.0 < 0.0 || x + w / 2.0 > l {
                return Err(bad(c, format!("the opening reaches past beam {id}'s end")));
            }
            let mid: P3 = [0, 1, 2].map(|k| g.a[k] + d[k] * x / l + if k == 2 { up } else { 0.0 });
            let far = across * (2.0 * half);
            let solid = Solid::Sweep { path: vec![[0.0; 3], [hundredth(far.0), hundredth(far.1), 0.0]], closed: false, ring: ring.clone() };
            let from = P2(mid[0], mid[1]) - across * half;
            made.push(cut(s, c, "Beam Opening", solid, vec![host], level, [from.0, from.1, mid[2]], 0.0)?);
        }
    }
    Ok(json!({"ids": made}))
}

pub(super) fn cope(s: &mut Session, p: &Value) -> R {
    let c = "cope";
    only(c, p, &["ids", "id", "by", "gap"])?;
    let ids = ids_param(c, &s.model, p)?;
    let by = element_id(c, &s.model, p.get("by").unwrap_or(&Value::Null))?;
    let gap = within(c, p, "gap", 12.0, 0.0, 500.0)?;
    let mut out = Vec::new();
    for id in ids {
        let m = &s.model;
        let level = |i: Id| m.elements.get(i).filter(|e| e.category() == "beam").and_then(|e| e.run()).map(|r| r.level);
        let (Some(level), Some(_)) = (level(id), level(by)) else { return Err(bad(c, format!("{id} and {by} aren't both beams"))) };
        let (beam, by) = (m.guid(id), m.guid(by));
        if m.elements.values().any(|e| matches!(e, Element::Component(k) if matches!(k.made.as_deref(), Some(Made::Cope { beam: a, by: b, .. }) if *a == beam && *b == by))) {
            return Err(bad(c, format!("beam {id} is coped to it already: `edit_made` changes its gap")));
        }
        out.push(made::put(s, Made::Cope { beam, by, gap }, level, [0.0; 3], 0.0).map_err(|e| bad(c, format!("beam {id}: {e}")))?);
    }
    if out.is_empty() { Err(bad(c, "give the beams to cut: `ids`")) } else { Ok(json!({"ids": out})) }
}

fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn embed_wall(s: &mut Session, p: &Value) -> R {
    let c = "embed_wall";
    only(c, p, &["ids", "id", "host"])?;
    let ids = super::outdoor::walls_in(c, &s.model, p)?;
    let given = if absent(p.get("host")) { None } else { Some(element_id(c, &s.model, p.get("host").unwrap_or(&Value::Null))?) };
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let Some(w) = m.wall(id).cloned() else { continue };
        let me = m.guid(id);
        if m.elements
            .values()
            .any(|e| matches!(e, Element::Component(k) if matches!(k.made.as_deref(), Some(Made::Embed { wall, .. }) if *wall == me)))
        {
            return Err(bad(c, format!("wall {id} is embedded already")));
        }
        let (lo, hi) = (m.own_base(&w), m.own_top(&w));
        // The wall it runs along inside of, both its ends in its body and its height within reach of it.
        let within = |h: &crate::model::Wall| {
            let axis = Axis::of(h);
            let (ext, int) = crate::walls::faces(m, h);
            [w.start, w.end].iter().all(|q| {
                let (s, d) = axis.project(*q);
                (-1.0..=axis.length() + 1.0).contains(&s) && d <= ext + 1.0 && d >= int - 1.0
            }) && m.own_base(h) < hi - 1.0
                && m.own_top(h) > lo + 1.0
        };
        let host = match given {
            Some(h) if h != id && m.wall(h).is_some_and(within) => h,
            Some(h) => return Err(bad(c, format!("wall {id} doesn't run inside wall {h}: draw it along that wall, between its faces"))),
            None => m
                .elements
                .iter()
                .filter_map(|(k, e)| matches!(e, Element::Wall(h) if *k != id && h.panel_of.is_none() && within(h)).then_some(*k))
                .max_by(|a, b| {
                    let long = |k: &Id| m.wall(*k).map_or(0.0, |h| Axis::of(h).length());
                    long(a).total_cmp(&long(b))
                })
                .ok_or_else(|| bad(c, format!("wall {id} runs inside no other wall: draw it along one, between its faces")))?,
        };
        let (level, host) = (w.level, m.guid(host));
        if let Some(Element::Wall(w)) = s.model_mut().elements.get_mut(id) {
            (w.join, w.room_bounding) = (false, false);
        }
        made.push(made::put(s, Made::Embed { host, wall: me }, level, [w.start.0, w.start.1, lo], 0.0).map_err(|e| bad(c, e))?);
    }
    Ok(json!({"ids": made}))
}

pub(super) fn curtain_system(s: &mut Session, p: &Value) -> R {
    let c = "curtain_system";
    only(c, p, &["ids", "id", "faces", "across", "up", "width", "depth", "glass", "out", "material", "pane", "pattern", "angle"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give what it stands on: `ids`"));
    }
    let faces = match choice(c, p, "faces", &["sides", "top", "all", "exterior"], "sides")? {
        "top" => Faces::Top,
        "all" => Faces::All,
        "exterior" => Faces::Exterior,
        _ => Faces::Sides,
    };
    let m = &s.model;
    let pane = match string(c, p, "pane")? {
        Some(n) if n.is_empty() || m.materials.contains_key(&n) => n,
        Some(n) => return Err(bad(c, format!("there's no material `{n}`"))),
        None => {
            ["Glass", "Clear Glass"].iter().map(|n| m.language.word(n)).find(|n| m.materials.contains_key(*n)).unwrap_or("").to_string()
        }
    };
    let depth = within(c, p, "depth", 150.0, 5.0, 2000.0)?;
    let made = Made::Skin {
        hosts: ids.iter().map(|id| m.guid(*id)).collect(),
        faces,
        across: within(c, p, "across", 1500.0, 0.0, 100_000.0)?,
        up: within(c, p, "up", 3000.0, 0.0, 100_000.0)?,
        width: within(c, p, "width", 50.0, 5.0, 1000.0)?,
        depth,
        glass: within(c, p, "glass", 24.0, 0.0, 500.0)?,
        out: within(c, p, "out", hundredth(depth / 2.0), -5000.0, 5000.0)?,
        material: made_material(c, m, p)?,
        pane,
        lay: Lay {
            angle: within(c, p, "angle", 0.0, -360.0, 360.0)?,
            diagrid: choice(c, p, "pattern", &["grid", "diagrid"], "grid")? == "diagrid",
        },
    };
    let id = ids.first().copied().unwrap_or_default();
    let level = m.elements.get(id).and_then(|e| m.level_of(e)).map_or_else(|| level_param(c, m, &json!({}), "level"), Ok)?;
    let id = made::put(s, made, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

/// The material `name` names, or the first of `usual` the project has; an empty one is none.
fn or_material(c: &str, m: &Model, p: &Value, name: &str, usual: &[&str]) -> Result<String, String> {
    match string(c, p, name)? {
        Some(n) if n.is_empty() || m.materials.contains_key(&n) => Ok(n),
        Some(n) => Err(bad(c, format!("there's no material `{n}`"))),
        None => Ok(usual.iter().map(|n| m.language.word(n)).find(|n| m.materials.contains_key(*n)).unwrap_or("").to_string()),
    }
}

pub(super) fn cladding(s: &mut Session, p: &Value) -> R {
    let c = "cladding";
    only(c, p, &["ids", "id", "faces", "across", "up", "joint", "thickness", "out", "stagger", "spiders", "material", "metal", "angle"])?;
    let ids = ids_param(c, &s.model, p)?;
    let Some(first) = ids.first().copied() else { return Err(bad(c, "give what it stands on: `ids`")) };
    let faces = match choice(c, p, "faces", &["exterior", "sides", "top", "all"], "exterior")? {
        "sides" => Faces::Sides,
        "top" => Faces::Top,
        "all" => Faces::All,
        _ => Faces::Exterior,
    };
    let m = &s.model;
    let spiders = flag(c, p, "spiders")?;
    let made = Made::Cladding {
        hosts: ids.iter().map(|id| m.guid(*id)).collect(),
        faces,
        across: within(c, p, "across", if spiders { 1500.0 } else { 1200.0 }, 0.0, 100_000.0)?,
        up: within(c, p, "up", if spiders { 2000.0 } else { 600.0 }, 0.0, 100_000.0)?,
        joint: within(c, p, "joint", 10.0, 0.0, 90.0)?,
        thickness: within(c, p, "thickness", 20.0, 0.5, 500.0)?,
        out: within(c, p, "out", if spiders { 200.0 } else { 60.0 }, -5000.0, 5000.0)?,
        stagger: within(c, p, "stagger", 0.0, 0.0, 0.999)?,
        spiders,
        material: if spiders { or_material(c, m, p, "material", &["Glass", "Clear Glass"])? } else { made_material(c, m, p)? },
        metal: or_material(c, m, p, "metal", &["Steel", "Painted Steel"])?,
        lay: Lay { angle: within(c, p, "angle", 0.0, -360.0, 360.0)?, diagrid: false },
    };
    let level = m.elements.get(first).and_then(|e| m.level_of(e)).map_or_else(|| level_param(c, m, &json!({}), "level"), Ok)?;
    let id = made::put(s, made, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

/// `key`: one number, or one each way.
fn pair(c: &str, p: &Value, key: &str, default: f64, lo: f64, hi: f64) -> Result<[f64; 2], String> {
    let Some(a) = p.get(key).and_then(Value::as_array) else { return within(c, p, key, default, lo, hi).map(|v| [v, v]) };
    let [x, y] = a.as_slice() else { return Err(bad(c, format!("`{key}` is a number, or one each way: [x, y]"))) };
    let one = |v: &Value| within(c, &json!({key: v}), key, default, lo, hi);
    Ok([one(x)?, one(y)?])
}

pub(super) fn mesh(s: &mut Session, p: &Value) -> R {
    let c = "reinforcement_mesh";
    only(c, p, &["ids", "id", "face", "wires", "spacing", "cover", "angle", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the slabs or the walls: `ids`"));
    }
    let mesh = made::Mesh {
        wires: pair(c, p, "wires", 8.0, 2.0, 60.0)?,
        spacing: pair(c, p, "spacing", 200.0, 20.0, 2000.0)?,
        cover: within(c, p, "cover", 25.0, 0.0, 1000.0)?,
        angle: angle_param(c, p, "angle")?.unwrap_or(0.0),
    };
    let face = choice(c, p, "face", &["", "top", "bottom", "both", "exterior", "interior"], "")?;
    let material = or_material(c, &s.model, p, "material", &["Steel"])?;
    let mut out = Vec::new();
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let wall = m.wall(id).is_some();
        if !wall && !matches!(e, Element::Floor(_) | Element::Roof(_)) && !matches!(e.category(), "footing") {
            return Err(bad(c, format!("{id} is a {}: a mesh goes in a floor, a roof, a footing or a wall", e.category())));
        }
        let (host, level) = (m.guid(id), m.level_of(e).ok_or_else(|| bad(c, format!("{id} has no level")))?);
        let all: &[(Side, bool)] = match (wall, face) {
            (true, "exterior") => &[(Side::Exterior, false)],
            (true, "interior") => &[(Side::Interior, false)],
            (true, "" | "both") => &[(Side::Exterior, false), (Side::Interior, false)],
            (false, "" | "bottom") => &[(Side::Top, true)],
            (false, "top") => &[(Side::Top, false)],
            (false, "both") => &[(Side::Top, true), (Side::Top, false)],
            (true, _) => return Err(bad(c, "a wall's `face` is exterior, interior or both")),
            (false, _) => return Err(bad(c, "a slab's `face` is top, bottom or both")),
        };
        for (side, bottom) in all {
            let of = Made::Mesh { host, side: *side, bottom: *bottom, mesh, material: material.clone() };
            out.push(made::put(s, of, level, [0.0; 3], 0.0).map_err(|e| bad(c, format!("{id}: {e}")))?);
        }
    }
    Ok(json!({"ids": out}))
}

pub(super) fn steel_connection(s: &mut Session, p: &Value) -> R {
    let c = "steel_connection";
    only(c, p, &["ids", "id", "kind", "end", "support", "thickness", "length", "width", "height", "rows", "bolt", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the beams: `ids`"));
    }
    let names: Vec<&str> = made::JOININGS.iter().map(|(n, _)| *n).collect();
    let kind = choice(c, p, "kind", &names, "end_plate")?;
    let joining = made::JOININGS.iter().find(|(n, _)| *n == kind).map_or(made::Joining::EndPlate, |(_, j)| *j);
    let sizes = made::Sizes {
        thickness: within(c, p, "thickness", 12.0, 1.0, 200.0)?,
        length: within(c, p, "length", 0.0, 0.0, 10_000.0)?,
        width: within(c, p, "width", 0.0, 0.0, 10_000.0)?,
        height: within(c, p, "height", 0.0, 0.0, 10_000.0)?,
        rows: super::modelling::count(c, p, "rows", 0, 0, 50)?,
        bolt: within(c, p, "bolt", 20.0, 0.0, 100.0)?,
    };
    let ends: &[bool] = match choice(c, p, "end", &["both", "start", "end"], "both")? {
        "start" => &[false],
        "end" => &[true],
        _ => &[false, true],
    };
    let given = if absent(p.get("support")) { None } else { Some(element_id(c, &s.model, &p["support"])?) };
    let material = or_material(c, &s.model, p, "material", &["Steel"])?;
    let mut out = Vec::new();
    for id in ids {
        for end in ends {
            let m = &s.model;
            let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
            let (Some(level), Some(g)) = (e.run().filter(|_| e.category() == "beam").map(|r| r.level), m.run_geom(e)) else {
                return Err(bad(c, format!("{id} isn't a beam or a brace")));
            };
            let (a, b) = if *end { (g.b, g.a) } else { (g.a, g.b) };
            let long = g.length().max(1e-6);
            let way = std::array::from_fn(|i| (b[i] - a[i]) / long);
            // A splice is on the beam's own end; anything else on the face of what it runs into.
            let found = if joining == made::Joining::Splice { None } else { given.or_else(|| made::fixings::support(m, id, a, way)) };
            let of =
                Made::Joint { beam: m.guid(id), end: *end, support: found.map(|i| m.guid(i)), joining, sizes, material: material.clone() };
            out.push(made::put(s, of, level, [0.0; 3], 0.0).map_err(|e| bad(c, format!("beam {id}: {e}")))?);
        }
    }
    Ok(json!({"ids": out}))
}

/// A region on the top of slab or ground `id`.
pub(super) fn on_top(s: &mut Session, c: &str, id: Id, ring: &[P2], name: String, thickness: f64, material: String) -> Result<Id, String> {
    let m = &s.model;
    let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
    let level = m.level_of(e).ok_or_else(|| bad(c, format!("{id} has no level")))?;
    let o = middle(ring);
    let made = Made::Patch { name, host: m.guid(id), side: Side::Top, ring: about(ring, o), thickness, material };
    made::put(s, made, level, [o.0, o.1, 0.0], 0.0).map_err(|e| bad(c, e))
}

pub(super) fn split_face(s: &mut Session, p: &Value) -> R {
    let c = "split_face";
    only(c, p, &["id", "side", "boundary", "name", "thickness", "material"])?;
    let m = &s.model;
    let id = element_id(c, m, p.get("id").unwrap_or(&Value::Null))?;
    let wall = m.wall(id).is_some();
    let side = choice(c, p, "side", &["exterior", "interior", "top"], if wall { "exterior" } else { "top" })?;
    if wall != (side != "top") {
        return Err(bad(c, "a wall's `side` is exterior or interior, a slab's, a roof's or the ground's is top"));
    }
    let ring = outline(c, p, "boundary")?;
    let name = string(c, p, "name")?.unwrap_or_else(|| m.language.word("Split Face").to_string());
    let (t, material) = (within(c, p, "thickness", 2.0, 0.5, 5000.0)?, made_material(c, m, p)?);
    let new = if side == "top" {
        on_top(s, c, id, &ring, name, t, material)?
    } else {
        let level = m.wall(id).map(|w| w.level).ok_or_else(|| bad(c, format!("{id} isn't a wall")))?;
        let side = if side == "exterior" { Side::Exterior } else { Side::Interior };
        let made = Made::Patch { name, host: m.guid(id), side, ring, thickness: t, material };
        made::put(s, made, level, [0.0; 3], 0.0).map_err(|e| bad(c, e))?
    };
    Ok(json!({"ids": [new]}))
}

pub(super) fn ground_region(s: &mut Session, p: &Value) -> R {
    let c = "ground_region";
    only(c, p, &["id", "boundary", "name", "thickness", "material"])?;
    let m = &s.model;
    let ring = outline(c, p, "boundary")?;
    let o = geom::centroid(&ring);
    let id = if absent(p.get("id")) {
        m.elements
            .iter()
            .find_map(|(k, e)| matches!(e, Element::Toposolid(t) if geom::contains(&t.boundary, o)).then_some(*k))
            .ok_or_else(|| bad(c, "there is no ground under it: make a Toposolid first"))?
    } else {
        element_id(c, m, p.get("id").unwrap_or(&Value::Null))?
    };
    if !matches!(m.elements.get(id), Some(Element::Toposolid(_))) {
        return Err(bad(c, format!("{id} isn't a toposolid")));
    }
    let name = string(c, p, "name")?.unwrap_or_else(|| m.language.word("Sub-Division").to_string());
    let (t, material) = (within(c, p, "thickness", 50.0, 0.5, 5000.0)?, made_material(c, m, p)?);
    Ok(json!({"ids": [on_top(s, c, id, &ring, name, t, material)?]}))
}

pub(super) fn column_head(s: &mut Session, p: &Value) -> R {
    let c = "column_head";
    only(c, p, &["ids", "id", "kind", "width", "depth", "height", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the columns: `ids`"));
    }
    let shape = if choice(c, p, "kind", &["drop", "capital"], "drop")? == "drop" { Head::Drop } else { Head::Capital };
    let material = made_material(c, &s.model, p)?;
    let mut made = Vec::new();
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let (Some(k), Some(t)) = (e.column(), m.column_type(e)) else { return Err(bad(c, format!("{id} isn't a column"))) };
        let (w, d) = (t.width, if t.round { t.width } else { t.depth });
        let by = if shape == Head::Drop { 3.0 } else { 2.0 };
        let width = within(c, p, "width", hundredth(w * by), 10.0, 20_000.0)?;
        let of = Made::Capital {
            column: m.guid(id),
            shape,
            width,
            depth: within(c, p, "depth", if absent(p.get("width")) { hundredth(d * by) } else { width }, 10.0, 20_000.0)?,
            height: within(c, p, "height", if shape == Head::Drop { 100.0 } else { 500.0 }, 10.0, 10_000.0)?,
            material: material.clone(),
        };
        let level = k.level;
        made.push(made::put(s, of, level, [0.0; 3], 0.0).map_err(|e| bad(c, format!("column {id}: {e}")))?);
    }
    Ok(json!({"ids": made}))
}

pub(super) fn beam_plates(s: &mut Session, p: &Value) -> R {
    let c = "beam_plates";
    only(c, p, &["ids", "id", "ends", "spacing", "thickness", "past", "material"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the beams: `ids`"));
    }
    let spacing = within(c, p, "spacing", 0.0, 0.0, 100_000.0)?;
    let made = Made::Plates {
        beam: Guid::default(),
        ends: flag_or(c, p, "ends", spacing == 0.0)?,
        spacing,
        thickness: within(c, p, "thickness", 12.0, 1.0, 500.0)?,
        past: within(c, p, "past", 0.0, 0.0, 1000.0)?,
        material: made_material(c, &s.model, p)?,
    };
    let mut out = Vec::new();
    for id in ids {
        let m = &s.model;
        let e = m.elements.get(id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let Some(level) = e.run().filter(|_| matches!(e.category(), "beam" | "framing")).map(|r| r.level) else {
            return Err(bad(c, format!("{id} isn't a beam")));
        };
        let mut one = made.clone();
        if let Made::Plates { beam, .. } = &mut one {
            *beam = m.guid(id);
        }
        out.push(made::put(s, one, level, [0.0; 3], 0.0).map_err(|e| bad(c, format!("beam {id}: {e}")))?);
    }
    Ok(json!({"ids": out}))
}

pub(super) fn slanted_column(s: &mut Session, p: &Value) -> R {
    let c = "slanted_column";
    only(c, p, &["from", "to", "height", "profile", "width", "depth", "scale", "material", "level", "offset", "structural"])?;
    let (a, b) = (point_req(c, p, "from")?, point_req(c, p, "to")?);
    let m = &s.model;
    let level = level_param(c, m, p, "level")?;
    let offset = within(c, p, "offset", 0.0, -MAX_COORD, MAX_COORD)?;
    let up = m.level_above(level).map_or(3000.0, |t| m.elevation(t) - m.elevation(level)) - offset;
    let height = within(c, p, "height", hundredth(if up > 100.0 { up } else { 3000.0 }), 10.0, 1_000_000.0)?;
    if a.dist(b) > height * 6.0 {
        return Err(bad(c, "it leans more than 80 degrees: draw a beam"));
    }
    let w = within(c, p, "width", 300.0, 10.0, 20_000.0)?;
    let ring = section(c, p, "round", w, w)?;
    let lean = P2(hundredth(b.0 - a.0), hundredth(b.1 - a.1));
    let solid = Solid::Blend { ring: about(&ring, P2(0.0, 0.0)), height, scale: within(c, p, "scale", 1.0, 0.05, 20.0)?, twist: 0.0, lean };
    let made = Made::Form {
        name: m.language.word("Slanted Column").to_string(),
        solid,
        void: false,
        hosts: Vec::new(),
        class: "column".into(),
        material: made_material(c, m, p)?,
    };
    let z = m.elevation(level) + offset;
    let id = made::put(s, made, level, [a.0, a.1, z], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn downpipe(s: &mut Session, p: &Value) -> R {
    let c = "downpipe";
    only(c, p, &["at", "to", "top", "bottom", "shoe", "profile", "width", "depth", "material", "level"])?;
    let at = point_req(c, p, "at")?;
    let m = &s.model;
    let level = level_param(c, m, p, "level")?;
    let base = m.elevation(level);
    let bottom = within(c, p, "bottom", 150.0, -MAX_COORD, MAX_COORD)?;
    let up = m.level_above(level).map_or(3000.0, |t| m.elevation(t) - base);
    let top = within(c, p, "top", hundredth(up), -MAX_COORD, MAX_COORD)?;
    // Down the wall at `at`; from `to`, the gutter's outlet, over to it by a swan neck; out at its foot by its shoe.
    let shoe = within(c, p, "shoe", 0.0, 0.0, 5000.0)?;
    let ring = section(c, p, "round", 100.0, 100.0)?;
    let neck = point_opt(c, p, "to")?.filter(|q| q.dist(at) > 1.0);
    let drop = neck.map_or(0.0, |q| q.dist(at));
    if top - bottom < drop + 50.0 + if shoe > 0.0 { 50.0 } else { 0.0 } {
        return Err(bad(c, "`top` is over `bottom` by more than its neck and its shoe take"));
    }
    let mut path: Vec<P3> = Vec::new();
    if let Some(q) = neck {
        path.push([hundredth(q.0 - at.0), hundredth(q.1 - at.1), hundredth(top - bottom)]);
        path.push([hundredth(q.0 - at.0), hundredth(q.1 - at.1), hundredth(top - bottom - 25.0)]);
        path.push([0.0, 0.0, hundredth(top - bottom - 25.0 - drop)]);
    } else {
        path.push([0.0, 0.0, hundredth(top - bottom)]);
    }
    path.push([0.0; 3]);
    if shoe > 0.0 {
        // The way the gutter is, out from the wall.
        let way = neck.map_or(P2(0.0, -1.0), |q| (q - at).unit());
        path.push([hundredth(way.0 * shoe), hundredth(way.1 * shoe), hundredth(-shoe * 0.5)]);
    }
    let made = Made::Form {
        name: m.language.word("Downpipe").to_string(),
        solid: Solid::Sweep { path, closed: false, ring: about(&ring, P2(0.0, 0.0)) },
        void: false,
        hosts: Vec::new(),
        class: "pipe".into(),
        material: made_material(c, m, p)?,
    };
    let id = made::put(s, made, level, [at.0, at.1, base + bottom], 0.0).map_err(|e| bad(c, e))?;
    Ok(json!({"ids": [id]}))
}

pub(super) fn model_line(s: &mut Session, p: &Value) -> R {
    let c = "model_line";
    only(c, p, &["points", "closed", "width", "level", "offset", "material"])?;
    let w = within(c, p, "width", 5.0, 1.0, 1000.0)?;
    let mut q = p.clone();
    q["shape"] = json!("sweep");
    q["profile"] = json!("rectangle");
    q["depth"] = json!(w);
    q["width"] = json!(w);
    q["name"] = json!(s.model.language.word("Model Line"));
    model_in_place(s, &q).map_err(|e| e.replacen("model_in_place:", "model_line:", 1))
}

/// The voids that cut each of `ids`, and the walls that stand in it: what no view shows for itself.
pub(super) fn voids_in(s: &mut Session, p: &Value) -> R {
    let c = "voids_in";
    only(c, p, &["ids", "id"])?;
    let m = &s.model;
    let hosts: Vec<Guid> = ids_param(c, m, p)?.iter().map(|id| m.guid(*id)).collect();
    let ids: Vec<Id> = m
        .elements
        .iter()
        .filter(|(_, e)| {
            let Element::Component(k) = e else { return false };
            k.made.as_deref().is_some_and(|made| hosts.iter().any(|h| made.cuts(h)))
        })
        .map(|(id, _)| *id)
        .collect();
    Ok(json!({"ids": ids}))
}

/// A form's shape changed as a drag of one of its points in space does.
pub(super) fn form_edit(s: &mut Session, p: &Value) -> R {
    let c = "form_edit";
    only(c, p, &["id", "ring", "vertex", "at", "z", "insert", "remove"])?;
    let id = element_id(c, &s.model, p.get("id").unwrap_or(&Value::Null))?;
    let m = &s.model;
    let Some(Element::Component(k)) = m.elements.get(id) else { return Err(bad(c, format!("{id} isn't a form drawn in the project"))) };
    let mut k = k.clone();
    let place = crate::groups::Placement { at: k.at, angle: k.angle, mirrored: k.mirrored };
    let foot = m.elevation(k.level) + k.offset;
    let v = count(c, p, "vertex", 0, 0, 10_000)?;
    let (insert, remove) = (flag(c, p, "insert")?, flag(c, p, "remove")?);
    let at = point_opt(c, p, "at")?.map(|q| place.backward()(q)).map(|q| P2(hundredth(q.0), hundredth(q.1)));
    let z = num(c, p, "z")?.map(|z| hundredth(z - foot));
    if z.is_some_and(|z| z.abs() > MAX_COORD) {
        return Err(bad(c, format!("`z` is a height in mm, within {MAX_COORD}")));
    }
    let whole =
        if absent(p.get("ring")) { None } else { Some(outline(c, p, "ring")?.into_iter().map(place.backward()).collect::<Vec<P2>>()) };
    let edit = |ring: &mut Vec<P2>, least: usize| -> Result<(), String> {
        if let Some(whole) = &whole {
            ring.clone_from(whole);
            return Ok(());
        }
        if remove {
            if ring.len() <= least {
                return Err(bad(c, format!("it keeps {least} points")));
            }
            if v >= ring.len() {
                return Err(bad(c, format!("it has {} points: `vertex` counts them from 0", ring.len())));
            }
            ring.remove(v);
            return Ok(());
        }
        let at = at.ok_or_else(|| bad(c, "`at` is where the point goes"))?;
        if insert && v < ring.len() {
            ring.insert(v + 1, at);
        } else {
            *ring.get_mut(v).ok_or_else(|| bad(c, format!("there is no point {v}: they count from 0")))? = at;
        }
        Ok(())
    };
    match k.made.as_deref_mut() {
        Some(Made::Form { solid: Solid::Extrusion { ring, .. } | Solid::Blend { ring, .. }, .. }) => {
            edit(ring, 3)?;
            if made::forms::crosses(ring) {
                return Err(bad(c, "its outline would cross itself"));
            }
        }
        Some(Made::Patch { side: Side::Top, ring, .. }) => {
            edit(ring, 3)?;
            if made::forms::crosses(ring) {
                return Err(bad(c, "its outline would cross itself"));
            }
        }
        Some(Made::Form { solid: Solid::Sweep { path, closed, .. }, .. }) => {
            if remove {
                if path.len() <= if *closed { 3 } else { 2 } || v >= path.len() {
                    return Err(bad(c, "it keeps the points it needs, and `vertex` counts them from 0"));
                }
                path.remove(v);
            } else {
                let old = *path.get(v).ok_or_else(|| bad(c, format!("there is no point {v}: they count from 0")))?;
                let to = [at.map_or(old[0], |q| q.0), at.map_or(old[1], |q| q.1), z.unwrap_or(old[2])];
                if insert {
                    path.insert(v + 1, to);
                } else if let Some(q) = path.get_mut(v) {
                    *q = to;
                }
            }
        }
        _ => return Err(bad(c, format!("{id} has no points to move: a form drawn as an outline or along a path has"))),
    }
    if let Some(made) = k.made.as_deref() {
        made.check().map_err(|e| bad(c, e))?;
    }
    s.model_mut().elements.insert(id, Element::Component(k));
    Ok(json!({"id": id}))
}

/// A mullion type whose section is drawn: the loop detail lines make.
pub(super) fn mullion_profile(s: &mut Session, p: &Value) -> R {
    let c = "mullion_profile";
    only(c, p, &["ids", "id", "name", "corner", "material"])?;
    let m = &s.model;
    let mut curves = Vec::new();
    for id in ids_param(c, m, p)? {
        match m.elements.get(id) {
            Some(Element::DetailLine(l)) => curves.push(l.curve.clone()),
            Some(e) => return Err(bad(c, format!("{id} is a {}: draw the section with detail lines", e.category()))),
            None => return Err(bad(c, format!("no element {id}"))),
        }
    }
    let open = || bad(c, "the lines don't close: draw one loop round the section, each line from the end of another");
    let loop_ = match curves.as_slice() {
        [one] if one.is_closed() => one.clone(),
        _ => crate::curves::join(&curves).filter(|k| k.is_closed()).ok_or_else(open)?,
    };
    let mut ring = loop_.points();
    if ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.dist(*b) < 0.01) {
        ring.pop();
    }
    if ring.len() < 3 {
        return Err(open());
    }
    if geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    let (lo, hi) = ring.iter().fold((ring[0], ring[0]), |(l, h), q| (P2(l.0.min(q.0), l.1.min(q.1)), P2(h.0.max(q.0), h.1.max(q.1))));
    let (w, d) = (hundredth(hi.0 - lo.0), hundredth(hi.1 - lo.1));
    let name = string(c, p, "name")?.unwrap_or_else(|| format!("{} {w} x {d}", m.language.word("Drawn Mullion")));
    let category = if flag(c, p, "corner")? { "cornermullion" } else { "mullion" };
    // Up the drawing is out of the wall.
    let ring: Vec<[f64; 2]> = about(&ring, (lo + hi) * 0.5).iter().map(|q| [q.0, q.1]).collect();
    let mut q = json!({"category": category, "name": name, "width": w, "depth": d, "profile": ring});
    if let Some(v) = p.get("material").filter(|v| !v.is_null()) {
        q["material"] = v.clone();
    }
    super::edit_type(s, &q).map_err(|e| e.replacen("type:", "mullion_profile:", 1))?;
    Ok(json!({"name": name, "category": category, "width": w, "depth": d}))
}

pub(super) fn panel_from_model(s: &mut Session, p: &Value) -> R {
    let c = "panel_from_model";
    only(c, p, &["ids", "id", "name", "offset", "thickness", "material", "flip"])?;
    let m = &s.model;
    let ids = ids_param(c, m, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give what the panel is modelled as: `ids`"));
    }
    let flip = flag(c, p, "flip")?;
    let named = string(c, p, "name")?;
    let one = match ids.as_slice() {
        [id] => match m.elements.get(*id) {
            Some(Element::Component(x))
                if !flip && x.tilt.is_none() && x.made.is_none() && x.params.is_empty() && x.adaptive.is_none() && !x.mirrored =>
            {
                Some((x.family.clone(), x.type_name.clone()))
            }
            _ => None,
        },
        _ => None,
    };
    let (family, type_name) = match one.filter(|(f, _)| m.families.get(f).is_some_and(|f| f.adaptive.is_none())) {
        Some(x) => x,
        None => {
            let mut tris = crate::morph::triangles(m, &ids);
            if tris.is_empty() {
                return Err(bad(c, "what is selected draws nothing in 3D to make a panel of"));
            }
            // Its wider way in plan along the panel: the box of least depth round it.
            let hull = geom::hull(tris.iter().flat_map(|(t, _)| t.iter().map(|q| P2(q[0], q[1]))).collect());
            let deep = |u: P2| {
                let across = hull.iter().map(|q| q.dot(u.perp()));
                let (lo, hi) = across.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
                hi - lo
            };
            let ways = geom::ring_edges(&hull).map(|(a, b)| (b - a).unit()).filter(|u| u.is_finite() && u.length() > 0.5);
            let u = match ids.as_slice().first().and_then(|id| m.elements.get(*id)) {
                // A component alone keeps its own front.
                Some(Element::Component(x)) if ids.len() == 1 && x.tilt.is_none() => {
                    let (sin, cos) = x.angle.to_radians().sin_cos();
                    P2(cos, sin)
                }
                _ => {
                    let least = |a: &P2, b: &P2| (deep(*a) + 1e-6 * a.1.abs()).total_cmp(&(deep(*b) + 1e-6 * b.1.abs()));
                    let u = ways.min_by(least).unwrap_or(P2(1.0, 0.0));
                    // Its front the side toward the south, as a family's is; the east, for one that runs north.
                    if u.0 > 1e-6 || (u.0.abs() <= 1e-6 && u.1 > 0.0) { u } else { u * -1.0 }
                }
            };
            let u = if flip { u * -1.0 } else { u };
            for (t, _) in &mut tris {
                for q in t.iter_mut() {
                    let at = P2(q[0], q[1]);
                    *q = [at.dot(u), at.dot(u.perp()), q[2]];
                }
            }
            let origin = crate::morph::least(&tris);
            let (colours, made) = crate::morph::colours(m, &tris);
            let material = |rgb: crate::render::Rgb| colours.get(&[rgb.0, rgb.1, rgb.2]).cloned().unwrap_or_default();
            let family = crate::morph::family(&tris, origin, &material).map_err(|why| bad(c, why))?;
            let word = named.clone().unwrap_or_else(|| m.language.word("Modelled Panel").to_string());
            let name = std::iter::once(word.clone())
                .chain((2..).map(|n| format!("{word} {n}")))
                .find(|n| !m.families.contains_key(n))
                .unwrap_or(word);
            let mm = s.model_mut();
            mm.families.insert(name.clone(), family);
            mm.adopt_materials();
            for (n, rgb) in made {
                if let Some(x) = mm.materials.get_mut(&n) {
                    x.color = rgb;
                }
            }
            (name, crate::morph::TYPE.to_string())
        }
    };
    let m = &s.model;
    let name = named.unwrap_or_else(|| {
        let word = family.clone();
        std::iter::once(word.clone())
            .chain((2..).map(|n| format!("{word} {n}")))
            .find(|n| !m.types.curtain_panel.contains_key(n))
            .unwrap_or(word)
    });
    let mut q = json!({"category": "curtainpanel", "name": name, "form": {"form": "family", "family": family, "type": type_name}});
    for key in ["offset", "thickness", "material"] {
        if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
            q[key] = v.clone();
        }
    }
    let made = super::edit_type(s, &q).map_err(|e| e.replacen("type:", "panel_from_model:", 1))?;
    Ok(json!({"name": name, "family": family, "type": type_name, "thickness": made["type"]["thickness"]}))
}
