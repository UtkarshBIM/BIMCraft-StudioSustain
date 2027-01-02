//! Area plans, colour plans and revisions (`crate::areas`, `crate::colours`, `crate::revisions`).

use super::*;
use crate::areas::{self, Area, AreaScheme, Measure};
use crate::colours::{self, ColourScheme, Colouring};
use crate::model::region_holds;
use crate::revisions::{self, Revision};
use crate::rooms::Rooms;

/// A scheme the project has, by name in any case; one of the starters is made where it hasn't.
fn scheme_named(c: &str, m: &mut Model, name: &str) -> Result<String, String> {
    if let Some(n) = m.area_schemes.keys().find(|n| n.eq_ignore_ascii_case(name)) {
        return Ok(n.clone());
    }
    match areas::STARTERS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)) {
        Some((n, measure, partitions)) => {
            m.area_schemes.insert((*n).to_string(), AreaScheme { measure: *measure, partitions: *partitions, description: String::new() });
            Ok((*n).to_string())
        }
        None => {
            let names: Vec<&str> = m.area_schemes.keys().map(String::as_str).chain(areas::STARTERS.iter().map(|(n, ..)| *n)).collect();
            Err(bad(c, format!("there's no area scheme `{name}`; there are {}, and `area_scheme` makes one", names.join(", "))))
        }
    }
}

pub(super) fn area_scheme(s: &mut Session, p: &Value) -> R {
    let c = "area_scheme";
    only(c, p, &["name", "measure", "partitions", "description", "rename", "delete"])?;
    let Some(name) = name_param(c, p, "name")? else {
        let schemes: Vec<Value> = s
            .model
            .area_schemes
            .iter()
            .map(|(n, a)| {
                json!({"name": n, "id": s.model.library.id(&LibKind::AreaScheme, n), "measure": a.measure, "partitions": a.partitions,
                    "description": a.description})
            })
            .collect();
        let starters: Vec<&str> = areas::STARTERS.iter().map(|(n, ..)| *n).collect();
        return Ok(json!({"schemes": schemes, "starters": starters}));
    };
    let m = s.model_mut();
    let has = m.area_schemes.contains_key(&name);
    if flag(c, p, "delete")? {
        if !has {
            return Err(bad(c, format!("there's no area scheme `{name}`")));
        }
        let used = m.elements.values().filter(|e| matches!(e, Element::Area(a) if a.scheme == name)).count();
        if used > 0 {
            return Err(bad(c, format!("`{name}` has {used} areas; delete them or give them another scheme first")));
        }
        m.area_schemes.remove(&name);
        for e in m.elements.values_mut() {
            if let Some(g) = graphics::graphics_mut(e)
                && g.area_scheme.as_deref() == Some(&*name)
            {
                g.area_scheme = None;
                g.colours = None;
            }
        }
        for t in m.view_templates.values_mut().filter(|t| t.graphics.area_scheme.as_deref() == Some(&*name)) {
            t.graphics.area_scheme = None;
            t.graphics.colours = None;
        }
        return Ok(json!({"deleted": name}));
    }
    if !has && m.area_schemes.len() >= areas::MAX_SCHEMES {
        return Err(bad(c, format!("the project holds up to {} area schemes", areas::MAX_SCHEMES)));
    }
    let mut scheme = match areas::STARTERS.iter().find(|(n, ..)| *n == name).filter(|_| !has) {
        Some((_, measure, partitions)) => AreaScheme { measure: *measure, partitions: *partitions, description: String::new() },
        None => m.area_schemes.get(&name).cloned().unwrap_or_default(),
    };
    if let Some(v) = string(c, p, "measure")? {
        scheme.measure = Measure::ALL
            .into_iter()
            .find(|k| k.name() == v)
            .ok_or_else(|| bad(c, format!("`measure` is {}, not `{v}`", Measure::ALL.map(Measure::name).join(", "))))?;
    }
    if !absent(p.get("partitions")) {
        scheme.partitions = flag(c, p, "partitions")?;
    }
    if let Some(v) = string(c, p, "description")? {
        scheme.description = v;
    }
    let name = match name_param(c, p, "rename")? {
        Some(to) if to != name => {
            if m.area_schemes.contains_key(&to) {
                return Err(bad(c, format!("there's already an area scheme `{to}`")));
            }
            m.area_schemes.remove(&name);
            rename_entry(m, &LibKind::AreaScheme, &name, &to);
            to
        }
        _ => name,
    };
    scheme.check(&name).map_err(|e| bad(c, e))?;
    m.area_schemes.insert(name.clone(), scheme.clone());
    m.sync_library();
    Ok(json!({"name": name, "id": m.library.id(&LibKind::AreaScheme, &name), "measure": scheme.measure, "partitions": scheme.partitions}))
}

/// The points that name spaces: `points`, one `at`, and those of the `rooms` given.
fn spaces(c: &str, m: &Model, p: &Value, level: Guid) -> Result<Vec<P2>, String> {
    let mut out = if absent(p.get("points")) { Vec::new() } else { points(c, p, "points")? };
    out.extend(point_opt(c, p, "at")?);
    if let Some(v) = p.get("rooms").filter(|v| !v.is_null()) {
        for id in ids_param(c, m, &json!({"ids": v}))? {
            match m.elements.get(id) {
                Some(Element::Room(r)) if m.same(r.level, level) => out.push(r.point),
                _ => return Err(bad(c, format!("{id} isn't a room on {}", level_name(m, level)))),
            }
        }
    }
    Ok(out)
}

fn told(m: &Model, id: Id) -> Value {
    let Some(Element::Area(a)) = m.elements.get(id) else { return Value::Null };
    let found = areas::regions(m, &Rooms::new(m), a);
    let mut out = json!({"id": id, "name": a.name, "number": a.number, "scheme": a.scheme,
        "area_m2": m2(found.iter().map(geom::Region::area).sum())});
    if found.is_empty() {
        out["warning"] = json!("nothing encloses it: it has no area until walls or room separation lines close round its point");
    }
    out
}

pub(super) fn area(s: &mut Session, p: &Value) -> R {
    let c = "area";
    only(c, p, &["id", "scheme", "view", "level", "at", "points", "rooms", "remove", "boundary", "sketch", "name", "number"])?;
    if let Some(id) = id_opt(c, p, "id")? {
        let id = s.model.elements.id(id).ok_or_else(|| bad(c, "there's no such element"))?;
        let Some(Element::Area(was)) = s.model.elements.get(id) else { return Err(bad(c, format!("{id} isn't an area"))) };
        let mut a = was.clone();
        let more = spaces(c, &s.model, p, a.level)?;
        let gone = if absent(p.get("remove")) { Vec::new() } else { points(c, p, "remove")? };
        if !a.boundary.is_empty() && !(more.is_empty() && gone.is_empty()) {
            return Err(bad(c, "its outline is drawn: it has no spaces to add or take away; change its `boundary`"));
        }
        a.points.extend(more);
        {
            // A point takes away the space it is in.
            let rooms = Rooms::new(&s.model);
            for q in &gone {
                let space = rooms.loop_at(a.level, RoomArea::Centre, *q);
                a.points.retain(|x| x.dist(*q) > TOL && !space.as_ref().is_some_and(|g| region_holds(g, *x)));
            }
        }
        if a.points.is_empty() {
            return Err(bad(c, "an area covers at least one space; `delete` takes it away whole"));
        }
        if let Some(ring) = outline(c, p)? {
            a.points = vec![geom::centroid(&ring)];
            a.boundary = ring;
        }
        if let Some(n) = string(c, p, "scheme")? {
            a.scheme = scheme_named(c, s.model_mut(), &n)?;
        }
        if let Some(n) = string(c, p, "name")? {
            a.name = n;
        }
        if let Some(n) = string(c, p, "number")? {
            a.number = n;
        }
        s.model_mut().elements.insert(id, Element::Area(a));
        return Ok(told(&s.model, id));
    }
    let view = if absent(p.get("view")) { None } else { Some(view_param(c, &s.model, p, false)?) };
    let level = match view.and_then(|v| s.model.plan_level(v)) {
        Some(l) => s.model.guid(l),
        None if view.is_some() => return Err(bad(c, "`view` is a plan")),
        None => level_param(c, &s.model, p, "level")?,
    };
    let shown = view.and_then(|v| graphics::graphics_of(&s.model, v)).and_then(|g| g.resolved(&s.model).area_scheme.clone());
    let scheme = match string(c, p, "scheme")?.or(shown) {
        Some(n) => n,
        None => s.model.area_schemes.keys().next().cloned().unwrap_or_else(|| areas::STARTERS[0].0.to_string()),
    };
    let scheme = scheme_named(c, s.model_mut(), &scheme)?;
    let m = &s.model;
    let boundary = outline(c, p)?;
    let points = match &boundary {
        Some(ring) => vec![geom::centroid(ring)],
        None => spaces(c, m, p, level)?,
    };
    if points.is_empty() {
        return Err(bad(c, "say what it covers: `at` (a point in a space), `points`, `rooms`, or a drawn `boundary`"));
    }
    let name = string(c, p, "name")?.unwrap_or_else(|| m.language.word(msg!("Area")).into());
    let number = match string(c, p, "number")? {
        Some(n) => n,
        None => next_number(m.elements.values().filter_map(|e| match e {
            Element::Area(a) if a.scheme == scheme => Some(a.number.as_str()),
            _ => None,
        })),
    };
    let made = Area { level, scheme, points, boundary: boundary.unwrap_or_default(), name, number, params: BTreeMap::new() };
    let id = s.model_mut().insert(Element::Area(made));
    Ok(told(&s.model, id))
}

/// A drawn outline, as points or as a sketch, if one is given.
fn outline(c: &str, p: &Value) -> Result<Option<Vec<P2>>, String> {
    let mut ring = match sketched(c, p, "", &[])? {
        Some(_) if !absent(p.get("boundary")) => return Err(bad(c, "give the outline as `sketch` or `boundary`, not both")),
        Some((r, _)) if r.holes.is_empty() => r.outer,
        Some(_) => return Err(bad(c, "the sketch has a loop inside its outline; an area is one ring: draw it without")),
        None if absent(p.get("boundary")) => return Ok(None),
        None => points(c, p, "boundary")?,
    };
    if ring.len() > 3 && ring.first() == ring.last() {
        ring.pop();
    }
    Ok(Some(ring))
}

pub(super) fn area_plan(s: &mut Session, p: &Value) -> R {
    let c = "area_plan";
    only(c, p, &["level", "scheme", "name", "areas", "colours"])?;
    let level = level_param(c, &s.model, p, "level")?;
    let scheme = string(c, p, "scheme")?.unwrap_or_else(|| areas::STARTERS[0].0.to_string());
    let scheme = scheme_named(c, s.model_mut(), &scheme)?;
    let from = choice(c, p, "areas", &["none", "rooms", "one"], "none")?;
    let m = &s.model;
    let name = match string(c, p, "name")? {
        Some(n) => n,
        None => m.free_view_name(&format!("{} {scheme}", level_name(m, level)), false),
    };
    let mut graphics = Graphics { area_scheme: Some(scheme.clone()), ..Graphics::default() };
    // The rooms' names stand where the areas' would.
    graphics.categories.insert("room".into(), Override { hidden: true, ..Override::default() });
    if flag(c, p, "colours")? {
        graphics.colours = Some(ColourScheme { by: "Name".into(), ..ColourScheme::default() });
    }
    let (view_range, held) = match m.elements.get(level) {
        Some(Element::Level(l)) => (l.view_range, l.graphics.scale),
        _ => Default::default(),
    };
    graphics.scale = held;
    let view = PlanView {
        level,
        name: name.clone(),
        primary: false,
        ceiling: false,
        view_range,
        crop: None,
        crop_visible: true,
        graphics,
        parent: None,
        section_box: false,
        underlay: None,
        scope_box: None,
    };
    let taken: Vec<P2> = areas::on_level(m, level, &scheme).iter().flat_map(|(_, a)| a.points.clone()).collect();
    let found: Vec<(P2, String, String)> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Room(r) if m.same(r.level, level) && from != "none" => Some((r.point, r.name.clone(), r.number.clone())),
            _ => None,
        })
        .filter(|(at, ..)| !taken.iter().any(|t| t.dist(*at) <= TOL))
        .collect();
    let id = s.model_mut().insert(Element::PlanView(view));
    let mut made = Vec::new();
    let mut add = |s: &mut Session, points: Vec<P2>, name: String, number: String| {
        let a = Area { level, scheme: scheme.clone(), points, boundary: Vec::new(), name, number, params: BTreeMap::new() };
        made.push(s.model_mut().insert(Element::Area(a)));
    };
    match from {
        "rooms" => found.into_iter().for_each(|(at, name, number)| add(s, vec![at], name, number)),
        "one" if !found.is_empty() => add(s, found.into_iter().map(|f| f.0).take(areas::MAX_SPACES).collect(), scheme.clone(), "1".into()),
        _ => {}
    }
    Ok(json!({"id": id, "name": name, "scheme": scheme, "areas": made}))
}

/// A colour as `[r, g, b]` or `#rrggbb`.
fn colour_of(c: &str, v: &Value) -> Result<[u8; 3], String> {
    let wrong = || bad(c, format!("a colour is [r, g, b], 0 to 255, or \"#rrggbb\", not {v}"));
    match v {
        Value::String(h) => {
            let h = h.trim().trim_start_matches('#');
            let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6).ok_or_else(wrong)?;
            Ok([(n >> 16) as u8, (n >> 8) as u8, n as u8])
        }
        v => serde_json::from_value(v.clone()).map_err(|_| wrong()),
    }
}

/// What `colours` of `p` asks of a view's colour scheme: null takes it off.
pub(super) fn colours_param(c: &str, v: &Value, was: Option<&ColourScheme>) -> Result<Option<ColourScheme>, String> {
    let Value::Object(o) = v else {
        return match v {
            Value::Null => Ok(None),
            v => Err(bad(c, format!("`colours` is {{by, colours?, bands?}} or null, not {v}"))),
        };
    };
    if let Some(k) = o.keys().find(|k| !["by", "colours", "bands"].contains(&k.as_str())) {
        return Err(bad(c, format!("`colours` has no `{k}`: it is {{by, colours?, bands?}}")));
    }
    let mut now = was.cloned().unwrap_or_else(|| ColourScheme { by: "Name".into(), ..ColourScheme::default() });
    if let Some(by) = string(c, v, "by")?
        && by != now.by
    {
        now = ColourScheme { by, ..ColourScheme::default() };
    }
    if let Some(b) = o.get("bands") {
        now.bands = match b {
            Value::Null => Vec::new(),
            b => serde_json::from_value(b.clone()).map_err(|_| bad(c, format!("`bands` is a list of numbers, rising, not {b}")))?,
        };
    }
    match o.get("colours") {
        None => {}
        Some(Value::Null) => now.colours.clear(),
        Some(Value::Object(each)) if each.len() <= colours::MAX_COLOURS => {
            for (value, colour) in each {
                if colour.is_null() {
                    now.colours.remove(value);
                } else {
                    now.colours.insert(value.clone(), colour_of(c, colour)?);
                }
            }
        }
        Some(x) => return Err(bad(c, format!("`colours` is {{value: colour}}, a null colour back to its own, not {x}"))),
    }
    Ok(Some(now))
}

pub(super) fn colour_plan(s: &mut Session, p: &Value) -> R {
    let c = "colour_plan";
    only(c, p, &["view", "by", "colours", "bands", "off"])?;
    let view = view_param(c, &s.model, p, false)?;
    if s.model.plan_level(view).is_none() {
        return Err(bad(c, format!("{} isn't a plan", view_title(&s.model, view))));
    }
    let off = flag(c, p, "off")?;
    let asked: Map<String, Value> = ["by", "colours", "bands"]
        .into_iter()
        .filter_map(|k| Some((k.to_string(), p.get(k).filter(|v| k != "by" || !v.is_null())?.clone())))
        .collect();
    if off || !asked.is_empty() {
        own_to_set(c, &s.model, view, Group::Categories, "colours")?;
        not_dependent(c, &s.model, view, "graphics")?;
        let was = graphics::graphics_of(&s.model, view).and_then(|g| g.colours.clone());
        let now = if off { None } else { colours_param(c, &Value::Object(asked), was.as_ref())? };
        change_graphics(s, view, |g| g.colours = now.clone());
    }
    let m = &s.model;
    let held = Colouring::of(m, view);
    if let Some(k) = &held {
        k.scheme().check(m, k.category()).map_err(|e| bad(c, e))?;
    }
    let legend: Vec<Value> =
        colours::legend(m, m.guid(view)).into_iter().map(|(v, colour)| json!({"value": v, "colour": colour})).collect();
    Ok(json!({"view": view, "of": held.as_ref().map(Colouring::category), "by": held.as_ref().map(|k| k.scheme().by.clone()),
        "bands": held.as_ref().map(|k| k.scheme().bands.clone()), "legend": legend}))
}

/// A live table of `kind`: a colour plan's legend, or a sheet's revisions.
fn live(s: &mut Session, c: &str, p: &Value, kind: TableKind, source: Option<Guid>, title: &str) -> R {
    let m = &s.model;
    let edited = table_edit(c, m, p)?;
    if edited.as_ref().is_some_and(|t| t.kind != kind) {
        return Err(bad(c, format!("that table is no {}", kind.name())));
    }
    let edit_id = match p.get("id") {
        Some(v) if edited.is_some() => Some(element_id(c, m, v)?),
        _ => None,
    };
    let new = edited.is_none();
    let mut t = match edited {
        Some(t) => t,
        None => TableAnnotation {
            view: table_view(c, m, p)?,
            at: point_req(c, p, "at")?,
            kind,
            title: m.language.word(title).to_string(),
            ..TableAnnotation::default()
        },
    };
    table_apply(c, p, &mut t)?;
    if source.is_some() || new {
        t.source = source.filter(|g| *g != t.view);
    }
    crate::table::check(m, &t).map_err(|e| bad(c, e))?;
    let (w, h) = crate::table::size(m, &t);
    let rows = crate::table::shown(m, &t).rows;
    let id = match edit_id {
        Some(id) => {
            s.model_mut().elements.insert(id, Element::Table(t));
            id
        }
        None => s.model_mut().insert(Element::Table(t)),
    };
    Ok(json!({"id": id, "kind": kind.category(), "size": [w, h], "rows": rows}))
}

pub(super) fn colour_legend(s: &mut Session, p: &Value) -> R {
    let c = "colour_legend";
    only(c, p, &["id", "sheet", "view", "at", "of", "title", "width", "style"])?;
    let m = &s.model;
    let of = match p.get("of") {
        v if absent(v) => None,
        Some(v) => Some(m.guid(view_param(c, m, &json!({"view": v}), false)?)),
        None => None,
    };
    if of.is_none() && absent(p.get("id")) && !absent(p.get("sheet")) {
        return Err(bad(c, "on a sheet, `of` says which plan's colours it lists"));
    }
    live(s, c, p, TableKind::Colours, of, msg!("Colour Legend"))
}

pub(super) fn revision_table(s: &mut Session, p: &Value) -> R {
    let c = "revision_table";
    only(c, p, &["id", "sheet", "at", "title", "width", "style"])?;
    if absent(p.get("id")) && absent(p.get("sheet")) {
        return Err(bad(c, "`sheet`, the sheet whose revisions it lists, is required"));
    }
    live(s, c, p, TableKind::Revisions, None, msg!("Revisions"))
}

fn revision_told(m: &Model, number: &str, r: &Revision) -> Value {
    let clouds: Vec<Id> = revisions::clouds(m).filter(|(_, l)| l.revision.as_deref() == Some(number)).map(|(id, _)| id).collect();
    let mut out = serde_json::to_value(r).unwrap_or_default();
    out["number"] = json!(number);
    out["id"] = json!(m.library.id(&LibKind::Revision, number));
    out["issued"] = json!(r.issued);
    out["clouds"] = json!(clouds);
    out
}

pub(super) fn revision(s: &mut Session, p: &Value) -> R {
    let c = "revision";
    only(
        c,
        p,
        &["number", "add", "date", "description", "issued", "issued_to", "issued_by", "rename", "before", "delete", "sheet", "on_sheet"],
    )?;
    let add = flag(c, p, "add")?;
    let number = name_param(c, p, "number")?;
    let says = ["date", "description", "issued", "issued_to", "issued_by"].iter().any(|k| !absent(p.get(k)));
    let number = match number {
        Some(n) => n,
        None if add || says => {
            let list = revisions::list(&s.model);
            let mut n = revisions::after(list.last().map(|(n, _)| *n));
            while s.model.revisions.contains_key(&n) {
                n = revisions::after(Some(&n));
            }
            n
        }
        None => {
            let m = &s.model;
            let list: Vec<Value> = match p.get("sheet") {
                v if absent(v) => revisions::list(m),
                _ => revisions::on_sheet(m, table_view(c, m, p)?),
            }
            .into_iter()
            .map(|(n, r)| revision_told(m, n, r))
            .collect();
            return Ok(json!({"revisions": list}));
        }
    };
    let held = s.model.revisions.get(&number).cloned();
    if flag(c, p, "delete")? {
        let held = held.ok_or_else(|| bad(c, format!("there's no revision `{number}`")))?;
        if held.issued {
            return Err(bad(c, format!("revision {number} is issued; take that back first (`issued: false`)")));
        }
        let clouds = revisions::clouds(&s.model).filter(|(_, l)| l.revision.as_deref() == Some(&*number)).count();
        if clouds > 0 {
            return Err(bad(c, format!("{clouds} clouds mark revision {number}; delete them or give them another first")));
        }
        let m = s.model_mut();
        m.revisions.remove(&number);
        for e in m.elements.values_mut() {
            if let Element::Sheet(sh) = e {
                sh.revisions.retain(|r| *r != number);
            }
        }
        return Ok(json!({"deleted": number}));
    }
    // A sheet lists it, clouds or none, or no longer does.
    if !absent(p.get("sheet")) {
        if held.is_none() {
            return Err(bad(c, format!("there's no revision `{number}`")));
        }
        let sheet = table_view(c, &s.model, p)?;
        let on = absent(p.get("on_sheet")) || flag(c, p, "on_sheet")?;
        if let Some(Element::Sheet(sh)) = s.model_mut().elements.get_mut(sheet) {
            sh.revisions.retain(|r| *r != number);
            if on {
                sh.revisions.push(number.clone());
            }
        }
        let on: Vec<&str> = revisions::on_sheet(&s.model, sheet).into_iter().map(|(n, _)| n).collect();
        return Ok(json!({"sheet": s.model.elements.id(sheet), "revisions": on}));
    }
    let new = held.is_none();
    if new && s.model.revisions.len() >= revisions::MAX_REVISIONS {
        return Err(bad(c, format!("the project holds up to {} revisions", revisions::MAX_REVISIONS)));
    }
    let mut r = held.unwrap_or_else(|| Revision {
        order: s.model.revisions.values().map(|r| r.order).max().unwrap_or(0).saturating_add(1),
        date: crate::titleblock::today(s.model.language),
        ..Revision::default()
    });
    let frozen = r.issued;
    if !absent(p.get("issued")) {
        r.issued = flag(c, p, "issued")?;
    }
    if frozen && r.issued && (says && p.get("issued").is_none() || !absent(p.get("rename"))) {
        return Err(bad(c, format!("revision {number} is issued; take that back first (`issued: false`)")));
    }
    for (key, slot) in
        [("date", &mut r.date), ("description", &mut r.description), ("issued_to", &mut r.issued_to), ("issued_by", &mut r.issued_by)]
    {
        if let Some(v) = string(c, p, key)? {
            *slot = v;
        }
    }
    let m = s.model_mut();
    let number = match name_param(c, p, "rename")? {
        Some(to) if to != number => {
            if m.revisions.contains_key(&to) {
                return Err(bad(c, format!("there's already a revision `{to}`")));
            }
            m.revisions.remove(&number);
            rename_entry(m, &LibKind::Revision, &number, &to);
            to
        }
        _ => number,
    };
    r.check(&number).map_err(|e| bad(c, e))?;
    m.revisions.insert(number.clone(), r);
    if let Some(before) = name_param(c, p, "before")? {
        if !m.revisions.contains_key(&before) {
            return Err(bad(c, format!("there's no revision `{before}`")));
        }
        let mut order: Vec<String> = revisions::list(m).into_iter().map(|(n, _)| n.to_string()).filter(|n| *n != number).collect();
        let at = order.iter().position(|n| *n == before).unwrap_or(order.len());
        order.insert(at, number.clone());
        for (k, n) in order.iter().enumerate() {
            if let Some(r) = m.revisions.get_mut(n) {
                r.order = u32::try_from(k + 1).unwrap_or(u32::MAX);
            }
        }
    }
    m.sync_library();
    let m = &s.model;
    m.revisions.get(&number).map(|r| revision_told(m, &number, r)).ok_or_else(|| bad(c, "the revision is gone"))
}
