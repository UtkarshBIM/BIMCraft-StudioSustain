//! The Facade and the Landscape tabs' own commands: a path with its kerbs, components along a line, sunshades and copings on walls, and the
//! share of a facade that is glass. Their families are [`crate::outdoor`]'s.

use super::modelling::{MOST, count, grouped, ids_in, within};
use super::*;
use crate::made::beside;

/// Loads set `set`'s families the project hasn't, with the materials they are made of: the names of those it loaded and of those it had.
pub(super) fn load(s: &mut Session, set: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let language = s.model.language;
    let (mut loaded, mut kept) = (Vec::new(), Vec::new());
    let families = crate::outdoor::families(set, language);
    for (name, color) in crate::outdoor::MATERIALS {
        let name = language.word(name);
        if families.iter().any(|(n, _)| !s.model.families.contains_key(n)) && !s.model.materials.contains_key(name) {
            super::material(s, &json!({"name": name, "color": color}))?;
        }
    }
    let m = s.model_mut();
    for (name, family) in families {
        if m.families.contains_key(&name) {
            kept.push(name);
        } else {
            m.families.insert(name.clone(), family);
            loaded.push(name);
        }
    }
    Ok((loaded, kept))
}

/// The points of `path`, and whether it closes: its last point on its first.
pub(super) fn path_of(c: &str, p: &Value) -> Result<(Vec<P2>, bool), String> {
    let mut pts = points(c, p, "points")?;
    pts.dedup_by(|a, b| a.dist(*b) < 1.0);
    let closed = pts.len() > 3 && matches!((pts.first(), pts.last()), (Some(a), Some(b)) if a.dist(*b) < 1.0);
    if closed {
        pts.pop();
    }
    if pts.len() < 2 {
        return Err(bad(c, "`points` is the line it runs along: 2 points or more, apart from one another"));
    }
    Ok((pts, closed))
}

pub(super) fn path(s: &mut Session, p: &Value) -> R {
    let c = "path";
    only(
        c,
        p,
        &["points", "width", "type", "level", "offset", "kerb_width", "kerb_height", "kerb_material", "ground", "thickness", "material"],
    )?;
    let (pts, closed) = path_of(c, p)?;
    let width = within(c, p, "width", 1500.0, 100.0, 50_000.0)?;
    let (kerb, up) = (within(c, p, "kerb_width", 0.0, 0.0, 1000.0)?, within(c, p, "kerb_height", 100.0, 0.0, 1000.0)?);
    let ground = flag(c, p, "ground")?;
    if !ground && (!absent(p.get("thickness")) || !absent(p.get("material"))) {
        return Err(bad(c, "`thickness` and `material` are those of a path over the `ground`: another's are its floor `type`'s"));
    }
    if ground {
        return over_ground(s, c, p, &pts, closed, [width, kerb, up]);
    }
    let (right, left) = (beside(&pts, closed, width / 2.0), beside(&pts, closed, -width / 2.0));
    let mut q = json!({});
    if closed {
        let (outer, inner) = if geom::area(&right).abs() > geom::area(&left).abs() { (right, left) } else { (left, right) };
        q["boundary"] = json!(outer.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>());
        q["openings"] = json!([inner.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>()]);
    } else {
        q["boundary"] = json!(right.iter().chain(left.iter().rev()).map(|p| [p.0, p.1]).collect::<Vec<_>>());
    }
    for k in ["type", "level", "offset"] {
        if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
            q[k] = v.clone();
        }
    }
    let mut made = floor(s, &q).map_err(|e| format!("{e} (a path's sides cross where it turns tighter than it is wide)"))?;
    let id = made["id"].as_u64().ok_or_else(|| bad(c, "no floor was made"))?;
    if kerb > 0.0 {
        let Some(Element::Floor(f)) = s.model.elements.get(id) else { return Err(bad(c, "no floor was made")) };
        // Along its sides, not over its ends; round the outside of one that closes.
        let sides = pts.len() - 1;
        let edges: Vec<usize> =
            if closed || f.boundary.len() != pts.len() * 2 { Vec::new() } else { (0..sides).chain(pts.len()..pts.len() + sides).collect() };
        let ring = json!([[0, -200.0], [kerb, -200.0], [kerb, up], [0, up]]);
        let mut k = json!({"ids": [id], "edges": edges, "profile": ring});
        if let Some(m) = p.get("kerb_material").filter(|v| !v.is_null()) {
            k["material"] = m.clone();
        }
        made["kerb"] = json!(ids_in(&modelling::slab_edge(s, &k)?));
    }
    Ok(made)
}

/// A path that lies on the ground and follows it, and its kerbs: a region of the toposolid for each.
fn over_ground(s: &mut Session, c: &str, p: &Value, pts: &[P2], closed: bool, [width, kerb, up]: [f64; 3]) -> R {
    if closed {
        return Err(bad(c, "a path over the ground doesn't close: draw it in two"));
    }
    if ["type", "level", "offset"].iter().any(|k| !absent(p.get(*k))) {
        return Err(bad(c, "a path over the ground lies on it: it has `thickness` and `material`, not a type, a level or an offset"));
    }
    let t = within(c, p, "thickness", 80.0, 0.5, 5000.0)?;
    let m = &s.model;
    let (material, edging) =
        (modelling::made_material(c, m, p)?, modelling::made_material(c, m, &json!({"material": p.get("kerb_material")}))?);
    let first = pts.first().copied().unwrap_or_default();
    let solids = crate::view3d::solids(m);
    let id = solids
        .iter()
        .find(|x| matches!(m.elements.get(x.owner()), Some(Element::Toposolid(_))) && x.over(first))
        .map(|x| x.owner())
        .ok_or_else(|| bad(c, "there is no toposolid under its first point"))?;
    let (path, edge) = (m.language.word("Path").to_string(), m.language.word("Kerb").to_string());
    let strip = |a: f64, b: f64| -> Vec<P2> { beside(pts, false, a).into_iter().chain(beside(pts, false, b).into_iter().rev()).collect() };
    let half = width / 2.0;
    let mut made = vec![super::shaping::on_top(s, c, id, &strip(half, -half), path, t, material)?];
    if kerb > 0.0 {
        for ring in [strip(half + kerb, half), strip(-half, -half - kerb)] {
            made.push(super::shaping::on_top(s, c, id, &ring, edge.clone(), hundredth(t + up).max(0.5), edging.clone())?);
        }
    }
    Ok(json!({"ids": made}))
}

/// Components `ids` stood on the toposolid under each, `offset` mm over it: those moved, and those with none under them.
fn drop_on(s: &mut Session, ids: &[Id], offset: f64) -> Result<(Vec<Id>, Vec<Id>), String> {
    let m = &s.model;
    let ground: Vec<_> =
        crate::view3d::solids(m).into_iter().filter(|x| matches!(m.elements.get(x.owner()), Some(Element::Toposolid(_)))).collect();
    let (mut to, mut off) = (Vec::new(), Vec::new());
    for id in ids {
        let Some(Element::Component(c)) = m.elements.get(*id) else { continue };
        match ground.iter().filter(|g| g.over(c.at)).map(|g| g.z_at(c.at).1).max_by(f64::total_cmp) {
            Some(z) => to.push((*id, hundredth(z + offset - m.elevation(c.level)))),
            None => off.push(*id),
        }
    }
    for (id, offset) in &to {
        modify(s, &json!({"id": id, "offset": offset}))?;
    }
    Ok((to.into_iter().map(|t| t.0).collect(), off))
}

pub(super) fn drop_to_ground(s: &mut Session, p: &Value) -> R {
    let c = "drop_to_ground";
    only(c, p, &["ids", "id", "offset"])?;
    let ids = ids_param(c, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(c, "give the components to stand on the ground: `ids`"));
    }
    for id in &ids {
        match s.model.elements.get(*id) {
            Some(Element::Component(k)) if k.made.is_none() => {}
            Some(e) => return Err(bad(c, format!("{id} is a {} that doesn't stand by itself: give components", e.category()))),
            None => return Err(bad(c, format!("no element {id}"))),
        }
    }
    let (moved, off) = drop_on(s, &ids, within(c, p, "offset", 0.0, -100_000.0, 100_000.0)?)?;
    if moved.is_empty() {
        return Err(bad(c, "there is no toposolid under them"));
    }
    Ok(json!({"ids": moved, "off_the_ground": off}))
}

pub(super) fn place_along(s: &mut Session, p: &Value) -> R {
    let c = "place_along";
    only(c, p, &["family", "type", "points", "spacing", "count", "side", "angle", "level", "offset", "ground", "group"])?;
    let mut family = string(c, p, "family")?.ok_or_else(|| bad(c, "`family` is required"))?;
    let mut type_name = string(c, p, "type")?;
    // `Family: Type` in one, as a list of types names them.
    if type_name.is_none()
        && !s.model.families.contains_key(&family)
        && let Some((f, t)) = family.split_once(": ").map(|(f, t)| (f.to_string(), t.to_string()))
    {
        (family, type_name) = (f, Some(t));
    }
    let (pts, closed) = path_of(c, p)?;
    let side = within(c, p, "side", 0.0, -100_000.0, 100_000.0)?;
    let turn = angle_param(c, p, "angle")?.unwrap_or(0.0);
    let pts = if side == 0.0 { pts } else { beside(&pts, closed, side) };
    let ring: Vec<P2> = pts.iter().copied().chain(closed.then(|| pts.first().copied()).flatten()).collect();
    let long: f64 = ring.windows(2).map(|w| w[0].dist(w[1])).sum();
    let gaps = if absent(p.get("count")) {
        // Evenly, at most so far apart: one at each end.
        (long / within(c, p, "spacing", 3000.0, 50.0, 1_000_000.0)? - 1e-6).ceil().clamp(1.0, 1e6) as usize
    } else {
        count(c, p, "count", 2, 2, MOST)? - usize::from(!closed)
    };
    let n = gaps + usize::from(!closed);
    if n > MOST {
        return Err(bad(c, format!("{n} are more than {MOST}: space them further apart")));
    }
    let mut made = Vec::new();
    for i in 0..n {
        let mut left = long * i as f64 / gaps as f64;
        // The step it is on: the last whose start it reaches.
        let mut at = None;
        for w in ring.windows(2) {
            let l = w[0].dist(w[1]);
            let u = (w[1] - w[0]).unit();
            at = Some((w[0] + u * left.min(l), u));
            if left <= l + 1e-6 {
                break;
            }
            left -= l;
        }
        let Some((at, u)) = at else { continue };
        let mut q = json!({"family": family, "at": [hundredth(at.0), hundredth(at.1)], "angle": crate::model::normalize_angle(u.1.atan2(u.0).to_degrees() + turn)});
        if let Some(t) = &type_name {
            q["type"] = json!(t);
        }
        for k in ["offset", "level"] {
            if let Some(x) = p.get(k).filter(|v| !v.is_null()) {
                q[k] = x.clone();
            }
        }
        made.extend(work_plane::component(s, &q)?["id"].as_u64());
    }
    let ground = if flag(c, p, "ground")? { Some(drop_on(s, &made, num(c, p, "offset")?.unwrap_or(0.0))?) } else { None };
    let mut out = grouped(s, c, p, made)?;
    if let Some((_, off)) = ground.filter(|g| !g.1.is_empty()) {
        out["off_the_ground"] = json!(off);
    }
    out["spacing"] = json!(hundredth(long / gaps as f64));
    Ok(out)
}

/// The walls `ids` names; an error for what isn't one.
pub(super) fn walls_in(c: &str, m: &Model, p: &Value) -> Result<Vec<Id>, String> {
    let ids = ids_param(c, m, p)?;
    match ids.iter().find(|id| m.wall(**id).is_none()) {
        Some(id) => Err(bad(c, format!("{id} isn't a wall"))),
        None if ids.is_empty() => Err(bad(c, "give the walls: `ids`")),
        None => Ok(ids),
    }
}

pub(super) fn sunshade(s: &mut Session, p: &Value) -> R {
    let c = "sunshade";
    only(c, p, &["ids", "id", "kind", "spacing", "width", "depth", "out", "from", "to", "material", "group"])?;
    let ids = walls_in(c, &s.model, p)?;
    let upright = choice(c, p, "kind", &["fins", "louvres"], "fins")? == "fins";
    let spacing = within(c, p, "spacing", if upright { 600.0 } else { 300.0 }, 50.0, 20_000.0)?;
    let (width, depth) = (within(c, p, "width", 50.0, 1.0, 2000.0)?, within(c, p, "depth", 300.0, 10.0, 5000.0)?);
    let out = within(c, p, "out", 0.0, 0.0, 5000.0)?;
    let low = within(c, p, "from", 0.0, 0.0, 100_000.0)?;
    let high = if absent(p.get("to")) { None } else { Some(within(c, p, "to", 0.0, 0.0, 100_000.0)?) };
    load(s, "facade")?;
    let material = string(c, p, "material")?.unwrap_or_else(|| s.model.language.word("Painted Steel").to_string());
    // Each wall's height for them: from `from` over its base up to `to`, or its top.
    let tall = |m: &Model, id: Id| -> Result<f64, String> {
        let h = m.wall(id).map_or(0.0, |w| m.own_top(w) - m.own_base(w));
        let t = high.unwrap_or(h).min(h) - low;
        if t < width { Err(bad(c, format!("wall {id} is {h:.0} mm high: nothing of it is left between `from` and `to`"))) } else { Ok(t) }
    };
    let mut made = Vec::new();
    if !upright {
        let least = ids.iter().map(|id| tall(&s.model, *id)).collect::<Result<Vec<_>, _>>()?.into_iter().fold(f64::INFINITY, f64::min);
        let rows = ((least - width) / spacing + 1e-6).floor() as usize + 1;
        if rows > 500 {
            return Err(bad(c, format!("{rows} rows are more than 500: space them further apart")));
        }
        let ring = json!([[out, 0], [out + depth, 0], [out + depth, width], [out, width]]);
        for i in 0..rows {
            let q = json!({"ids": ids, "profile": ring, "height": hundredth(low + spacing * i as f64), "material": material});
            made.extend(ids_in(&modelling::wall_sweep(s, &q)?));
        }
        // They follow their walls, which a group without the walls can't hold: `group` is the fins'.
        return Ok(json!({"ids": made}));
    }
    let family = crate::outdoor::fin(s.model.language);
    for id in ids {
        let height = hundredth(tall(&s.model, id)?);
        let name = format!("{width} x {depth} x {height}");
        let word = |w: &str| s.model.language.word(w).to_string();
        let sizes = json!({word("Width"): width, word("Depth"): depth, word("Height"): height, word("Material"): material});
        let has = s
            .model
            .families
            .get(&family)
            .and_then(|f| f.types.get(&name))
            .is_some_and(|t| serde_json::to_value(t).is_ok_and(|t| t == sizes));
        let name = if has || s.model.families.get(&family).is_none_or(|f| !f.types.contains_key(&name)) {
            name
        } else {
            format!("{name} {material}")
        };
        if s.model.families.get(&family).is_none_or(|f| !f.types.contains_key(&name)) {
            super::family(s, &json!({"name": family, "types": {name.as_str(): sizes}}))?;
        }
        let Some(w) = s.model.wall(id) else { continue };
        let (level, base) = (w.level, s.model.own_base(w) + low);
        let up = hundredth(base - s.model.elevation(level));
        // The face from end to end: what it passes, a window say, a fin stands before.
        let lines = crate::made::wall_lines(&s.model, id, true, base, (-1e9, -1e8));
        for line in lines {
            let pts: Vec<P2> = line.iter().map(|q| P2(q[0], q[1])).collect();
            let long: f64 = pts.windows(2).map(|w| w[0].dist(w[1])).sum();
            if long < width {
                continue;
            }
            // Its right is out, and a fin goes out along its own -y.
            let q = json!({"family": family, "type": name, "points": pts.iter().map(|q| [q.0, q.1]).collect::<Vec<_>>(), "spacing": spacing,
                "side": out, "level": s.model.elements.id(level), "offset": up});
            made.extend(ids_in(&place_along(s, &q)?));
            if made.len() > MOST {
                return Err(bad(c, format!("that is more than {MOST} fins: space them further apart")));
            }
        }
    }
    grouped(s, c, p, made)
}

pub(super) fn coping(s: &mut Session, p: &Value) -> R {
    let c = "coping";
    only(c, p, &["ids", "id", "overhang", "thickness", "material"])?;
    let ids = walls_in(c, &s.model, p)?;
    let (over, t) = (within(c, p, "overhang", 40.0, 0.0, 1000.0)?, within(c, p, "thickness", 60.0, 1.0, 1000.0)?);
    // A coping for the walls of each thickness: its profile spans one.
    let mut by: Vec<(f64, Vec<Id>)> = Vec::new();
    for id in ids {
        let thick = s.model.wall(id).map_or(0.0, |w| s.model.thickness(w));
        match by.iter_mut().find(|(k, _)| (k - thick).abs() < 0.01) {
            Some((_, list)) => list.push(id),
            None => by.push((thick, vec![id])),
        }
    }
    let mut made = Vec::new();
    for (thick, ids) in by {
        let ring = json!([[-thick - over, 0], [over, 0], [over, t], [-thick - over, t]]);
        let mut q = json!({"ids": ids, "profile": ring, "from_top": true});
        if let Some(m) = p.get("material").filter(|v| !v.is_null()) {
            q["material"] = m.clone();
        }
        made.extend(ids_in(&modelling::wall_sweep(s, &q)?));
    }
    Ok(json!({"ids": made}))
}

pub(super) fn window_wall_ratio(s: &mut Session, p: &Value) -> R {
    let c = "window_wall_ratio";
    only(c, p, &["ids", "id"])?;
    let m = &s.model;
    let ids = walls_in(c, m, p)?;
    // North, east, south, west: the wall's face, and what of it is glass, m².
    let mut sides = [(0.0, 0.0); 4];
    for id in &ids {
        let Some(w) = m.wall(*id) else { continue };
        let axis = Axis::of(w);
        let gross = axis.length() * (m.own_top(w) - m.own_base(w)).max(0.0) / 1e6;
        let glass = if crate::curtain::pattern(m, w).is_some() {
            gross
        } else {
            let of = |e: &Element| match e {
                Element::Window(o) if m.same(o.host, *id) => m.opening_dims(e).map_or(0.0, |t| t.width * t.height / 1e6),
                _ => 0.0,
            };
            m.elements.values().map(of).sum::<f64>().min(gross)
        };
        // Which way its exterior looks: out from the middle of its axis to its outer face.
        let middle = axis.length() / 2.0;
        let (a, b) = (axis.at(middle, walls::faces(m, w).1), axis.at(middle, walls::faces(m, w).0));
        let out = b - a;
        let bearing = out.0.atan2(out.1).to_degrees().rem_euclid(360.0);
        let side = ((bearing + 45.0) / 90.0).floor() as usize % 4;
        if let Some(t) = sides.get_mut(side) {
            t.0 += gross;
            t.1 += glass;
        }
    }
    let share = |(wall, glass): (f64, f64)| if wall > 0.0 { hundredth(glass / wall * 100.0) } else { 0.0 };
    let row = |t: (f64, f64)| json!({"wall_m2": hundredth(t.0), "glass_m2": hundredth(t.1), "percent": share(t)});
    let all = sides.iter().fold((0.0, 0.0), |a, t| (a.0 + t.0, a.1 + t.1));
    let [north, east, south, west] = sides;
    Ok(json!({"percent": share(all), "wall_m2": hundredth(all.0), "glass_m2": hundredth(all.1), "walls": ids.len(),
        "north": row(north), "east": row(east), "south": row(south), "west": row(west)}))
}

/// A schedule of the plants: by botanical and common name, height and spread, and how many of each.
pub(super) fn plant_schedule(s: &mut Session, p: &Value) -> R {
    let language = s.model.language;
    let w = |x: &str| language.word(x).to_string();
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("template");
    }
    // The fields the families give are theirs in the project's language: they are there once a plant is.
    load(s, "landscape")?;
    let names: Vec<String> = schedule::fields(&s.model, "component").into_iter().map(|(n, _)| n).collect();
    let wanted = [w("Botanical Name"), w("Common Name"), "Family".into(), "Type".into(), w("Height"), w("Crown Spread"), "Count".into()];
    let fields: Vec<&String> = wanted.iter().filter(|n| names.contains(n)).collect();
    for (key, value) in [
        ("name", json!(w("Plant Schedule"))),
        ("category", json!("component")),
        ("fields", json!(fields)),
        ("filters", json!([{"field": "Family Category", "op": "equals", "value": "planting"}])),
        ("sort", json!(["Family", "Type"])),
        ("grouped", json!(true)),
    ] {
        if absent(q.get(key)) {
            q[key] = value;
        }
    }
    schedule(s, &q)
}

/// The most points a survey may give, and how many of them the ground keeps.
const SURVEY: usize = 2_000_000;
const KEPT: usize = 1500;

pub(super) fn survey_terrain(s: &mut Session, p: &Value) -> R {
    let c = "survey_terrain";
    only(c, p, &["path", "points", "units", "order", "origin", "level", "interval", "type", "name"])?;
    let mut read = if absent(p.get("path")) {
        if absent(p.get("points")) {
            return Err(bad(c, "give the survey's file, `path`, or its `points`"));
        }
        points3(c, p, "points")?
    } else {
        let path = string(c, p, "path")?.unwrap_or_default();
        let text = read_text_file(s, c, &path)?;
        let k = match choice(c, p, "units", &["m", "mm", "ft"], "m")? {
            "mm" => 1.0,
            "ft" => 304.8,
            _ => 1000.0,
        };
        let north_first = choice(c, p, "order", &["xyz", "yxz"], "xyz")? == "yxz";
        let origin = match p.get("origin") {
            v if absent(v) => None,
            // Not a point of the project: a survey's coordinates may be hundreds of kilometres out.
            Some(v) => Some(serde_json::from_value::<[f64; 2]>(v.clone()).map_err(|_| bad(c, "`origin` is [x, y] in the file's units"))?),
            None => None,
        };
        let mut pts: Vec<[f64; 3]> = Vec::new();
        for line in text.lines() {
            let words: Vec<&str> = line
                .split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';'))
                .map(|w| w.trim_matches('"'))
                .filter(|w| !w.is_empty())
                .collect();
            let numbers: Vec<Option<f64>> = words.iter().map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite())).collect();
            // Its first three numbers one after the other; past the point's own number, a whole one with three more after it.
            let numbered = numbers.len() > 3
                && numbers.iter().take(4).all(Option::is_some)
                && words.first().is_some_and(|w| w.chars().all(|ch| ch.is_ascii_digit()));
            let from = usize::from(numbered);
            let Some(at) = numbers.get(from..).and_then(|n| n.windows(3).find_map(|t| Some([t[0]?, t[1]?, t[2]?]))) else { continue };
            if pts.len() == SURVEY {
                return Err(bad(c, format!("the file has more than {SURVEY} points: bring it in as a point cloud, or thin it first")));
            }
            pts.push(if north_first { [at[1], at[0], at[2]] } else { at });
        }
        if pts.len() < 3 {
            return Err(bad(c, format!("{path} has {} points: three numbers a line, easting, northing and height, are one", pts.len())));
        }
        let least = pts.iter().fold([f64::INFINITY; 2], |a, q| [a[0].min(q[0]), a[1].min(q[1])]);
        let far = pts.iter().any(|q| q[0].abs() * k > 1e7 || q[1].abs() * k > 1e7);
        let zero = origin.or(far.then(|| least.map(f64::floor)));
        let [x0, y0] = zero.unwrap_or([0.0; 2]);
        let moved: Vec<[f64; 3]> = pts.iter().map(|q| [(q[0] - x0) * k, (q[1] - y0) * k, q[2] * k]).collect();
        if moved.iter().flatten().any(|v| v.abs() > crate::model::MAX_COORD) {
            return Err(bad(c, "its points are too far from the project's zero: give the `origin`, or check the `units`"));
        }
        let made = survey(s, c, p, moved)?;
        let mut made = made;
        if zero.is_some() {
            made["origin"] = json!([x0, y0]);
        }
        return Ok(made);
    };
    read.truncate(SURVEY);
    survey(s, c, p, read)
}

/// A toposolid through `pts`, mm in the project, the hull round them its boundary.
fn survey(s: &mut Session, c: &str, p: &Value, mut pts: Vec<[f64; 3]>) -> R {
    let read = pts.len();
    pts.iter_mut().for_each(|q| *q = q.map(hundredth));
    let ring = geom::hull(pts.iter().map(|q| P2(q[0], q[1])).collect());
    if ring.len() < 3 || geom::area(&ring).abs() < 1.0 {
        return Err(bad(c, "the points stand on one line: there is no ground between them"));
    }
    let (lo, hi) = pts.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(a, b), q| {
        ([a[0].min(q[0]), a[1].min(q[1])], [b[0].max(q[0]), b[1].max(q[1])])
    });
    // One a square, the corners of its outline first: as fine a grid as keeps few enough. Two on one spot are one.
    let corner = |q: &[f64; 3]| ring.iter().any(|r| r.dist(P2(q[0], q[1])) < 0.02);
    let mut side = if read > KEPT { ((hi[0] - lo[0]) * (hi[1] - lo[1]) / KEPT as f64).sqrt().max(1.0) } else { 1.0 };
    let edges: Vec<[f64; 3]> = pts.iter().filter(|q| corner(q)).copied().collect();
    let kept = loop {
        let mut seen: BTreeSet<(i64, i64)> = BTreeSet::new();
        let kept: Vec<[f64; 3]> = edges
            .iter()
            .chain(&pts)
            .filter(|q| seen.insert((((q[0] - lo[0]) / side).floor() as i64, ((q[1] - lo[1]) / side).floor() as i64)))
            .copied()
            .collect();
        if kept.len() <= KEPT || side > 1e7 {
            break kept;
        }
        side *= 1.2;
    };
    let level = level_param(c, &s.model, p, "level")?;
    // Its flat top is its lowest point, so no height of it hangs under its own top.
    let low = kept.iter().fold(f64::INFINITY, |a, q| a.min(q[2]));
    let high = kept.iter().fold(f64::NEG_INFINITY, |a, q| a.max(q[2]));
    let mut q = json!({"boundary": ring.iter().map(|q| [q.0, q.1]).collect::<Vec<_>>(), "points": kept, "level": level, "offset": hundredth(low - s.model.elevation(level))});
    for k in ["interval", "type", "name"] {
        if let Some(v) = p.get(k).filter(|v| !v.is_null()) {
            q[k] = v.clone();
        }
    }
    let made = toposolid(s, &q)?;
    Ok(json!({"id": made["id"], "name": made["name"], "points": kept.len(), "read": read, "low": low, "high": high,
        "area_m2": made["area_m2"], "volume_m3": made["volume_m3"]}))
}
