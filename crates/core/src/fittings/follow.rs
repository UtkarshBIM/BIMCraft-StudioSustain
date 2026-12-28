//! The runs' fittings following what a command did, as Revit's do. A run resized, moved or turned: the fittings at its ends
//! are made again from where their runs are now, the same elements; one a run's end was dragged off is taken away. A fitting
//! moved: the runs at its connectors go with it. What has to move for a joint to hold moves whole (a run square to its line,
//! never one end of it), and carries on to the fitting at its other end; what is pinned stays.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::tap::{is_tap, on_line, origin, tap, taps_on};
use super::*;
use crate::model::Model;

/// How many times one fitting is made again after one command: runs in a ring come back to it.
const TURNS: usize = 3;

struct Follow {
    /// The model before the command, and as the command left it.
    before: Arc<Model>,
    after: Arc<Model>,
    /// The runs moved here, and by how much.
    shifted: BTreeMap<Id, P3>,
    /// The fittings changed here.
    ours: BTreeSet<Id>,
    queue: VecDeque<Id>,
    turns: BTreeMap<Id, usize>,
}

fn component(m: &Model, id: Id) -> Option<&Component> {
    match m.elements.get(id) {
        Some(Element::Component(c)) => Some(c),
        _ => None,
    }
}

/// Component `c`'s connectors for runs: the category each joins, where it is and the way it faces.
pub(super) fn ports(m: &Model, c: &Component) -> Vec<(&'static str, P3, P3)> {
    // One made for the run it is on follows it ([`crate::made`]), and takes no run along.
    if c.made.is_some() {
        return Vec::new();
    }
    m.component_connectors(c).into_iter().filter_map(|(k, at, way)| Some((k.kind.run_category()?, at?, way?))).collect()
}

/// The fittings at the ends of run `id` and the taps on its side, in `m`.
fn fittings_of(m: &Model, id: Id) -> Vec<Id> {
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let (Some(g), Some(r)) = (m.run_geom(e), e.run()) else { return Vec::new() };
    let mut out: Vec<Id> = [g.a, g.b].into_iter().flat_map(|p| joints_at(m, r.level, p)).collect();
    out.extend(taps_on(m, id));
    out
}

/// The end of a run of `category` at `p`, in `m`, the ones in `not` passed over.
fn end_at(m: &Model, category: &str, p: P3, not: &[(Id, bool)]) -> Option<End> {
    runs(m, category, p)
        .into_iter()
        .flat_map(|(id, g)| ends(id, &g))
        .find(|e| len(sub(e.point, p)) <= JOINT && !not.contains(&(e.id, e.at_end)))
}

pub(crate) fn follow(s: &mut Session, before: &Arc<Model>) -> Result<(), String> {
    // The elements the command changed, also when it changed the library (a run resized to a type made for it).
    let crate::ids::Changed::Ids(changed) = s.model.elements.changed_since(&before.elements) else { return Ok(()) };
    let mut fits = BTreeSet::new();
    let mut moved = Vec::new();
    for id in &changed {
        let (Some(old), Some(new)) = (before.elements.get(*id), s.model.elements.get(*id)) else { continue };
        if old == new {
            continue;
        }
        if category(old.category()).is_some() {
            fits.extend(fittings_of(before, *id));
        } else if let (Element::Component(a), Element::Component(b)) = (old, new) {
            let (a, b) = (ports(before, a), ports(&s.model, b));
            if a.len() == b.len() && a.iter().zip(&b).any(|(p, q)| len(sub(p.1, q.1)) > 0.01) {
                moved.push((*id, a, b));
            }
        }
    }
    if fits.is_empty() && moved.is_empty() {
        return Ok(());
    }
    let mut f = Follow {
        before: Arc::clone(before),
        after: Arc::clone(&s.model),
        shifted: BTreeMap::new(),
        ours: BTreeSet::new(),
        queue: VecDeque::new(),
        turns: BTreeMap::new(),
    };
    for (id, a, b) in &moved {
        f.carry(s, a, b);
        // A tap moved along its main goes back on it, its branch with it.
        if component(before, *id).is_some_and(|c| is_tap(&c.family)) {
            f.ours.insert(*id);
            f.queue.push_back(*id);
        }
    }
    f.queue.extend(fits);
    f.work(s);
    Ok(())
}

/// Transition `id` made again with the side `taper` says flat (seen along the way it runs): the run past it moves over, with
/// what is joined to it.
pub(crate) fn retaper(s: &mut Session, id: Id, taper: Taper) -> Result<(), String> {
    let before = Arc::clone(&s.model);
    let c = component(&before, id)
        .filter(|c| made_here(&c.family) && c.family.contains(" Transition "))
        .ok_or_else(|| format!("{id} isn't a transition placed between two runs: `taper` is for one of those"))?;
    let at = ports(&before, c);
    let mut found = Vec::new();
    for (cat, p, _) in &at {
        let e = end_at(&before, cat, *p, &[]).ok_or_else(|| format!("transition {id} has an open end: join a run to it first"))?;
        found.push(e);
    }
    let [from, to] = found.as_slice() else { return Err(format!("transition {id} doesn't join two runs")) };
    let x = mul(from.away, -1.0);
    let gap = sub(to.point, from.point);
    let now = sub(gap, mul(x, dot(gap, x)));
    let by = sub(taper.offset(x, from.size(), to.size()), now);
    let mut f = Follow {
        after: Arc::clone(&before),
        before,
        shifted: BTreeMap::new(),
        ours: BTreeSet::new(),
        queue: VecDeque::new(),
        turns: BTreeMap::new(),
    };
    if len(by) <= 0.01 {
        return Ok(());
    }
    // The run past it moves; pinned, the one before it does.
    if !f.shift(s, to.id, by) && !f.shift(s, from.id, mul(by, -1.0)) {
        return Err(format!("{} and {} are pinned: unpin one to change the taper between them", from.id, to.id));
    }
    f.queue.retain(|q| *q != id);
    f.turns.insert(id, TURNS);
    f.refit(s, id, false);
    f.work(s);
    Ok(())
}

impl Follow {
    fn work(&mut self, s: &mut Session) {
        while let Some(f) = self.queue.pop_front() {
            let turn = self.turns.entry(f).or_default();
            *turn += 1;
            // One the command changed or took away itself is as the command left it.
            if *turn > TURNS || (!self.ours.contains(&f) && s.model.elements.get(f) != self.before.elements.get(f)) {
                continue;
            }
            let Some(name) = component(&self.before, f).map(|c| c.family.clone()) else { continue };
            if pinned(&s.model, &[f]) {
                continue;
            }
            if is_tap(&name) {
                self.retap(s, f);
            } else if made_here(&name) {
                self.refit(s, f, true);
            } else {
                self.rigid(s, f);
            }
        }
    }

    /// Whether the command left run `id` as it was.
    fn unchanged(&self, id: Id) -> bool {
        self.before.elements.get(id) == self.after.elements.get(id)
    }

    /// How far run `id` has moved whole, by the command or here.
    fn displaced(&self, id: Id) -> Option<P3> {
        if let Some(d) = self.shifted.get(&id) {
            return Some(*d);
        }
        let (a, b) = (self.before.elements.get(id)?.run()?, self.after.elements.get(id)?.run()?);
        let z = |r: &crate::model::Run| r.end_offset.unwrap_or(r.offset);
        let start = [b.start.0 - a.start.0, b.start.1 - a.start.1, b.offset - a.offset];
        let end = [b.end.0 - a.end.0, b.end.1 - a.end.1, z(b) - z(a)];
        (len(sub(start, end)) <= JOINT && len(start) > 0.01).then_some(start)
    }

    /// Moves run `id` whole by `d`, what is joined to it to be looked at next. Not one pinned, or one the command or this
    /// already moved.
    fn shift(&mut self, s: &mut Session, id: Id, d: P3) -> bool {
        if pinned(&s.model, &[id]) || self.displaced(id).is_some() || s.model.elements.get(id).is_none() {
            return false;
        }
        nudge(s.model_mut(), [id], d);
        self.shifted.insert(id, d);
        self.queue.extend(fittings_of(&self.before, id));
        true
    }

    /// The run ends at connectors `old` taken to where they are now, `new`: along its line a run is stretched or cut back,
    /// square to it the whole run moves.
    fn carry(&mut self, s: &mut Session, old: &[(&'static str, P3, P3)], new: &[(&'static str, P3, P3)]) {
        for ((category, p, was), (_, q, way)) in old.iter().zip(new) {
            let d = sub(*q, *p);
            if len(d) <= 0.01 || dot(*was, *way) < 0.9998 {
                continue;
            }
            let Some(e) = end_at(&s.model, category, *p, &[]) else { continue };
            if dot(e.away, *way) < 0.9998 || pinned(&s.model, &[e.id]) {
                continue;
            }
            let along = dot(d, e.away);
            let square = sub(d, mul(e.away, along));
            if along > e.length - JOINT || (len(square) > 0.01 && !self.shift(s, e.id, square)) {
                continue;
            }
            crate::run_props::put_end(s.model_mut(), e.id, e.at_end, *q);
        }
    }

    /// A fitting placed by hand, or one with an open end: it goes whole with the run at one of its connectors that moved,
    /// takes the size of one resized, and the runs at the others go with it.
    fn rigid(&mut self, s: &mut Session, f: Id) {
        let Some(mut c) = component(&self.before, f).cloned() else { return };
        if c.host.is_some() {
            return;
        }
        let old = ports(&self.before, &c);
        let joined: Vec<End> = old.iter().filter_map(|(cat, p, _)| end_at(&self.before, cat, *p, &[])).collect();
        if let Some(d) = joined.iter().find_map(|e| self.displaced(e.id)) {
            c.at = P2(c.at.0 + d[0], c.at.1 + d[1]);
            c.offset = ((c.offset + d[2]) * 100.0).round() / 100.0;
        }
        for e in &joined {
            let size = |m: &Model| end_of(m, e.id, e.at_end).map(|e| (e.round, e.size()));
            if let (Some(a), Some((round, (w, d)))) = (size(&self.before), size(&s.model))
                && a != (round, (w, d))
            {
                let (params, ty) = super::join::fit(s, &c.family, Some(&c.type_name), round, w, d);
                for (k, v) in params {
                    c.params.insert(k, v);
                }
                c.type_name = ty.unwrap_or(c.type_name);
                break;
            }
        }
        if component(&self.before, f) == Some(&c) {
            return;
        }
        let new = ports(&s.model, &c);
        if new.len() != old.len() {
            return;
        }
        s.model_mut().elements.insert(f, Element::Component(c));
        self.ours.insert(f);
        self.carry(s, &old, &new);
    }

    /// Tap `f` made again where its branch meets its main now; taken away where it no longer does.
    fn retap(&mut self, s: &mut Session, f: Id) {
        let before = Arc::clone(&self.before);
        let Some(c) = component(&before, f) else { return };
        let Some((cat, port, _)) = ports(&before, c).first().copied() else { return };
        let at = origin(&before, c);
        let main_in = |m: &Model, not: Id| runs(m, cat, at).into_iter().find(|(id, g)| *id != not && on_line(g, at)).map(|(id, _)| id);
        let Some(br) = end_at(&before, cat, port, &[]) else {
            // Its end open: it goes with its main.
            if let Some(d) = main_in(&before, 0).and_then(|id| self.displaced(id))
                && let Some(Element::Component(c)) = s.model_mut().elements.get_mut(f)
            {
                c.at = P2(c.at.0 + d[0], c.at.1 + d[1]);
                c.offset = ((c.offset + d[2]) * 100.0).round() / 100.0;
            }
            return;
        };
        let Some(main) = main_in(&before, br.id) else { return };
        let (Some(id_end), Some(_)) = (self.now(s, cat, (br.id, br.at_end), port, &[]), s.model.elements.get(br.id)) else {
            if s.model.elements.get(br.id).is_some() {
                s.model_mut().elements.remove(f);
            }
            return;
        };
        // The main moved over or under its branch: the branch goes with it.
        if let (Some(d), Some(e)) = (self.displaced(main), end_of(&before, main, false))
            && let Some(n) = unit(cross(e.away, br.away))
            && dot(d, n).abs() > 0.01
            && self.unchanged(br.id)
        {
            self.shift(s, id_end.0, mul(n, dot(d, n)));
        }
        // The main, or its part the branch meets now, where the command split it.
        let Some(me) = end_of(&s.model, id_end.0, id_end.1) else { return };
        let mut mains = vec![main];
        mains.extend(runs(&s.model, cat, at).into_iter().map(|(id, _)| id).filter(|id| *id != main && *id != me.id));
        if s.model.elements.get(main).is_none() && mains.len() == 1 {
            return;
        }
        let made = mains.into_iter().filter(|id| s.model.elements.get(*id).is_some()).collect::<Vec<_>>();
        let made = made.into_iter().find_map(|id| tap(s, Category::DuctFitting, id, &me).ok());
        let m = s.model_mut();
        // The same tap, made again: it keeps its id and GUID.
        if let Some(e) = made.and_then(|new| m.elements.remove(new)) {
            m.elements.insert(f, e);
        } else {
            m.elements.remove(f);
        }
        self.ours.insert(f);
    }

    /// Where the run end `(id, at_end)`, at `port` before, is now: the same end, there still or moved whole; or the end of
    /// another run there (a run split). None where it was dragged off.
    fn now(&self, s: &Session, cat: &str, (id, at_end): (Id, bool), port: P3, not: &[(Id, bool)]) -> Option<(Id, bool)> {
        let there = |m: &Model| end_of(m, id, at_end).is_some_and(|e| len(sub(e.point, port)) <= JOINT);
        if self.shifted.contains_key(&id) || there(&s.model) {
            return Some((id, at_end));
        }
        if let Some(e) = end_at(&s.model, cat, port, not) {
            return Some((e.id, e.at_end));
        }
        // Moved whole by the command, whatever has been cut back at its ends since.
        let by = |end: bool| Some(sub(end_of(&self.after, id, end)?.point, end_of(&self.before, id, end)?.point));
        (len(sub(by(false)?, by(true)?)) <= JOINT).then_some((id, at_end))
    }

    /// Fitting `f` made again from where the runs it joined are now, those of them that didn't move brought to those that did
    /// where `gather`.
    fn refit(&mut self, s: &mut Session, f: Id, gather: bool) {
        let before = Arc::clone(&self.before);
        let Some(c) = component(&before, f) else { return };
        let Some(fc) = before.families.get(&c.family).map(|fam| fam.category) else { return };
        // The run end at each connector, as it was.
        let mut joined: Vec<(Id, bool)> = Vec::new();
        let mut at_ports: Vec<(&'static str, P3)> = Vec::new();
        for (cat, port, _) in ports(&before, c) {
            if let Some(e) = end_at(&before, cat, port, &joined) {
                joined.push((e.id, e.at_end));
                at_ports.push((cat, port));
            }
        }
        if joined.len() < 2 {
            self.rigid(s, f);
            return;
        }
        // Where each is now.
        let mut now: Vec<(Id, bool)> = Vec::new();
        let mut gone = false;
        for ((id, at_end), (cat, port)) in joined.iter().zip(&at_ports) {
            match self.now(s, cat, (*id, *at_end), *port, &now) {
                Some(e) => now.push(e),
                // The run is gone: the fitting stays, its end open.
                None if s.model.elements.get(*id).is_none() => return,
                None => gone = true,
            }
        }
        let centre = origin(&before, c);
        if gone {
            // Dragged off it: the fitting goes, and the runs still on it go on to where its joint was.
            let m = s.model_mut();
            m.elements.remove(f);
            for (id, at_end) in now {
                crate::run_props::put_end(m, id, at_end, centre);
            }
            return;
        }
        if gather {
            self.gather(s, &now);
        }
        let ends_now: Option<Vec<End>> = now.iter().map(|(id, at_end)| end_of(&s.model, *id, *at_end)).collect();
        let Some(ends_now) = ends_now else { return };
        let Some((order, at)) = node(&ends_now, c) else { return };
        // Tried on a copy of the runs: kept only if the fitting can be made.
        let kept: Vec<(Id, Option<Element>)> = now.iter().map(|(id, _)| (*id, s.model.elements.get(*id).cloned())).collect();
        let straight = matches!(ends_now.as_slice(), [a, b] if dot(a.away, b.away) < -STRAIGHT.to_radians().cos());
        {
            let m = s.model_mut();
            for e in &ends_now {
                // Two going straight on, each on its own line, side by side; else all at the one point.
                let to = if straight { add(e.point, mul(e.away, dot(sub(at, e.point), e.away))) } else { at };
                crate::run_props::put_end(m, e.id, e.at_end, to);
            }
        }
        let placed: Option<Vec<End>> = order.iter().map(|&i| now.get(i).and_then(|(id, at_end)| end_of(&s.model, *id, *at_end))).collect();
        let made = match placed.as_deref() {
            Some([a, b]) => joint(s, fc, a, b, c.family.contains(" Union ")),
            Some([a, b, br]) => tee_node(s, fc, a, b, br, at).map(Some),
            Some([a, b, x, y]) => cross_node(s, fc, a, b, x, y, at).map(Some),
            _ => Err(String::new()),
        };
        self.ours.insert(f);
        let m = s.model_mut();
        match made {
            Ok(Some(new)) => {
                // The same fitting, made again: it keeps its id and GUID.
                if let Some(e) = m.elements.remove(new) {
                    m.elements.insert(f, e);
                }
            }
            // They go straight on in one size now: no fitting.
            Ok(None) => {
                m.elements.remove(f);
            }
            Err(_) => {
                for (id, e) in kept {
                    if let Some(e) = e {
                        m.elements.insert(id, e);
                    }
                }
            }
        }
    }

    /// The runs of one joint that didn't move, brought to the line of one that did: one along its line as far over as it
    /// went, one across it as far as their lines miss each other.
    fn gather(&mut self, s: &mut Session, now: &[(Id, bool)]) {
        let Some((lead, d)) = now.iter().find_map(|e| Some((*e, self.displaced(e.0)?))) else { return };
        for (id, at_end) in now {
            if *id == lead.0 || self.displaced(*id).is_some() {
                continue;
            }
            let (Some(a), Some(b)) = (end_of(&s.model, lead.0, lead.1), end_of(&s.model, *id, *at_end)) else { continue };
            let c = dot(a.away, b.away);
            let by = if c.abs() > STRAIGHT.to_radians().cos() {
                sub(d, mul(b.away, dot(d, b.away)))
            } else {
                // From the nearest point of its line to the lead's.
                let w = sub(a.point, b.point);
                let den = 1.0 - c * c;
                let (da, db) = (dot(a.away, w), dot(b.away, w));
                let t = (c * db - da) / den;
                let u = (db - c * da) / den;
                sub(add(a.point, mul(a.away, t)), add(b.point, mul(b.away, u)))
            };
            if len(by) > 0.01 {
                self.shift(s, *id, by);
            }
        }
    }
}

/// Where ends `e` meet now and in what order a fitting takes them, as fitting `c` took them: two, the one it came from first;
/// three, the main's two (the one it came from first) then the branch; four, one run's two then the other's. None where their
/// lines don't meet.
fn node(e: &[End], c: &Component) -> Option<(Vec<usize>, P3)> {
    let x = match c.tilt {
        Some([x, _]) => x,
        None => {
            let a = c.angle.to_radians();
            [a.cos(), a.sin(), 0.0]
        }
    };
    // The end it came from: the one leaving most against its x.
    let first = |idx: &[usize]| idx.iter().copied().min_by(|i, j| dot(e[*i].away, x).total_cmp(&dot(e[*j].away, x)));
    let opposite = |i: usize, among: &[usize]| {
        among.iter().copied().filter(|j| *j != i).min_by(|p, q| dot(e[i].away, e[*p].away).total_cmp(&dot(e[i].away, e[*q].away)))
    };
    let all: Vec<usize> = (0..e.len()).collect();
    let order = match e.len() {
        2 => {
            let a = first(&all)?;
            vec![a, 1 - a]
        }
        3 => {
            // The main: the two most nearly opposite.
            let (i, j) = [(0, 1), (0, 2), (1, 2)]
                .into_iter()
                .min_by(|p, q| dot(e[p.0].away, e[p.1].away).total_cmp(&dot(e[q.0].away, e[q.1].away)))?;
            let a = first(&[i, j])?;
            let b = if a == i { j } else { i };
            vec![a, b, 3 - i - j]
        }
        4 => {
            let a = first(&all)?;
            let b = opposite(a, &all)?;
            let rest: Vec<usize> = all.iter().copied().filter(|k| *k != a && *k != b).collect();
            let (c0, c1) = (*rest.first()?, *rest.get(1)?);
            vec![a, b, c0, c1]
        }
        _ => return None,
    };
    // Where they meet: where the lines of the first and of the last cross; two going straight on, half way between their ends.
    let (p, q) = (&e[order[0]], &e[order[order.len() - 1]]);
    let (dp, dq) = (mul(p.away, -1.0), mul(q.away, -1.0));
    let w = sub(p.point, q.point);
    let (cc, d1, d2) = (dot(dp, dq), dot(dp, w), dot(dq, w));
    let den = 1.0 - cc * cc;
    if den < 1e-6 {
        // Parallel: straight on, the two lines one, or side by side as an offset transition joins them.
        return Some((order, mul(add(p.point, q.point), 0.5)));
    }
    let t = (cc * d2 - d1) / den;
    let u = (d2 - cc * d1) / den;
    let (a, b) = (add(p.point, mul(dp, t)), add(q.point, mul(dq, u)));
    if len(sub(a, b)) > JOINT {
        return None;
    }
    // The others meet there too.
    let at = mul(add(a, b), 0.5);
    let on_line = |k: &End| {
        let v = sub(at, k.point);
        len(sub(v, mul(k.away, dot(v, k.away)))) <= JOINT.max(1.0)
    };
    order.iter().all(|i| on_line(&e[*i])).then_some((order, at))
}
