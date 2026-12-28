//! A pipe's, a duct's, a conduit's and a cable tray's instance properties as Revit's palette has them: its size (a width and
//! a height, or a diameter), its slope and its top, middle and bottom elevations over its reference level. They are worked
//! out of the run's ends and its type, and `modify` takes them back: a size puts the run on a type of that size (one the
//! project has, else one made after its own), a height moves its ends, a slope its end.

use serde_json::{Map, Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Id, Model, RunType};

/// The run categories that have a section of their own and these properties.
pub fn sectioned(category: &str) -> bool {
    matches!(category, "pipe" | "duct" | "conduit" | "cabletray")
}

/// What sets a size.
pub const SIZE_KEYS: [&str; 3] = ["width", "height", "diameter"];

/// What sets the heights of the ends.
pub const HEIGHT_KEYS: [&str; 6] =
    ["slope", "top_elevation", "middle_elevation", "bottom_elevation", "start_middle_elevation", "end_middle_elevation"];

/// Whether `key` is one of these properties.
pub fn is_key(key: &str) -> bool {
    SIZE_KEYS.contains(&key) || HEIGHT_KEYS.contains(&key)
}

fn hundredth(x: f64) -> f64 {
    (x * 100.0).round() / 100.0 + 0.0
}

/// Run `e`'s centre heights over its reference level at its start and its end, and half its section's depth, upright.
fn centres(m: &Model, e: &Element) -> Option<(f64, f64, f64)> {
    let r = e.run()?;
    let g = m.run_geom(e)?;
    let base = m.elevation(r.level);
    Some((g.a[2] - base, g.b[2] - base, g.half()))
}

/// Its size as its palette says it: `Ø150`, `600 x 300`.
pub fn size_label(t: &RunType) -> String {
    if t.round { format!("Ø{}", hundredth(t.width)) } else { format!("{} x {}", hundredth(t.width), hundredth(t.depth)) }
}

/// The properties of run `e` for its JSON, when it has a section of its own.
pub fn extras(m: &Model, e: &Element, extra: &mut Map<String, Value>) {
    if !sectioned(e.category()) {
        return;
    }
    let (Some(t), Some(g), Some((z0, z1, half))) = (m.run_type(e), m.run_geom(e), centres(m, e)) else { return };
    extra.insert("size".into(), json!(size_label(t)));
    if t.round {
        extra.insert("diameter".into(), json!(t.width));
    } else {
        extra.insert("height".into(), json!(t.depth));
    }
    let mid = (z0 + z1) / 2.0;
    extra.insert("start_middle_elevation".into(), json!(hundredth(z0)));
    extra.insert("end_middle_elevation".into(), json!(hundredth(z1)));
    extra.insert("middle_elevation".into(), json!(hundredth(mid)));
    extra.insert("top_elevation".into(), json!(hundredth(mid + half)));
    extra.insert("bottom_elevation".into(), json!(hundredth(mid - half)));
    let run = g.plan_length();
    // Upright, its turn about its line.
    if run <= crate::model::TOL && !t.round {
        extra.insert("angle".into(), json!(e.run().map_or(0.0, |r| r.angle)));
    }
    if run > crate::model::TOL {
        extra.insert("slope".into(), json!((z1 - z0) / run * 100.0));
    }
}

fn number(c: &str, fields: &Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match fields.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(Some).ok_or_else(|| format!("{c}: `{key}` is a number, not {v}")),
    }
}

/// The type run `id` takes for the size `fields` give it (`width` and `height`, or `diameter`, mm), made when the project has
/// none of that size and of its type's material; none when they give no size.
pub fn sized_type(s: &mut Session, id: Id, fields: &Map<String, Value>) -> Result<Option<String>, String> {
    let c = "modify";
    if !SIZE_KEYS.iter().any(|k| fields.contains_key(*k)) {
        return Ok(None);
    }
    let m = &s.model;
    let Some(e) = m.elements.get(id) else { return Ok(None) };
    let category = e.category();
    if !sectioned(category) {
        return Ok(None);
    }
    let Some(now) = m.run_type(e).cloned() else { return Err(format!("{c}: {category} {id} has no type to size")) };
    let (diameter, width, height) = (number(c, fields, "diameter")?, number(c, fields, "width")?, number(c, fields, "height")?);
    let (round, w, d) = match (diameter, width, height) {
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
            return Err(format!("{c}: give {category} {id} a `diameter` or a `width` and a `height`, not both"));
        }
        (Some(x), None, None) => (true, x, x),
        (None, w, h) if now.round => match (w, h) {
            (Some(x), None) | (None, Some(x)) if category == "pipe" || category == "conduit" => (true, x, x),
            _ if category == "pipe" || category == "conduit" => {
                return Err(format!("{c}: {category} {id} is round: give its `diameter`"));
            }
            // A round duct given a width and a height becomes a rectangular one.
            (w, h) => (false, w.unwrap_or(now.width), h.unwrap_or(now.width)),
        },
        (None, w, h) => (false, w.unwrap_or(now.width), h.unwrap_or(now.depth)),
    };
    for (what, x) in [("width", w), ("height", d)] {
        if !(1.0..=5000.0).contains(&x) {
            return Err(format!("{c}: {category} {id}'s {what} is 1 to 5000 mm, not {x}"));
        }
    }
    if category == "cabletray" && round {
        return Err(format!("{c}: a cable tray is never round: give {id} a `width` and a `height`"));
    }
    if fits(&now, round, hundredth(w), hundredth(d)) {
        return Ok(None);
    }
    let name = m.elements.get(id).and_then(Element::run).map(|r| r.type_name.clone()).unwrap_or_default();
    Ok(Some(type_for(s, category, (&name, now), round, w, d)))
}

fn fits(t: &RunType, round: bool, w: f64, d: f64) -> bool {
    t.round == round && (t.width - w).abs() < 0.01 && (t.depth - d).abs() < 0.01 && t.profile.is_none()
}

/// The type of `category` of the size `w` by `d` (round: `w` across) and of the material of `now` (a type's name and the
/// type): `now` itself when it is that size, else one the project has, else one made after `now`, named for its size.
pub fn type_for(s: &mut Session, category: &str, (now_name, now): (&str, RunType), round: bool, w: f64, d: f64) -> String {
    let m = &s.model;
    let (w, d) = (hundredth(w), hundredth(d));
    if fits(&now, round, w, d) {
        return now_name.to_string();
    }
    let types = m.types.runs.get(category);
    let have = types.and_then(|ts| {
        ts.iter().find(|(_, t)| fits(t, round, w, d) && t.material == now.material && t.tray == now.tray).map(|(n, _)| n.clone())
    });
    if let Some(n) = have {
        return n;
    }
    let word = m.language.word(match category {
        "pipe" => "Pipe",
        "duct" => "Duct",
        "conduit" => "Conduit",
        _ => "Cable Tray",
    });
    let made = RunType { width: w, depth: d, round, clear_section: None, ..now };
    let label = match made.tray {
        Some(tray) => format!("{} {}", m.language.word(tray.kind.label()), size_label(&made)),
        None => size_label(&made),
    };
    let mut name = format!("{word} {label}");
    if !made.material.is_empty() && types.is_some_and(|ts| ts.contains_key(&name)) {
        name = format!("{word} {label} {}", made.material);
    }
    let mut k = 2;
    while types.is_some_and(|ts| ts.get(&name).is_some_and(|t| *t != made)) {
        name = format!("{word} {label} ({k})");
        k += 1;
    }
    s.model_mut().types.runs.entry(category.to_string()).or_default().insert(name.clone(), made);
    name
}

/// The connector of a component on `level` that a run of `category` drawn from `p` (in plan) joins: of its kind, within a
/// millimetre of `p`, the nearest; with where it is in the model.
pub fn connector_at(m: &Model, level: Guid, category: &str, p: P2) -> Option<([f64; 3], crate::family::ConnectorValues)> {
    let mut best: Option<(f64, [f64; 3], crate::family::ConnectorValues)> = None;
    for id in m.lookup().components_near(level, p, CONNECTOR_REACH) {
        let Some(Element::Component(c)) = m.elements.get(id) else { continue };
        for (k, at, _) in m.component_connectors(c) {
            let Some(at) = at else { continue };
            if k.kind.run_category() != Some(category) {
                continue;
            }
            let d = P2(at[0], at[1]).dist(p);
            if d <= 1.0 && best.as_ref().is_none_or(|(b, ..)| d < *b) {
                best = Some((d, at, k));
            }
        }
    }
    best.map(|(_, at, k)| (at, k))
}

/// How far from a component's insertion point its connectors are looked for, mm: past the biggest equipment's half.
const CONNECTOR_REACH: f64 = 6000.0;

/// A run of `category` drawn from `params` joined to the connectors its first and last points are on: its size and its
/// start's height the first one's (its middle on the connector), and the run's type of that size. The params changed, and
/// the last point's connector's height, for its last run's end.
pub fn connect(s: &mut Session, params: &Value, category: &str, level: Guid, pts: &[P2], type_name: &str) -> (Value, Option<f64>) {
    let m = &s.model;
    let c = category;
    let (Some(&first), Some(&last)) = (pts.first(), pts.last()) else { return (params.clone(), None) };
    let base = m.elevation(level);
    let mut p = params.clone();
    if let Some((at, k)) = connector_at(m, level, c, first) {
        let now = m.types.runs.get(c).and_then(|t| t.get(type_name)).cloned();
        if let (Some(now), Some(size)) = (now, k.size) {
            let (round, w, d) = match k.height {
                Some(h) => (false, size, h),
                None => (true, size, size),
            };
            let name = type_for(s, c, (type_name, now), round, w, d);
            p["type"] = json!(name);
            if let Some(o) = p.as_object_mut() {
                o.remove("diameter");
            }
        }
        let m = &s.model;
        let now = p.get("type").and_then(Value::as_str).unwrap_or(type_name);
        let depth = m.types.runs.get(c).and_then(|t| t.get(now)).map_or(0.0, |t| if t.round { t.width } else { t.depth });
        let line = match p.get("justify").and_then(Value::as_str).map(str::to_lowercase).as_deref() {
            Some("top") => depth / 2.0,
            Some("bottom") => -depth / 2.0,
            Some(_) => 0.0,
            None => match crate::runs::default_justify(c) {
                crate::model::Justify::Top => depth / 2.0,
                crate::model::Justify::Bottom => -depth / 2.0,
                crate::model::Justify::Centre => 0.0,
            },
        };
        p["offset"] = json!(hundredth(at[2] - base + line));
    }
    let m = &s.model;
    let end = (pts.len() >= 2).then(|| connector_at(m, level, c, last)).flatten().map(|(at, _)| at[2] - base);
    (p, end)
}

/// Run `e` with its ends at the heights `fields` give: its start's or its end's middle elevation, its slope (percent, rising
/// toward its end, its start staying), and its top, middle or bottom elevation (both ends moving together, by as much), each
/// over its reference level, mm.
pub fn heights(m: &Model, e: &mut Element, fields: &Map<String, Value>) -> Result<(), String> {
    let c = "modify";
    if !sectioned(e.category()) || !HEIGHT_KEYS.iter().any(|k| fields.contains_key(*k)) {
        return Ok(());
    }
    let (Some((mut z0, mut z1, half)), Some(g)) = (centres(m, e), m.run_geom(e)) else { return Ok(()) };
    if let Some(x) = number(c, fields, "start_middle_elevation")? {
        z0 = x;
    }
    if let Some(x) = number(c, fields, "end_middle_elevation")? {
        z1 = x;
    }
    if let Some(slope) = number(c, fields, "slope")? {
        let run = g.plan_length();
        if run <= crate::model::TOL {
            return Err(format!("{c}: an upright {} has no slope; give its ends' middle elevations", e.category()));
        }
        if slope.abs() > 1000.0 {
            return Err(format!("{c}: a slope is a percent from -1000 to 1000, not {slope}"));
        }
        z1 = z0 + slope / 100.0 * run;
    }
    let shift = match (number(c, fields, "middle_elevation")?, number(c, fields, "top_elevation")?, number(c, fields, "bottom_elevation")?)
    {
        (Some(x), None, None) => Some(x - (z0 + z1) / 2.0),
        (None, Some(x), None) => Some(x - half - (z0 + z1) / 2.0),
        (None, None, Some(x)) => Some(x + half - (z0 + z1) / 2.0),
        (None, None, None) => None,
        _ => return Err(format!("{c}: give one of `top_elevation`, `middle_elevation` and `bottom_elevation`")),
    };
    if let Some(d) = shift {
        (z0, z1) = (z0 + d, z1 + d);
    }
    for z in [z0, z1] {
        if z.abs() > crate::model::MAX_COORD {
            return Err(format!("{c}: an elevation of {z} mm is too far from the level"));
        }
    }
    set_centres(m, e, z0, z1);
    Ok(())
}

/// Run `e`'s ends put with their centres `z0` and `z1` over its level, its justification line where its justification says.
pub fn set_centres(m: &Model, e: &mut Element, z0: f64, z1: f64) {
    // The line's height off the centre depends on the slope, which the heights change: settled in two goes.
    for _ in 0..3 {
        let Some((c0, c1, _)) = centres(m, e) else { return };
        let Some(r) = e.run_mut() else { return };
        let end = r.end_offset.unwrap_or(r.offset);
        r.offset = hundredth(r.offset + (z0 - c0));
        let end = hundredth(end + (z1 - c1));
        r.end_offset = ((end - r.offset).abs() > 1e-6).then_some(end);
    }
}

/// Run `id`'s end (its start, or with `at_end` its end) put at `p`, its centre there, its other end where it is.
pub fn put_end(m: &mut Model, id: Id, at_end: bool, p: [f64; 3]) {
    let Some(mut e) = m.elements.get(id).cloned() else { return };
    let Some((z0, z1, _)) = centres(m, &e) else { return };
    let Some(level) = e.run().map(|r| r.level) else { return };
    let z = p[2] - m.elevation(level);
    if let Some(r) = e.run_mut() {
        if at_end {
            r.end = P2(p[0], p[1]);
        } else {
            r.start = P2(p[0], p[1]);
        }
    }
    let (a, b) = if at_end { (z0, z) } else { (z, z1) };
    set_centres(m, &mut e, a, b);
    m.elements.insert(id, e);
}
