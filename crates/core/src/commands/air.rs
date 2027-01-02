//! Ducts sized by the air they carry (`crate::ducts`), and the air each terminal takes.

use super::*;
use crate::ducts::{self, DuctRules, Role, Size};

const DUCT_SIZE: &str = "duct_size";

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0 + 0.0
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0 + 0.0
}

/// The air terminals `ids` take, each or shared out between them.
pub(super) fn air_flow(s: &mut Session, p: &Value) -> R {
    let c = "air_flow";
    only(c, p, &["ids", "id", "flow", "total"])?;
    let terminal = |id: &Id| {
        let Some(Element::Component(x)) = s.model.elements.get(*id) else { return false };
        s.model.component_connectors(x).iter().any(|(k, ..)| k.kind.run_category() == Some("duct"))
            && s.model.families.get(&x.family).is_some_and(|f| f.category == crate::family::Category::DuctTerminal)
    };
    let ids: Vec<Id> = ids_param(c, &s.model, p)?.into_iter().filter(terminal).collect();
    if ids.is_empty() {
        return Err(bad(c, "give the air terminals, with a duct connector: `ids`"));
    }
    let given = |key: &str| {
        let v = num(c, p, key)?;
        match v {
            Some(v) if !(0.0..=1.0e6).contains(&v) => Err(bad(c, format!("`{key}` is 0 to 1000000 l/s, not {v}"))),
            v => Ok(v),
        }
    };
    let each = match (given("flow")?, given("total")?) {
        (Some(v), None) => v,
        (None, Some(t)) => t / ids.len() as f64,
        _ => return Err(bad(c, "give `flow`, l/s each (0 takes it off), or `total`, l/s shared out between them")),
    };
    let held = s.model.parameters.get(ducts::AIR_FLOW);
    if each > 0.0 && held.is_none_or(|d| !d.categories.iter().any(|k| k == "component")) {
        let mut categories: Vec<String> = held.map(|d| d.categories.clone()).unwrap_or_default();
        categories.push("component".into());
        let mut made = json!({"name": ducts::AIR_FLOW, "categories": categories});
        if held.is_none() {
            made["kind"] = json!("number");
        }
        parameter(s, &made)?;
    }
    for id in &ids {
        let Some(params) = s.model_mut().elements.get_mut(*id).and_then(Element::params_mut) else { continue };
        if each > 0.0 {
            params.insert(ducts::AIR_FLOW.into(), json!(r2(each)));
        } else {
            params.remove(ducts::AIR_FLOW);
        }
    }
    Ok(json!({"ids": ids, "flow": r2(each)}))
}

/// What is asked of a size: the flow, the friction and the speed it is held to, and its shape.
struct Asked {
    flow: f64,
    friction: f64,
    speed: f64,
    round: bool,
    deep: f64,
}

fn sized(rules: &DuctRules, a: &Asked) -> Option<Size> {
    if a.round { rules.round(a.flow, a.friction, a.speed) } else { rules.rect(a.flow, a.friction, a.speed, a.deep) }
}

/// `size` and what the air does in it.
fn told(rules: &DuctRules, size: Size, flow: f64) -> Map<String, Value> {
    let mut o = Map::new();
    match size {
        Size::Round(d) => {
            o.insert("diameter".into(), json!(d));
        }
        Size::Rect(w, h) => {
            o.insert("width".into(), json!(w));
            o.insert("height".into(), json!(h));
        }
    }
    o.insert("speed".into(), json!(r2(size.speed(flow))));
    o.insert("friction".into(), json!(r2(ducts::friction(flow, size.equivalent(), rules.roughness))));
    o
}

pub(super) fn duct_size(s: &mut Session, p: &Value) -> R {
    let c = DUCT_SIZE;
    only(c, p, &["flow", "ids", "id", "shape", "role", "friction", "speed", "max_depth", "source", "apply"])?;
    let rules = s.model.rules::<DuctRules>();
    let within = |key: &str, lo: f64, hi: f64| match num(c, p, key)? {
        Some(v) if !(lo..=hi).contains(&v) => Err(bad(c, format!("`{key}` is {lo} to {hi}, not {v}"))),
        v => Ok(v),
    };
    let friction = within("friction", 0.01, 100.0)?.unwrap_or(rules.friction);
    let speed = within("speed", 0.1, 100.0)?;
    let deep = within("max_depth", 1.0, 5000.0)?.unwrap_or(f64::INFINITY);
    let shape = choice(c, p, "shape", &["as_drawn", "round", "rectangular"], "as_drawn")?;
    let too_much = |flow: f64| {
        bad(
            c,
            format!(
                "no duct made carries {} l/s that way: allow more `friction` or `speed`, a deeper duct (`max_depth`), or give the project's Duct Sizing rules bigger sizes",
                r1(flow)
            ),
        )
    };
    if let Some(flow) = within("flow", 0.01, 1.0e6)? {
        for key in ["ids", "id", "source", "apply"] {
            if !absent(p.get(key)) {
                return Err(bad(c, format!("`{key}` is for ducts of the model, whose flow is worked out: leave out `flow`")));
            }
        }
        let role = Role::parse(choice(c, p, "role", &["main", "branch", "runout"], "main")?).unwrap_or(Role::Main);
        let most = speed.unwrap_or_else(|| rules.speed(role));
        let round = shape == "round";
        let asked = Asked { flow, friction, speed: most, round, deep };
        let size = sized(&rules, &asked).ok_or_else(|| too_much(flow))?;
        let mut out = told(&rules, size, flow);
        out.insert("flow".into(), json!(flow));
        out.insert("role".into(), json!(role.key()));
        out.insert("limits".into(), json!({"friction": friction, "speed": most}));
        if let Some(other) = sized(&rules, &Asked { round: !round, ..asked }) {
            out.insert(if round { "rectangular" } else { "round" }.into(), Value::Object(told(&rules, other, flow)));
        }
        return Ok(Value::Object(out));
    }
    if !absent(p.get("role")) {
        return Err(bad(c, "`role` goes with `flow`: a duct's of the model is worked out"));
    }
    let apply = flag(c, p, "apply")?;
    let source = match p.get("source") {
        v if absent(v) => None,
        Some(v) => {
            let id = element_id(c, &s.model, v)?;
            if s.model.elements.get(id).is_none() {
                return Err(bad(c, format!("`source`: there's no element {id}")));
            }
            Some(id)
        }
        None => None,
    };
    let ids = if absent(p.get("ids")) && absent(p.get("id")) { None } else { Some(ids_param(c, &s.model, p)?) };
    let found = ducts::flows(&s.model, source);
    let wanted = |id: &Id| ids.as_ref().is_none_or(|l| l.contains(id));
    let mut notes = found.notes;
    let none = ids.iter().flatten().filter(|id| !found.ducts.contains_key(id));
    let none = none.filter(|id| s.model.elements.get(**id).is_some_and(|e| e.category() == "duct")).count();
    if none > 0 {
        notes.push(format!("{none} of the ducts carry nothing: no terminal with air (`air_flow`) is joined to them"));
    }
    let (mut rows, mut changes): (Vec<Value>, Vec<(Id, Size)>) = (Vec::new(), Vec::new());
    for (id, carried) in found.ducts.iter().filter(|(id, _)| wanted(id)) {
        let m = &s.model;
        let Some(t) = m.elements.get(*id).and_then(|e| m.run_type(e)) else { continue };
        let now = if t.round { Size::Round(t.width) } else { Size::Rect(t.width, t.depth) };
        let most = speed.unwrap_or_else(|| rules.speed(carried.role));
        let round = if shape == "as_drawn" { t.round } else { shape == "round" };
        let asked = Asked { flow: carried.flow, friction, speed: most, round, deep };
        let mut row = json!({"id": id, "flow": r1(carried.flow), "role": carried.role.key(), "now": told(&rules, now, carried.flow)});
        match sized(&rules, &asked) {
            Some(size) => {
                row["size"] = Value::Object(told(&rules, size, carried.flow));
                if size != now {
                    changes.push((*id, size));
                }
            }
            None if apply => return Err(too_much(carried.flow)),
            None => notes.push(format!("{id}: {}", too_much(carried.flow))),
        }
        rows.push(row);
    }
    if rows.is_empty() && notes.is_empty() {
        notes.push("no air terminal has any air: give it with `air_flow`".into());
    }
    let changed: Vec<Id> = changes.iter().map(|(id, _)| *id).collect();
    if apply {
        for (id, size) in changes {
            let m = &s.model;
            let Some(e) = m.elements.get(id) else { continue };
            let (Some(now), Some(name)) = (m.run_type(e).cloned(), e.run().map(|r| r.type_name.clone())) else { continue };
            let (round, w, d) = match size {
                Size::Round(d) => (true, d, d),
                Size::Rect(w, h) => (false, w, h),
            };
            let name = crate::run_props::type_for(s, "duct", (&name, now), round, w, d);
            if let Some(r) = s.model_mut().elements.get_mut(id).and_then(Element::run_mut) {
                r.type_name = name;
            }
        }
    }
    notes.truncate(rebar::MAX_NOTES);
    Ok(json!({"ducts": rows, "changed": changed, "applied": apply, "limits": {"friction": friction}, "notes": notes}))
}
