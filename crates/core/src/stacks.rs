//! Stacked walls as one wall type: a wall type whose `stack` names other wall types, one over another from the bottom up, each with its
//! height but one, which takes what is left. A wall given such a type is one wall to whoever draws it: its lowest part, the element
//! picked, listed and changed, holds the whole's line, base, top and openings, and a wall stands over it for each other part, so that
//! every part has its own layers, joins and quantities. After every command [`keep`] holds the parts to the lowest one: a change to any of
//! them is a change to all, one deleted takes the rest, a copy is a stack of its own, and another type put on it changes the whole.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::engine::Session;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, TOL, Wall, WallType};

/// The most parts a stacked wall has.
pub const MOST: usize = 20;

/// One part of a stacked wall type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackPart {
    #[serde(rename = "type")]
    pub type_name: String,
    /// How high it is, mm; none for the one part that takes what the others leave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// What a wall is of a stacked wall.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StackOf {
    /// The stacked wall type.
    #[serde(rename = "type")]
    pub type_name: String,
    /// Which of its parts it is, from the bottom.
    pub part: usize,
    /// The lowest part, which stands for the whole; none for that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Guid>,
    /// How high the lowest part is, its own top and height being the whole's; none where it is all there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

/// Whether the project has a stacked wall type.
pub fn any(m: &Model) -> bool {
    m.types.wall.values().any(|t| !t.stack.is_empty())
}

/// The lowest part of the stacked wall `id` is a part of, `id` itself for any other element.
pub fn whole(m: &Model, id: Id) -> Id {
    m.wall(id).and_then(|w| w.stack.as_ref()?.of).and_then(|g| m.elements.id(g)).unwrap_or(id)
}

/// The walls over the lowest part `id`, in the order of their ids.
pub fn over(m: &Model, id: Id) -> Vec<Id> {
    let Some(g) = m.elements.guid(id) else { return Vec::new() };
    if m.wall(id).is_none_or(|w| w.stack.is_none()) {
        return Vec::new();
    }
    m.lookup().referrers(&g).filter(|k| m.wall(*k).is_some_and(|w| w.stack.as_ref().is_some_and(|x| x.of == Some(g)))).collect()
}

/// Every wall of the stacked wall `id` is a part of, its lowest first; `id` alone for any other element.
pub fn parts(m: &Model, id: Id) -> Vec<Id> {
    let low = whole(m, id);
    std::iter::once(low).chain(over(m, low)).collect()
}

/// The part of the stacked wall the wall `host` is of that height `z` passes through: `host` itself where it does, or is no stacked
/// wall's.
pub fn at_height(m: &Model, host: Guid, z: f64) -> Option<&Wall> {
    let w = m.wall(host)?;
    if m.spans(w, z) || w.stack.is_none() {
        return Some(w);
    }
    let id = m.elements.id(host)?;
    parts(m, id).into_iter().filter_map(|k| m.wall(k)).find(|p| m.spans(p, z)).or(Some(w))
}

/// What a wall is called by: the stacked type's name, or its own type's.
pub fn type_of(w: &Wall) -> &str {
    w.stack.as_ref().map_or(w.type_name.as_str(), |s| s.type_name.as_str())
}

/// Why type `name` can't be a stacked one, if it can't.
pub fn check_type(m: &Model, name: &str, t: &WallType) -> Result<(), String> {
    if t.stack.is_empty() {
        return Ok(());
    }
    let who = format!("stacked wall type `{name}`");
    if !t.layers.is_empty() || t.curtain.is_some() || t.framing.is_some() || !t.sweeps.is_empty() {
        return Err(format!("{who}: its layers, framing and sweeps are its parts' types'"));
    }
    if !(2..=MOST).contains(&t.stack.len()) {
        return Err(format!("{who} has 2 to {MOST} parts"));
    }
    if t.stack.iter().filter(|p| p.height.is_none()).count() != 1 {
        return Err(format!("{who}: every part but one has its `height`; that one takes what is left"));
    }
    for p in &t.stack {
        let Some(of) = m.types.wall.get(&p.type_name) else { return Err(format!("{who}: there's no wall type `{}`", p.type_name)) };
        if of.curtain.is_some() || !of.stack.is_empty() {
            return Err(format!("{who}: `{}` is a curtain or a stacked wall type; its parts are plain ones", p.type_name));
        }
        if p.height.is_some_and(|h| !(10.0..=100_000.0).contains(&h)) {
            return Err(format!("{who}: a part is 10 to 100000 mm high"));
        }
    }
    Ok(())
}

/// Why wall `w` can't be a stacked wall's part, if it can't.
pub fn check_wall(m: &Model, who: &str, w: &Wall) -> Result<(), String> {
    if m.types.wall.get(&w.type_name).is_some_and(|t| !t.stack.is_empty()) {
        return Err(format!("{who}: stacked wall type `{}` is for a whole wall, not one in a curtain wall's cell", w.type_name));
    }
    let Some(s) = &w.stack else { return Ok(()) };
    if m.types.wall.get(&s.type_name).is_none_or(|t| t.stack.is_empty()) {
        return Err(format!("{who}: `{}` isn't a stacked wall type", s.type_name));
    }
    if w.slant != 0.0 || !w.profile.is_empty() || w.panel_of.is_some() {
        return Err(format!("{who}: a stacked wall stands upright with no profile of its own; give it a plain wall type first"));
    }
    if let Some(of) = s.of
        && m.wall(of).is_none_or(|low| low.stack.as_ref().is_none_or(|x| x.of.is_some()))
    {
        return Err(format!("{who}: the stacked wall it is a part of isn't there"));
    }
    if s.height.is_some_and(|h| !(h.is_finite() && h > 0.0 && h <= crate::model::MAX_COORD)) {
        return Err(format!("{who}: its part's height is a positive length"));
    }
    Ok(())
}

/// Each stacked type as thick as its thickest part.
pub(crate) fn sync_types(m: &mut Model) {
    let now: Vec<(String, f64)> = m
        .types
        .wall
        .iter()
        .filter(|(_, t)| !t.stack.is_empty())
        .filter_map(|(n, t)| {
            let most = t.stack.iter().filter_map(|p| m.types.wall.get(&p.type_name)).map(|t| t.thickness).fold(0.0, f64::max);
            (most > 0.0 && most != t.thickness).then(|| (n.clone(), most))
        })
        .collect();
    for (n, thickness) in now {
        if let Some(t) = m.types.wall.get_mut(&n) {
            t.thickness = thickness;
        }
    }
}

/// The parts of `stack` between `bottom` and `top`: each one's place in it and where it goes from and to.
fn shares(stack: &[StackPart], bottom: f64, top: f64) -> Vec<(usize, f64, f64)> {
    let fixed: f64 = stack.iter().filter_map(|p| p.height).sum();
    let rest = (top - bottom - fixed).max(0.0);
    let (mut z, mut out) = (bottom, Vec::new());
    for (i, p) in stack.iter().enumerate() {
        let up = (z + p.height.unwrap_or(rest)).min(top);
        if up - z > TOL {
            out.push((i, z, up));
        }
        z = up;
    }
    out
}

/// What of a wall is the whole's, whichever of its parts it is read from.
fn along(w: &Wall) -> impl PartialEq + use<'_> {
    (w.start, w.end, w.arc, w.location, w.room_bounding, w.join)
}

fn wall_mut(s: &mut Session, g: Guid) -> Option<&mut Wall> {
    match s.model_mut().elements.get_mut(g) {
        Some(Element::Wall(w)) => Some(w),
        _ => None,
    }
}

/// Holds every stacked wall to its lowest part after a command.
pub fn keep(s: &mut Session, before: &Arc<Model>) -> Result<(), String> {
    if !any(&s.model) && !any(before) {
        return Ok(());
    }
    if any(&s.model) {
        sync_types(s.model_mut());
    }
    let low_of = |g: Guid, w: &Wall| w.stack.as_ref().map(|x| x.of.unwrap_or(g));
    let stacked = |m: &Model| -> Vec<(Guid, Wall)> {
        let is = |w: &Wall| w.stack.is_some() || m.types.wall.get(&w.type_name).is_some_and(|t| !t.stack.is_empty());
        m.elements
            .with_guids()
            .filter_map(|(_, g, e)| if let Element::Wall(w) = e { is(w).then(|| (g, w.clone())) } else { None })
            .collect()
    };
    let (was, now) = (stacked(before), stacked(&s.model));
    if was.is_empty() && now.is_empty() {
        return Ok(());
    }
    let was: BTreeMap<Guid, Wall> = was.into_iter().collect();
    // One part deleted takes the others with it.
    let gone: BTreeSet<Guid> = was.iter().filter(|(g, _)| s.model.elements.get(**g).is_none()).filter_map(|(g, w)| low_of(*g, w)).collect();
    let rest: Vec<Id> = (now.iter())
        .filter(|(g, w)| was.contains_key(g) && low_of(*g, w).is_some_and(|l| gone.contains(&l)))
        .filter_map(|(g, _)| s.model.elements.id(*g))
        .collect();
    if !rest.is_empty() {
        crate::commands::delete_ids(s, &rest)?;
    }
    let now: BTreeMap<Guid, Wall> = now.into_iter().filter(|(g, _)| s.model.elements.get(*g).is_some()).collect();
    // A copy is a stack of its own: of its lowest part where that was copied too, else of the part that was.
    let mut drop: Vec<Guid> = Vec::new();
    let copied_lows: Vec<&Wall> =
        now.iter().filter(|(g, w)| !was.contains_key(g) && w.stack.as_ref().is_some_and(|x| x.of.is_none())).map(|(_, w)| w).collect();
    let mut alone: Vec<(Guid, Wall)> = Vec::new();
    for (g, w) in now.iter().filter(|(g, _)| !was.contains_key(g)) {
        let Some(of) = w.stack.as_ref().and_then(|x| x.of) else { continue };
        // Made by a command that made its lowest part with it, and points at it: a group placed, a paste.
        if !was.contains_key(&of) && now.contains_key(&of) {
            continue;
        }
        let same =
            |o: &Wall| (o.start.dist(w.start) < TOL && o.end.dist(w.end) < TOL) || (o.start.dist(w.end) < TOL && o.end.dist(w.start) < TOL);
        if copied_lows.iter().any(|l| same(l)) || alone.iter().any(|(_, l)| same(l)) {
            drop.push(*g);
            continue;
        }
        let Some(low) = now.get(&of).or_else(|| was.get(&of)) else { continue };
        let up = was
            .iter()
            .find(|(_, o)| o.stack.as_ref().is_some_and(|x| x.of == Some(of) && x.part == w.stack.as_ref().map_or(0, |y| y.part)));
        let moved = up.map_or(0.0, |(_, o)| w.base_offset - o.base_offset);
        let stack = low.stack.clone().map(|x| StackOf { of: None, ..x });
        let (start, end, arc, level) = (w.start, w.end, w.arc, w.level);
        alone.push((*g, Wall { start, end, arc, level, base_offset: low.base_offset + moved, stack, ..low.clone() }));
    }
    for (g, w) in &alone {
        if let Some(x) = wall_mut(s, *g) {
            *x = w.clone();
        }
    }
    // What was done to a part is done to the whole.
    let types: BTreeSet<String> = s.model.types.wall.iter().filter(|(_, t)| !t.stack.is_empty()).map(|(n, _)| n.clone()).collect();
    let mut plain: BTreeMap<Guid, String> = BTreeMap::new();
    for (g, w) in &now {
        if drop.contains(g) || alone.iter().any(|(a, _)| a == g) {
            continue;
        }
        let low = low_of(*g, w).unwrap_or(*g);
        // A stacked type put on it, or on one of its parts.
        if types.contains(&w.type_name) {
            let of = StackOf { type_name: w.type_name.clone(), part: 0, of: None, height: None };
            plain.remove(&low);
            if let Some(x) = wall_mut(s, low) {
                x.stack = Some(of);
            }
            continue;
        }
        let Some(b) = was.get(g) else { continue };
        // Another plain type: the whole is a wall of it.
        if b.type_name != w.type_name && b.stack == w.stack && s.model.types.wall.contains_key(&b.type_name) {
            plain.insert(low, w.type_name.clone());
            continue;
        }
        if low == *g || b == w {
            continue;
        }
        let Some(l) = now.get(&low).filter(|l| was.get(&low).is_some_and(|b| along(b) == along(l) && b.base_offset == l.base_offset))
        else {
            continue;
        };
        // Its top is the whole's where it is the highest.
        let highest = now.values().all(|o| o.stack.as_ref().is_none_or(|x| x.of != Some(low)) || o.base_offset <= w.base_offset);
        let (wall, part, old) = (l.clone(), w.clone(), b.clone());
        if let Some(x) = wall_mut(s, low) {
            (x.start, x.end, x.arc, x.location, x.room_bounding, x.join) =
                (part.start, part.end, part.arc, part.location, part.room_bounding, part.join);
            x.level = if part.level == old.level { wall.level } else { part.level };
            x.base_offset = wall.base_offset + part.base_offset - old.base_offset;
            if part.attach_top != old.attach_top {
                x.attach_top = part.attach_top;
            }
            if highest {
                (x.top_level, x.top_offset) = (part.top_level, part.top_offset);
                if part.top_level.is_none() && old.top_level.is_none() {
                    x.height = wall.height + part.height - old.height;
                }
            }
        }
    }
    let mut out: Vec<Id> = drop.iter().filter_map(|g| s.model.elements.id(*g)).collect();
    // The whole a wall of one plain type again.
    for (low, name) in plain {
        let Some(id) = s.model.elements.id(low) else { continue };
        let others = over(&s.model, id);
        rehost(s, &others, low);
        out.extend(others);
        if let Some(x) = wall_mut(s, low) {
            x.type_name = name;
            x.stack = None;
        }
    }
    let lows: Vec<Guid> = (s.model.elements.with_guids())
        .filter(|(_, _, e)| matches!(e, Element::Wall(w) if w.stack.as_ref().is_some_and(|x| x.of.is_none())))
        .map(|(_, g, _)| g)
        .collect();
    for low in lows {
        out.extend(built(s, low)?);
    }
    out.sort_unstable();
    out.dedup();
    out.retain(|id| s.model.elements.get(*id).is_some());
    if !out.is_empty() {
        crate::commands::delete_ids(s, &out)?;
    }
    Ok(())
}

/// The doors and windows in walls `from` put in the wall `low`, where they stand.
fn rehost(s: &mut Session, from: &[Id], low: Guid) {
    let m = &s.model;
    let Some(base) = m.wall(low).map(|w| m.own_base(w)) else { return };
    let mut moves: Vec<(Id, f64)> = Vec::new();
    for id in from {
        let (Some(w), Some(g)) = (m.wall(*id), m.elements.guid(*id)) else { continue };
        let up = m.own_base(w) - base;
        let hosted = |k: &Id| matches!(m.elements.get(*k), Some(Element::Door(o) | Element::Window(o)) if o.host == g);
        moves.extend(m.lookup().referrers(&g).filter(hosted).map(|k| (k, up)));
    }
    for (id, up) in moves {
        if let Some(Element::Door(o) | Element::Window(o)) = s.model_mut().elements.get_mut(id) {
            o.host = low;
            o.sill += up;
        }
    }
}

/// The stacked wall whose lowest part is `low` with each of its parts as its type and its top have them: the walls it has too many.
fn built(s: &mut Session, low: Guid) -> Result<Vec<Id>, String> {
    let m = &s.model;
    let (Some(id), Some(w)) = (m.elements.id(low), m.wall(low).cloned()) else { return Ok(Vec::new()) };
    let Some(stack) = w.stack.clone() else { return Ok(Vec::new()) };
    let Some(t) = m.types.wall.get(&stack.type_name).filter(|t| !t.stack.is_empty()).cloned() else {
        return Err(format!("wall {id}: `{}` isn't a stacked wall type; change the walls of it first", stack.type_name));
    };
    let others = over(m, id);
    rehost(s, &others, low);
    let m = &s.model;
    let (bottom, top) = (m.own_base(&w), m.whole_top(&w));
    let shares = shares(&t.stack, bottom, top);
    let Some((&(first, _, up), more)) = shares.split_first() else {
        return Err(format!("wall {id}: its top must be above its base"));
    };
    let type_at = |i: usize| t.stack.get(i).map(|p| p.type_name.clone()).unwrap_or_default();
    let whole = Wall {
        type_name: type_at(first),
        stack: Some(StackOf { part: first, height: (!more.is_empty()).then_some(up - bottom), ..stack.clone() }),
        imported: None,
        ..w.clone()
    };
    if whole != w
        && let Some(x) = wall_mut(s, low)
    {
        *x = whole.clone();
    }
    let mut left: Vec<Id> = others;
    for (k, &(part, from, to)) in more.iter().enumerate() {
        let last = k + 1 == more.len();
        let have = left.iter().position(|o| s.model.wall(*o).is_some_and(|x| x.stack.as_ref().is_some_and(|x| x.part == part)));
        let have = have.map(|i| left.remove(i));
        let own = have.and_then(|o| s.model.wall(o)).cloned();
        let mut params = whole.params.clone();
        // What is painted on it is its own.
        params.remove(crate::paint::KEY);
        if let Some(p) = own.as_ref().and_then(|o| o.params.get(crate::paint::KEY)) {
            params.insert(crate::paint::KEY.into(), p.clone());
        }
        let made = Wall {
            type_name: type_at(part),
            base_offset: whole.base_offset + from - bottom,
            top_level: whole.top_level.filter(|_| last),
            top_offset: if last { whole.top_offset } else { 0.0 },
            height: to - from,
            attach_top: whole.attach_top.filter(|_| last),
            attach_base: None,
            stack: Some(StackOf { type_name: stack.type_name.clone(), part, of: Some(low), height: None }),
            framing_edits: own.as_ref().map(|o| o.framing_edits.clone()).unwrap_or_default(),
            params,
            ..whole.clone()
        };
        match have {
            Some(o) if own.as_ref() != Some(&made) => {
                if let Some(Element::Wall(x)) = s.model_mut().elements.get_mut(o) {
                    *x = made;
                }
            }
            Some(_) => {}
            None => {
                s.model_mut().insert(Element::Wall(made));
            }
        }
    }
    Ok(left)
}
