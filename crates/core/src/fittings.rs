//! Fittings placed where runs meet, as Revit places them while a run is drawn: an elbow where two pipes, ducts or cable
//! trays turn, a transition (a reducer) where one goes on in another size, and a tee where one ends on the side of another.
//! Each takes its size from the runs it joins (a 150 mm pipe's elbow is 150 across; a 600 x 300 duct's is 600 by 300, and a
//! reducing one goes from the one size to the other), and the runs are cut back so the fitting fills the joint. A fitting is
//! a component of a family made for its shape and size (`Pipe Elbow Ø150 × 90°`), reused wherever the same one is needed, and
//! a pipe fitting carries a pipe connector at each end, so `network` runs through it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Category, Family, Form};
use crate::geom::P2;
use crate::model::{Component, Element, Id};

type P3 = [f64; 3];

/// The run categories that get fittings, each with its fittings' category.
pub fn category(run: &str) -> Option<Category> {
    match run {
        "pipe" => Some(Category::PipeFitting),
        "duct" => Some(Category::DuctFitting),
        "cabletray" => Some(Category::CableTrayFitting),
        _ => None,
    }
}

/// How near two ends are to be one joint, mm.
const JOINT: f64 = 1.0;
/// Below this turn two runs are taken to go straight on, degrees.
const STRAIGHT: f64 = 1.0;
/// Above this turn no elbow is made: the run doubles back.
const MAX_TURN: f64 = 150.0;
/// The share of a run's length one fitting may take, so there is room left for one at its other end.
const SHARE: f64 = 0.45;
/// Sides of a round section.
const SIDES: usize = 24;

/// A run's section as a fitting's end has it: `p` across in the fitting's plane, `q` square to it; round, both are its diameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub round: bool,
    pub p: f64,
    pub q: f64,
}

impl Section {
    /// Its largest size across.
    fn across(&self) -> f64 {
        self.p.max(self.q)
    }

    /// Its point at `k` of `n` round its edge, about its centre, along `u` (in the plane) and `v` (square to it).
    fn point(&self, k: usize, n: usize, c: P3, u: P3, v: P3) -> P3 {
        let a = std::f64::consts::TAU * k as f64 / n as f64 + if n == 4 { std::f64::consts::FRAC_PI_4 } else { 0.0 };
        let (mut x, mut y) = (a.cos(), a.sin());
        if !self.round {
            // Out to the rectangle's edge, its corners at 45°.
            let m = x.abs().max(y.abs());
            if m > 0.0 {
                (x, y) = (x / m, y / m);
            }
        }
        add(c, add(mul(u, x * self.p / 2.0), mul(v, y * self.q / 2.0)))
    }

    /// Its size as a name says it: `Ø150`, `600 x 300`.
    fn label(&self) -> String {
        if self.round { format!("Ø{}", num(self.p)) } else { format!("{} x {}", num(self.p), num(self.q)) }
    }

    fn lerp(&self, o: &Section, t: f64) -> Section {
        if t >= 1.0 {
            return *o;
        }
        Section { round: self.round, p: self.p + (o.p - self.p) * t, q: self.q + (o.q - self.q) * t }
    }
}

fn num(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0)
}

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: P3) -> Option<P3> {
    let l = len(a);
    (l > 1e-9 && l.is_finite()).then(|| mul(a, 1.0 / l))
}

/// The rings of sections, joined side to side and closed at both ends, as triangles facing out. Each ring goes round
/// counter-clockwise looking along the way the fitting runs.
fn skin(rings: &[Vec<P3>]) -> Vec<[P3; 3]> {
    let mut tris = Vec::new();
    let (Some(first), Some(last)) = (rings.first(), rings.last()) else { return tris };
    let n = first.len();
    for w in rings.windows(2) {
        if let [a, b] = w {
            for i in 0..n {
                let j = (i + 1) % n;
                tris.push([a[i], a[j], b[j]]);
                tris.push([a[i], b[j], b[i]]);
            }
        }
    }
    for i in 1..n.saturating_sub(1) {
        tris.push([first[0], first[i + 1], first[i]]);
        tris.push([last[0], last[i], last[i + 1]]);
    }
    tris
}

/// How many points round a ring joining `a` and `b`: four for two rectangles, else a round one's.
fn sides(a: &Section, b: &Section) -> usize {
    if !a.round && !b.round { 4 } else { SIDES }
}

/// An elbow in its own axes: the joint at the origin, its first run coming along x from the -x side and the other leaving
/// toward `turn` degrees off x, toward +y, its centre line an arc of `radius` between the two. Its section goes from `a` to
/// `b` along it; `p` lies in the xy plane, `q` along z. How far it reaches along each run from the joint is `reach`.
pub fn elbow(a: Section, b: Section, turn: f64, radius: f64) -> Vec<[P3; 3]> {
    let th = turn.to_radians();
    let t = reach(turn, radius);
    let segments = ((turn / 7.5).ceil() as usize).clamp(2, 24);
    let n = sides(&a, &b);
    let rings: Vec<Vec<P3>> = (0..=segments)
        .map(|k| {
            let s = k as f64 / segments as f64;
            let phi = th * s;
            let c = [-t + radius * phi.sin(), radius * (1.0 - phi.cos()), 0.0];
            let u = [-phi.sin(), phi.cos(), 0.0];
            let sec = a.lerp(&b, s);
            (0..n).map(|i| sec.point(i, n, c, u, [0.0, 0.0, 1.0])).collect()
        })
        .collect();
    skin(&rings)
}

/// How far from the joint an elbow turning `turn` degrees on `radius` reaches along each run.
pub fn reach(turn: f64, radius: f64) -> f64 {
    radius * (turn.to_radians() / 2.0).tan()
}

/// A transition in its own axes: along x from `-length / 2` to `length / 2`, its section going from `a` to `b`.
pub fn transition(a: Section, b: Section, length: f64) -> Vec<[P3; 3]> {
    let n = sides(&a, &b);
    let rings: Vec<Vec<P3>> = [(0.0, a), (1.0, b)]
        .iter()
        .map(|(s, sec)| (0..n).map(|i| sec.point(i, n, [length * (s - 0.5), 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])).collect())
        .collect();
    skin(&rings)
}

/// How long a transition from `a` to `b` is: its sides taper at 15°, and it is never shorter than 100 mm.
pub fn transition_length(a: &Section, b: &Section) -> f64 {
    let step = (a.p - b.p).abs().max((a.q - b.q).abs());
    (step / 2.0 / 15f64.to_radians().tan()).max(100.0)
}

/// A tee in its own axes: its main along x from `-half` to `half`, of section `main`, and its branch from the origin toward
/// `angle` degrees off x (toward +y), `branch_length` long, of section `branch`.
pub fn tee(main: Section, branch: Section, angle: f64, half: f64, branch_length: f64) -> Vec<[P3; 3]> {
    let n = sides(&main, &main);
    let ring = |sec: &Section, c: P3, u: P3, n: usize| -> Vec<P3> { (0..n).map(|i| sec.point(i, n, c, u, [0.0, 0.0, 1.0])).collect() };
    let mut tris = skin(&[ring(&main, [-half, 0.0, 0.0], [0.0, 1.0, 0.0], n), ring(&main, [half, 0.0, 0.0], [0.0, 1.0, 0.0], n)]);
    let b = angle.to_radians();
    let (d, u) = ([b.cos(), b.sin(), 0.0], [-b.sin(), b.cos(), 0.0]);
    let nb = sides(&branch, &branch);
    tris.extend(skin(&[ring(&branch, [0.0, 0.0, 0.0], u, nb), ring(&branch, mul(d, branch_length), u, nb)]));
    tris
}

/// How far a tee's main reaches each way from the joint, and its branch out from it.
pub fn tee_reach(main: &Section, branch: &Section, angle: f64) -> (f64, f64) {
    let (s, c) = (angle.to_radians().sin().abs().max(0.2), angle.to_radians().cos().abs());
    let collar = (main.across() * 0.25).max(25.0);
    (branch.p / 2.0 / s + main.p / 2.0 * c / s + collar, main.p / 2.0 / s + collar)
}

/// The radius an elbow of these sections turns on: a round one's one and a half times its diameter, a rectangular one's
/// its width in the plane it turns in.
pub fn radius(a: &Section, b: &Section) -> f64 {
    let p = a.p.max(b.p);
    if a.round && b.round { 1.5 * p } else { p }
}

/// A run's end, worked out: where its centre line ends, the way along it away from that end, its section's width axis and
/// sizes, and its element.
#[derive(Clone, Copy, Debug)]
struct End {
    id: Id,
    at_end: bool,
    point: P3,
    /// Away from the end, along the run.
    away: P3,
    length: f64,
    width_axis: P3,
    width: f64,
    depth: f64,
    round: bool,
}

impl End {
    /// Its section in a fitting whose plane has `normal`: its width lies in that plane unless its width axis is nearer the normal.
    fn section(&self, normal: P3) -> Section {
        if self.round {
            return Section { round: true, p: self.width, q: self.width };
        }
        let along_normal = dot(self.width_axis, normal).abs();
        let in_plane = len(cross(self.width_axis, normal));
        if along_normal > in_plane {
            Section { round: false, p: self.depth, q: self.width }
        } else {
            Section { round: false, p: self.width, q: self.depth }
        }
    }

    fn same_size(&self, o: &End) -> bool {
        self.round == o.round && (self.width - o.width).abs() < 0.01 && (self.depth - o.depth).abs() < 0.01
    }
}

/// A run's width axis, square to its line `d`: to its left, level; east for an upright one.
fn width_axis(d: P3) -> P3 {
    unit([-d[1], d[0], 0.0]).unwrap_or([1.0, 0.0, 0.0])
}

/// The runs of `category` whose bodies may reach `at`, from the model's lookup, each worked out.
fn runs(m: &crate::model::Model, category: &str, at: P3) -> Vec<(Id, crate::runs::Geom)> {
    crate::walls::RunsNear::new(m)
        .runs_near(P2(at[0], at[1]), at[2] - JOINT, at[2] + JOINT)
        .into_iter()
        .filter_map(|id| {
            let e = m.elements.get(id)?;
            (e.category() == category).then_some(())?;
            Some((id, m.run_geom(e)?))
        })
        .filter(|(_, g)| g.length() > JOINT)
        .collect()
}

fn ends(id: Id, g: &crate::runs::Geom) -> [End; 2] {
    let d = mul(sub(g.b, g.a), 1.0 / g.length());
    let e = |at_end: bool| End {
        id,
        at_end,
        point: if at_end { g.b } else { g.a },
        away: if at_end { mul(d, -1.0) } else { d },
        length: g.length(),
        width_axis: width_axis(d),
        width: g.width,
        depth: g.depth,
        round: g.round,
    };
    [e(false), e(true)]
}

/// Cuts run `id` back by `by` mm along its centre line at its start or its end, its height going with it.
fn trim(m: &mut crate::model::Model, id: Id, at_end: bool, by: f64) {
    let Some(g) = m.elements.get(id).and_then(|e| m.run_geom(e)) else { return };
    let t = by / g.length();
    let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) else { return };
    let (s, e) = (r.start, r.end);
    let (z0, z1) = (r.offset, r.end_offset.unwrap_or(r.offset));
    let h = |x: f64| (x * 100.0).round() / 100.0;
    if at_end {
        r.end = P2(e.0 + (s.0 - e.0) * t, e.1 + (s.1 - e.1) * t);
        if r.end_offset.is_some() {
            r.end_offset = Some(h(z1 + (z0 - z1) * t));
        }
    } else {
        r.start = P2(s.0 + (e.0 - s.0) * t, s.1 + (e.1 - s.1) * t);
        if r.end_offset.is_some() {
            r.offset = h(z0 + (z1 - z0) * t);
        }
    }
}

/// What placing fittings did: the fittings made, and why a joint got none.
#[derive(Default)]
pub struct Placed {
    pub fittings: Vec<Id>,
    pub notes: Vec<String>,
}

/// Places the fittings at the ends of runs `ids` (pipes, ducts or cable trays) where they meet runs of their category: an
/// elbow where two ends meet and turn, a transition where they go straight on in two sizes, and a tee where an end meets
/// another run along its length (which is split there). Runs already joined by a fitting are left as they are.
pub fn place(s: &mut Session, ids: &[Id]) -> Result<Placed, String> {
    let mut out = Placed::default();
    let mut queue: std::collections::VecDeque<Id> = ids.iter().copied().collect();
    let mut rounds = 0;
    while let Some(id) = queue.pop_front() {
        rounds += 1;
        if rounds > 10_000 {
            break;
        }
        // Where it crosses another at one height: a cross, and its part past the cross looked at again.
        let fitting_category = s.model.elements.get(id).and_then(|e| category(e.category()));
        if let Some(fc) = fitting_category
            && let Some((other, t, u)) = crossing(&s.model, id)
        {
            let pinned = [id, other].iter().any(|i| s.model.elements.guid(*i).is_some_and(|g| s.model.pinned.contains(&g)));
            if !pinned {
                match cross_at(s, fc, id, other, t, u) {
                    Ok((f, rest)) => {
                        out.fittings.push(f);
                        queue.push_front(rest);
                        queue.push_front(id);
                        continue;
                    }
                    Err(why) => out.notes.push(why),
                }
            }
        }
        for at_end in [false, true] {
            let m = &s.model;
            let Some(e) = m.elements.get(id) else { continue };
            let run_category = e.category();
            let Some(fitting_category) = category(run_category) else { continue };
            let Some(g) = m.run_geom(e) else { continue };
            let me = ends(id, &g)[usize::from(at_end)];
            let others = runs(m, run_category, me.point);
            let meeting: Vec<End> = others
                .iter()
                .filter(|(o, _)| *o != id)
                .flat_map(|(o, og)| ends(*o, og))
                .filter(|o| len(sub(o.point, me.point)) <= JOINT)
                .collect();
            let pinned =
                |m: &crate::model::Model, ids: &[Id]| ids.iter().any(|i| m.elements.guid(*i).is_some_and(|g| m.pinned.contains(&g)));
            match meeting.as_slice() {
                [other] => {
                    if pinned(m, &[id, other.id]) {
                        continue;
                    }
                    // The other run came first: the flow comes from it into this one.
                    match joint(s, fitting_category, other, &me) {
                        Ok(Some(f)) => out.fittings.push(f),
                        Ok(None) => {}
                        Err(why) => out.notes.push(why),
                    }
                }
                [] => {
                    // An end on another run's side: a tee.
                    let host = others.iter().filter(|(o, _)| *o != id).find_map(|(o, og)| on_side(*o, og, &me));
                    if let Some((host, along)) = host {
                        if pinned(m, &[id, host]) {
                            continue;
                        }
                        match branch(s, fitting_category, host, along, &me) {
                            Ok(f) => out.fittings.push(f),
                            Err(why) => out.notes.push(why),
                        }
                    }
                }
                _ => out.notes.push(format!("{id}: more than two runs meet at one end; no fitting placed there")),
            }
        }
    }
    Ok(out)
}

/// Run `host` split at `t` of its length: its first part keeps it, the rest is a new run of it, which is returned.
fn split(m: &mut crate::model::Model, host: Id, t: f64) -> Option<Id> {
    let mut rest = m.elements.get(host).cloned()?;
    let r = m.elements.get_mut(host).and_then(Element::run_mut)?;
    let (s0, e0, z0, z1) = (r.start, r.end, r.offset, r.end_offset);
    let mid = P2(s0.0 + (e0.0 - s0.0) * t, s0.1 + (e0.1 - s0.1) * t);
    r.end = mid;
    if let Some(z1) = z1 {
        r.end_offset = Some(z0 + (z1 - z0) * t);
    }
    let rr = rest.run_mut()?;
    rr.start = mid;
    if let Some(z1) = z1 {
        rr.offset = z0 + (z1 - z0) * t;
    }
    Some(m.insert(rest))
}

/// Where run `a` crosses another run of its category along both their lengths, at one height (their centre lines within
/// half the smaller section of each other), far enough from both their ends for a cross: the other run, and how far along
/// each from its start. None where it crosses none.
fn crossing(m: &crate::model::Model, a: Id) -> Option<(Id, f64, f64)> {
    let e = m.elements.get(a)?;
    let ga = m.run_geom(e)?;
    let category = e.category();
    let (lo, hi) = ga.z_span();
    let b = [ga.a[0].min(ga.b[0]), ga.a[1].min(ga.b[1]), ga.a[0].max(ga.b[0]), ga.a[1].max(ga.b[1])];
    let near = crate::walls::RunsNear::new(m).runs_near_box(b, ga.width / 2.0 + JOINT, lo, hi);
    let la = ga.length();
    let da = mul(sub(ga.b, ga.a), 1.0 / la);
    near.into_iter().filter(|o| *o != a).find_map(|o| {
        let oe = m.elements.get(o)?;
        (oe.category() == category).then_some(())?;
        let gb = m.run_geom(oe)?;
        let lb = gb.length();
        (lb > JOINT).then_some(())?;
        let db = mul(sub(gb.b, gb.a), 1.0 / lb);
        // The nearest points of the two centre lines.
        let w = sub(ga.a, gb.a);
        let (c, dd, ee) = (dot(da, db), dot(da, w), dot(db, w));
        let den = 1.0 - c * c;
        if den < 0.03 {
            return None;
        }
        let t = (c * ee - dd) / den;
        let u = (ee - c * dd) / den;
        let gap = len(sub(add(ga.a, mul(da, t)), add(gb.a, mul(db, u))));
        let reach = ga.depth.min(gb.depth).min(ga.width).min(gb.width) / 2.0;
        let margin_a = gb.width.max(gb.depth);
        let margin_b = ga.width.max(ga.depth);
        (gap <= reach.max(JOINT) && t > margin_a && t < la - margin_a && u > margin_b && u < lb - margin_b).then_some((o, t, u))
    })
}

/// A cross where run `a` crosses run `b`, `t` mm along `a` and `u` along `b`: both split there, each part cut back as far as
/// the cross reaches. The cross and the part of `a` past it, which may cross more.
fn cross_at(s: &mut Session, category: Category, a: Id, b: Id, t: f64, u: f64) -> Result<(Id, Id), String> {
    let m = &s.model;
    let geom = |id: Id| m.elements.get(id).and_then(|e| m.run_geom(e)).ok_or_else(|| format!("there's no run {id}"));
    let (ga, gb) = (geom(a)?, geom(b)?);
    let (la, lb) = (ga.length(), gb.length());
    let x = mul(sub(ga.b, ga.a), 1.0 / la);
    let at = add(ga.a, mul(x, t));
    let before = [a, b].map(|id| s.model.elements.get(id).cloned());
    let m = s.model_mut();
    let rest_a = split(m, a, t / la).ok_or_else(|| format!("{a} could not be split"))?;
    let rest_b = split(m, b, u / lb).ok_or_else(|| format!("{b} could not be split"))?;
    crate::run_props::put_end(m, b, true, at);
    crate::run_props::put_end(m, rest_b, false, at);
    let pieces = [(a, true), (rest_a, false), (b, true), (rest_b, false)];
    let found: Option<Vec<End>> = pieces.iter().map(|(id, e)| end_of(&s.model, *id, *e)).collect();
    let made = found.ok_or_else(|| format!("{a} and {b} could not be split")).and_then(|v| match v.as_slice() {
        [ea, eb, ec, ed] => cross_node(s, category, ea, eb, ec, ed, at),
        _ => Err(format!("{a} and {b} could not be split")),
    });
    match made {
        Ok(made) => Ok((made, rest_a)),
        Err(why) => {
            // Put back as they were: the parts taken away, the runs whole.
            let m = s.model_mut();
            m.elements.remove(rest_a);
            m.elements.remove(rest_b);
            for (id, e) in [a, b].into_iter().zip(before) {
                if let Some(e) = e {
                    m.elements.insert(id, e);
                }
            }
            Err(why)
        }
    }
}

/// A cross at `at` where ends `a` and `b` (one run's, going on through it) and `c` and `d` (the other's) meet there: each cut
/// back as far as the cross reaches.
fn cross_node(s: &mut Session, category: Category, a: &End, b: &End, c: &End, d: &End, at: P3) -> Result<Id, String> {
    let x = unit(sub(b.away, a.away)).ok_or_else(|| format!("{} and {} don't go on through each other", a.id, b.id))?;
    let y = unit(sub(d.away, c.away)).ok_or_else(|| format!("{} and {} don't go on through each other", c.id, d.id))?;
    let angle = dot(x, y).clamp(-1.0, 1.0).acos().to_degrees();
    if !(20.0..=160.0).contains(&angle) {
        return Err(format!("{} and {}: they cross at {angle:.0}°, too near along each other for a cross", a.id, c.id));
    }
    let z = unit(cross(x, y)).ok_or_else(|| format!("{} runs along {}", a.id, c.id))?;
    let (main, br) = (a.section(z), c.section(z));
    let angle = (angle * 100.0).round() / 100.0;
    let half = tee_reach(&main, &br, angle).0;
    let out = tee_reach(&br, &main, angle).0;
    if [a.length, b.length].iter().any(|l| l - half < JOINT) || [c.length, d.length].iter().any(|l| l - out < JOINT) {
        return Err(format!("{} and {}: too short where they cross for a cross of {}", a.id, c.id, main.label()));
    }
    let size = if main == br { main.label() } else { format!("{} - {}", main.label(), br.label()) };
    let name = format!("{} Cross {} × {}°", word(category), size, num(angle));
    let r = angle.to_radians();
    let (co, sn) = (r.cos(), r.sin());
    let ports = [
        ([-half, 0.0, 0.0], [-1.0, 0.0, 0.0], main),
        ([half, 0.0, 0.0], [1.0, 0.0, 0.0], main),
        ([-out * co, -out * sn, 0.0], [-co, -sn, 0.0], br),
        ([out * co, out * sn, 0.0], [co, sn, 0.0], br),
    ];
    let sizes = sizes_of(&main, &br);
    let mat = material(s, a.id);
    // A duct fitting has no cross of its own kind: it is a junction, as a tee is.
    let kind = if category == Category::DuctFitting { "tee" } else { "cross" };
    family(s, &name, category, kind, cross_mesh(main, br, angle, half, out), &mat, &sizes, &ports)?;
    let made = put(s, &name, a.id, at, x, z)?;
    let m = s.model_mut();
    trim(m, a.id, a.at_end, half);
    trim(m, b.id, b.at_end, half);
    trim(m, c.id, c.at_end, out);
    trim(m, d.id, d.at_end, out);
    Ok(made)
}

/// Run `id`'s end (its start, or with `at_end` its end), worked out.
fn end_of(m: &crate::model::Model, id: Id, at_end: bool) -> Option<End> {
    let g = m.elements.get(id).and_then(|e| m.run_geom(e))?;
    (g.length() > JOINT).then(|| ends(id, &g)[usize::from(at_end)])
}

/// A cross in its own axes: its main along x from `-half` to `half`, of section `main`, and its other run through the origin
/// toward `angle` degrees off x, from `-out` to `out`, of section `branch`.
pub fn cross_mesh(main: Section, branch: Section, angle: f64, half: f64, out: f64) -> Vec<[P3; 3]> {
    let n = sides(&main, &main);
    let ring = |sec: &Section, c: P3, u: P3, n: usize| -> Vec<P3> { (0..n).map(|i| sec.point(i, n, c, u, [0.0, 0.0, 1.0])).collect() };
    let mut tris = skin(&[ring(&main, [-half, 0.0, 0.0], [0.0, 1.0, 0.0], n), ring(&main, [half, 0.0, 0.0], [0.0, 1.0, 0.0], n)]);
    let b = angle.to_radians();
    let (d, u) = ([b.cos(), b.sin(), 0.0], [-b.sin(), b.cos(), 0.0]);
    let nb = sides(&branch, &branch);
    tris.extend(skin(&[ring(&branch, mul(d, -out), u, nb), ring(&branch, mul(d, out), u, nb)]));
    tris
}

/// Where end `me` meets run `host` along its length, if it does: how far along the host from its start, mm. It meets it
/// where its point lies within the host's section and far enough from the host's ends for a tee.
fn on_side(host: Id, g: &crate::runs::Geom, me: &End) -> Option<(Id, f64)> {
    let l = g.length();
    let d = mul(sub(g.b, g.a), 1.0 / l);
    let along = dot(sub(me.point, g.a), d);
    let foot = add(g.a, mul(d, along));
    let off = sub(me.point, foot);
    let reach = g.width.max(g.depth) / 2.0 + JOINT;
    let margin = me.width.max(me.depth);
    (len(off) <= reach && along > margin && along < l - margin).then_some((host, along))
}

/// The world axes of a fitting whose own x is `x` and whose own z is `z`, turned so its z is as near up as it can be
/// (mirrored when that flips it), and the angle and tilt a component of it takes.
fn axes(x: P3, z: P3) -> (f64, Option<[P3; 2]>, bool) {
    let (z, mirrored) = if z[2] < -1e-9 { (mul(z, -1.0), true) } else { (z, false) };
    if (z[2] - 1.0).abs() < 1e-9 && x[2].abs() < 1e-9 {
        return (x[1].atan2(x[0]).to_degrees(), None, mirrored);
    }
    (0.0, Some([x, z]), mirrored)
}

/// The family `name` of `category` and kind made of `tris` in `material`, its sizes as its parameters and, for a pipe
/// fitting, a pipe connector at each of `ports` (where, the way out, the size). Made the first time it's needed.
#[allow(clippy::too_many_arguments)]
fn family(
    s: &mut Session,
    name: &str,
    category: Category,
    kind: &str,
    tris: Vec<[P3; 3]>,
    material: &str,
    sizes: &[(&str, f64)],
    ports: &[(P3, P3, Section)],
) -> Result<(), String> {
    if s.model.families.contains_key(name) {
        return Ok(());
    }
    let r = |v: P3| v.map(|x| (x * 1000.0).round() / 1000.0 + 0.0);
    let tris: Vec<[P3; 3]> = tris.into_iter().map(|t| t.map(r)).collect();
    let word = |w: &str| s.model.language.word(w).to_string();
    let parameters: Vec<Value> = sizes.iter().map(|(n, v)| json!({"name": word(n), "value": (v * 100.0).round() / 100.0})).collect();
    let h = |x: f64| (x * 100.0).round() / 100.0;
    let connectors: Vec<Value> = ports
        .iter()
        .map(|(at, way, sec)| match category {
            Category::PipeFitting => json!({"kind": "pipe", "at": r(*at), "direction": r(*way), "size": h(sec.p)}),
            Category::DuctFitting if sec.round => json!({"kind": "duct", "at": r(*at), "direction": r(*way), "size": h(sec.p)}),
            Category::DuctFitting => json!({"kind": "duct", "at": r(*at), "direction": r(*way), "size": h(sec.p), "height": h(sec.q)}),
            _ => json!({"kind": "cabletray", "at": r(*at), "direction": r(*way), "size": h(sec.p), "height": h(sec.q)}),
        })
        .collect();
    let mut f: Family = serde_json::from_value(json!({
        "category": category,
        "kind": kind,
        "parameters": parameters,
        "types": {"Standard": {}},
        "connectors": connectors,
    }))
    .map_err(|e| format!("fitting `{name}`: {e}"))?;
    f.forms = vec![Form { mesh: Arc::new(tris), material: material.to_string(), ..Form::default() }];
    let m = s.model_mut();
    m.families.insert(name.to_string(), f);
    m.adopt_materials();
    Ok(())
}

/// Places a component of family `name` with its origin at `at` and its axes `x` and `z`, on the level of run `run`.
fn put(s: &mut Session, name: &str, run: Id, at: P3, x: P3, z: P3) -> Result<Id, String> {
    let m = &s.model;
    let level = m.elements.get(run).and_then(Element::run).map(|r| r.level).ok_or_else(|| format!("there's no run {run}"))?;
    let (angle, tilt, mirrored) = axes(x, z);
    let offset = ((at[2] - m.elevation(level)) * 100.0).round() / 100.0;
    let c = Component {
        tilt,
        adaptive: None,
        family: name.to_string(),
        type_name: "Standard".into(),
        level,
        at: P2(at[0], at[1]),
        angle,
        offset,
        mirrored,
        params: BTreeMap::new(),
        host: None,
        panel: None,
    };
    Ok(s.model_mut().insert(Element::Component(c)))
}

/// The word a fitting's family name starts with for its category.
fn word(category: Category) -> &'static str {
    match category {
        Category::PipeFitting => "Pipe",
        Category::DuctFitting => "Duct",
        _ => "Cable Tray",
    }
}

fn material(s: &Session, id: Id) -> String {
    let m = &s.model;
    m.elements.get(id).and_then(|e| m.run_type(e)).map(|t| t.material.clone()).unwrap_or_default()
}

/// The fitting where `from`'s end and `to`'s meet: an elbow where they turn, a transition where they go straight on in two
/// sizes, none where they go straight on in one. The runs are cut back by as much as the fitting reaches.
fn joint(s: &mut Session, category: Category, from: &End, to: &End) -> Result<Option<Id>, String> {
    let x = mul(from.away, -1.0);
    let b = to.away;
    let turn = dot(x, b).clamp(-1.0, 1.0).acos().to_degrees();
    let at = to.point;
    if turn < STRAIGHT {
        if from.same_size(to) {
            return Ok(None);
        }
        // Its own y along the first run's width, so its z is that run's depth.
        let z = unit(cross(x, from.width_axis)).unwrap_or([0.0, 0.0, 1.0]);
        let (a, bs) = (from.section(z), to.section(z));
        let length = transition_length(&a, &bs);
        if length / 2.0 > SHARE * from.length || length / 2.0 > SHARE * to.length {
            return Err(format!("{} and {}: too short for a transition from {} to {}", from.id, to.id, a.label(), bs.label()));
        }
        let name = format!("{} Transition {} - {}", word(category), a.label(), bs.label());
        let ports = [([-length / 2.0, 0.0, 0.0], [-1.0, 0.0, 0.0], a), ([length / 2.0, 0.0, 0.0], [1.0, 0.0, 0.0], bs)];
        let sizes = sizes_of(&a, &bs);
        let mat = material(s, from.id);
        family(s, &name, category, "transition", transition(a, bs, length), &mat, &sizes, &ports)?;
        let made = put(s, &name, from.id, at, x, z)?;
        let m = s.model_mut();
        trim(m, from.id, from.at_end, length / 2.0);
        trim(m, to.id, to.at_end, length / 2.0);
        return Ok(Some(made));
    }
    if turn > MAX_TURN {
        return Err(format!("{} and {}: they turn {turn:.0}°, more than an elbow does", from.id, to.id));
    }
    let Some(z) = unit(cross(x, b)) else { return Ok(None) };
    let (a, bs) = (from.section(z), to.section(z));
    let turn = (turn * 100.0).round() / 100.0;
    let mut r = radius(&a, &bs);
    let most = SHARE * from.length.min(to.length);
    if reach(turn, r) > most {
        r = most / (turn.to_radians() / 2.0).tan();
        if r < a.p.max(bs.p) / 2.0 * 1.01 {
            return Err(format!("{} and {}: too short for an elbow of {}", from.id, to.id, a.label()));
        }
    }
    let r = (r * 100.0).round() / 100.0;
    let t = reach(turn, r);
    let size = if a == bs { a.label() } else { format!("{} - {}", a.label(), bs.label()) };
    let name = format!("{} Elbow {} × {}° R{}", word(category), size, num(turn), num(r));
    let th = turn.to_radians();
    let ports = [([-t, 0.0, 0.0], [-1.0, 0.0, 0.0], a), ([t * th.cos(), t * th.sin(), 0.0], [th.cos(), th.sin(), 0.0], bs)];
    let sizes = sizes_of(&a, &bs);
    let mat = material(s, from.id);
    family(s, &name, category, "bend", elbow(a, bs, turn, r), &mat, &sizes, &ports)?;
    let made = put(s, &name, from.id, at, x, z)?;
    let m = s.model_mut();
    trim(m, from.id, from.at_end, t);
    trim(m, to.id, to.at_end, t);
    Ok(Some(made))
}

/// A fitting's sizes as its parameters: a round one's diameter, a rectangular one's width and depth; a reducing one's at
/// both ends.
fn sizes_of(a: &Section, b: &Section) -> Vec<(&'static str, f64)> {
    let mut v = if a.round { vec![("Diameter", a.p)] } else { vec![("Width", a.p), ("Depth", a.q)] };
    if a != b {
        v.extend(if b.round { vec![("Diameter 2", b.p)] } else { vec![("Width 2", b.p), ("Depth 2", b.q)] });
    }
    v
}

/// A tee where end `me` meets run `host`, `along` mm from its start: the host is split there into two runs, each cut back
/// from the joint as far as the tee's main reaches, and the branch as far as its branch does.
fn branch(s: &mut Session, category: Category, host: Id, along: f64, me: &End) -> Result<Id, String> {
    let m = &s.model;
    let g = m.elements.get(host).and_then(|e| m.run_geom(e)).ok_or_else(|| format!("there's no run {host}"))?;
    let l = g.length();
    let x = mul(sub(g.b, g.a), 1.0 / l);
    let at = add(g.a, mul(x, along));
    let angle = dot(x, me.away).clamp(-1.0, 1.0).acos().to_degrees();
    if !(20.0..=160.0).contains(&angle) {
        return Err(format!("{}: it meets {host} at {angle:.0}°, too near along it for a tee", me.id));
    }
    let before = [host, me.id].map(|id| s.model.elements.get(id).cloned());
    let m = s.model_mut();
    let rest = split(m, host, along / l).ok_or_else(|| format!("{host} could not be split"))?;
    // The branch's end brought onto the host's centre line.
    crate::run_props::put_end(m, me.id, me.at_end, at);
    let found = (end_of(&s.model, host, true), end_of(&s.model, rest, false), end_of(&s.model, me.id, me.at_end));
    let made = match found {
        (Some(a), Some(b), Some(br)) => tee_node(s, category, &a, &b, &br, at),
        _ => Err(format!("{}: too short where it meets {host} for a tee", me.id)),
    };
    made.inspect_err(|_| {
        let m = s.model_mut();
        m.elements.remove(rest);
        for (id, e) in [host, me.id].into_iter().zip(before) {
            if let Some(e) = e {
                m.elements.insert(id, e);
            }
        }
    })
}

/// A tee at `at` where ends `a` and `b` (the main, going on through it) and `br` (the branch) meet there: each cut back as far
/// as the tee reaches.
fn tee_node(s: &mut Session, category: Category, a: &End, b: &End, br: &End, at: P3) -> Result<Id, String> {
    let x = unit(sub(b.away, a.away)).ok_or_else(|| format!("{} and {} don't go on through each other", a.id, b.id))?;
    let angle = dot(x, br.away).clamp(-1.0, 1.0).acos().to_degrees();
    if !(20.0..=160.0).contains(&angle) {
        return Err(format!("{}: it meets {} at {angle:.0}°, too near along it for a tee", br.id, a.id));
    }
    let z = unit(cross(x, br.away)).ok_or_else(|| format!("{}: it runs along {}", br.id, a.id))?;
    let (main, bs) = (a.section(z), br.section(z));
    let angle = (angle * 100.0).round() / 100.0;
    let (half, out) = tee_reach(&main, &bs, angle);
    if a.length - half < JOINT || b.length - half < JOINT || out > SHARE * 2.0 * br.length {
        return Err(format!("{}: too short where it meets {} for a tee of {}", br.id, a.id, main.label()));
    }
    let size = if main == bs { main.label() } else { format!("{} - {}", main.label(), bs.label()) };
    let name = format!("{} Tee {} × {}°", word(category), size, num(angle));
    let r = angle.to_radians();
    let ports = [
        ([-half, 0.0, 0.0], [-1.0, 0.0, 0.0], main),
        ([half, 0.0, 0.0], [1.0, 0.0, 0.0], main),
        ([out * r.cos(), out * r.sin(), 0.0], [r.cos(), r.sin(), 0.0], bs),
    ];
    let sizes = sizes_of(&main, &bs);
    let mat = material(s, a.id);
    family(s, &name, category, "tee", tee(main, bs, angle, half, out), &mat, &sizes, &ports)?;
    let made = put(s, &name, a.id, at, x, z)?;
    let m = s.model_mut();
    trim(m, a.id, a.at_end, half);
    trim(m, b.id, b.at_end, half);
    trim(m, br.id, br.at_end, out);
    Ok(made)
}

/// Whether family `name` is a fitting this module made: `Pipe Elbow …`, `Duct Transition …`, `Cable Tray Tee …`, `… Cross …`.
pub fn made_here(name: &str) -> bool {
    ["Pipe ", "Duct ", "Cable Tray "]
        .iter()
        .filter_map(|w| name.strip_prefix(w))
        .any(|rest| ["Elbow ", "Transition ", "Tee ", "Cross "].iter().any(|k| rest.starts_with(k)))
}

/// How far from a fitting's insertion point its ends may be, mm: past the biggest one's reach.
const FITTING_REACH: f64 = 20000.0;

/// The fittings made here, on `level`, with a connector at `p` (within a millimetre), in `m`.
fn fittings_at(m: &crate::model::Model, level: crate::ids::Guid, p: P3) -> Vec<Id> {
    m.lookup()
        .components_near(level, P2(p[0], p[1]), FITTING_REACH)
        .into_iter()
        .filter(|id| {
            let Some(Element::Component(c)) = m.elements.get(*id) else { return false };
            made_here(&c.family) && m.component_connectors(c).iter().any(|(_, at, _)| at.is_some_and(|q| len(sub(q, p)) <= JOINT))
        })
        .collect()
}

/// The runs' fittings following what the command did to them, as Revit's do: a fitting at an end of a run the command changed
/// (resized, moved, turned, its other end dragged) is made again from where its runs are now, the same element, sized from
/// them; one whose run's end was dragged off it is taken away, the runs it joined that stayed going on to where it was.
pub(crate) fn follow(s: &mut Session, before: &crate::model::Model) -> Result<(), String> {
    // The elements the command changed, also when it changed the library (a run resized to a type made for it).
    let crate::ids::Changed::Ids(changed) = s.model.elements.changed_since(&before.elements) else { return Ok(()) };
    let mut fits = std::collections::BTreeSet::new();
    for id in &changed {
        let Some(old) = before.elements.get(*id) else { continue };
        if category(old.category()).is_none() || s.model.elements.get(*id) == Some(old) {
            continue;
        }
        let (Some(g), Some(r)) = (before.run_geom(old), old.run()) else { continue };
        for p in [g.a, g.b] {
            fits.extend(fittings_at(before, r.level, p));
        }
    }
    for f in fits {
        // One the command changed or took away itself is as the command left it.
        if s.model.elements.get(f) == before.elements.get(f) {
            refit(s, before, f);
        }
    }
    Ok(())
}

/// Fitting `f` made again from where the runs it joined in `before` are now ([`follow`]).
fn refit(s: &mut Session, before: &crate::model::Model, f: Id) {
    let Some(Element::Component(c)) = before.elements.get(f) else { return };
    let Some(fc) = before.families.get(&c.family).map(|fam| fam.category) else { return };
    let run_category = match fc {
        Category::PipeFitting => "pipe",
        Category::DuctFitting => "duct",
        Category::CableTrayFitting => "cabletray",
        _ => return,
    };
    let ports: Vec<P3> = before.component_connectors(c).into_iter().filter_map(|(_, at, _)| at).collect();
    // The run end at each port, as it was.
    let mut joined: Vec<(Id, bool, P3)> = Vec::new();
    for port in &ports {
        let found = runs(before, run_category, *port)
            .into_iter()
            .flat_map(|(id, g)| ends(id, &g))
            .find(|e| len(sub(e.point, *port)) <= JOINT && !joined.iter().any(|(j, at_end, _)| *j == e.id && *at_end == e.at_end));
        if let Some(e) = found {
            joined.push((e.id, e.at_end, *port));
        }
    }
    if joined.len() < 2 {
        return;
    }
    // Where each is now: the same end where it was, or another run's end there (a run split), or the run moved whole with it.
    let mut now: Vec<(Id, bool)> = Vec::new();
    let mut gone = false;
    for (id, at_end, port) in &joined {
        let here = |m: &crate::model::Model, id: Id, at_end: bool| end_of(m, id, at_end).is_some_and(|e| len(sub(e.point, *port)) <= JOINT);
        if here(&s.model, *id, *at_end) {
            now.push((*id, *at_end));
            continue;
        }
        let other = runs(&s.model, run_category, *port)
            .into_iter()
            .flat_map(|(id, g)| ends(id, &g))
            .find(|e| len(sub(e.point, *port)) <= JOINT && !now.contains(&(e.id, e.at_end)));
        if let Some(e) = other {
            now.push((e.id, e.at_end));
            continue;
        }
        let (Some(old), Some(new)) = (end_of(before, *id, *at_end), end_of(&s.model, *id, *at_end)) else {
            // The run is gone: the fitting stays, its end open.
            return;
        };
        let (old_far, new_far) = (end_of(before, *id, !*at_end), end_of(&s.model, *id, !*at_end));
        let whole = old_far.zip(new_far).is_some_and(|(a, b)| len(sub(sub(b.point, a.point), sub(new.point, old.point))) <= JOINT);
        if whole {
            now.push((*id, *at_end));
        } else {
            gone = true;
        }
    }
    let centre = [c.at.0, c.at.1, before.elevation(c.level) + c.offset];
    if gone {
        // Dragged off it: the fitting goes, and the runs still on it go on to where its joint was.
        let m = s.model_mut();
        m.elements.remove(f);
        for (id, at_end) in now {
            crate::run_props::put_end(m, id, at_end, centre);
        }
        return;
    }
    let ends_now: Option<Vec<End>> = now.iter().map(|(id, at_end)| end_of(&s.model, *id, *at_end)).collect();
    let Some(ends_now) = ends_now else { return };
    let Some((order, at)) = node(&ends_now, c) else { return };
    // Tried on a copy of the runs: kept only if the fitting can be made.
    let kept: Vec<(Id, Option<Element>)> = now.iter().map(|(id, _)| (*id, s.model.elements.get(*id).cloned())).collect();
    {
        let m = s.model_mut();
        for (id, at_end) in &now {
            crate::run_props::put_end(m, *id, *at_end, at);
        }
    }
    let placed: Option<Vec<End>> = order.iter().map(|&i| now.get(i).and_then(|(id, at_end)| end_of(&s.model, *id, *at_end))).collect();
    let made = match placed.as_deref() {
        Some([a, b]) => joint(s, fc, a, b),
        Some([a, b, br]) => tee_node(s, fc, a, b, br, at).map(Some),
        Some([a, b, x, y]) => cross_node(s, fc, a, b, x, y, at).map(Some),
        _ => Err(String::new()),
    };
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
        // Parallel: straight on, the two lines one.
        let off = sub(w, mul(dq, dot(w, dq)));
        return (len(off) <= JOINT).then(|| (order, mul(add(p.point, q.point), 0.5)));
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

/// A pipe's, a duct's or a cable tray's fitting, accessory or inline equipment placed by hand (`component` with `on_run`) where
/// its kind of run is under `at`: on that run's centre line, at its height, turned along it (and `angle` more), and of its
/// size, a type of the family whose sizing parameters (the ones its connector's size and height name) are the run's, made
/// after the type asked for when the family has none. Params as they were where no run is there.
pub fn on_run(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::family::Expr;
    let mut out = p.clone();
    if let Some(o) = out.as_object_mut() {
        o.remove("on_run");
    }
    let m = &s.model;
    let Some(name) = p.get("family").and_then(Value::as_str) else { return Ok(out) };
    let Some(fam) = m.families.get(name) else { return Ok(out) };
    let Some(k) = fam.connectors.iter().find(|k| k.kind.sectioned()) else { return Ok(out) };
    let Some(run_category) = k.kind.run_category() else { return Ok(out) };
    let at = p.get("at").and_then(Value::as_array).and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
    let Some(at) = at.filter(|q| q.0.is_finite() && q.1.is_finite()) else { return Ok(out) };
    let big = crate::model::MAX_COORD;
    // The run under it: the nearest whose section it is in.
    let mut best: Option<(f64, Id, crate::runs::Geom, f64)> = None;
    for id in crate::walls::RunsNear::new(m).runs_near(at, -big, big) {
        let Some(e) = m.elements.get(id).filter(|e| e.category() == run_category) else { continue };
        let Some(g) = m.run_geom(e) else { continue };
        let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
        let l2 = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
        if l2 < 1.0 {
            continue;
        }
        let t = (((at.0 - a.0) * (b.0 - a.0) + (at.1 - a.1) * (b.1 - a.1)) / l2).clamp(0.0, 1.0);
        let d = P2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t).dist(at);
        if d <= g.width / 2.0 + JOINT && best.as_ref().is_none_or(|(bd, ..)| d < *bd) {
            best = Some((d, id, g, t));
        }
    }
    let Some((_, rid, g, t)) = best else { return Ok(out) };
    let Some(level) = m.elements.get(rid).and_then(Element::run).map(|r| r.level) else { return Ok(out) };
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
    // Its size: the parameters its connector's size and height are, set to the run's.
    let named = |e: &Option<Expr>| match e {
        Some(Expr::Formula(f)) => fam.parameters.iter().find(|q| q.name == f.trim()),
        _ => None,
    };
    let want: Vec<(&crate::family::Parameter, f64)> = match (named(&k.size), named(&k.height)) {
        (Some(w), Some(d)) if !g.round => vec![(w, g.width), (w, g.width), (d, g.depth)],
        (Some(w), None) if g.round => vec![(w, g.width)],
        _ => Vec::new(),
    };
    if want.is_empty() {
        return Ok(out);
    }
    let mut instance = serde_json::Map::new();
    let mut by_type: Vec<(String, f64)> = Vec::new();
    for (q, v) in want {
        if q.instance {
            instance.insert(q.name.clone(), json!(h(v)));
        } else if !by_type.iter().any(|(n, _)| *n == q.name) {
            by_type.push((q.name.clone(), h(v)));
        }
    }
    if !instance.is_empty() {
        let mut params = out.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
        params.extend(instance);
        out["params"] = Value::Object(params);
    }
    if by_type.is_empty() {
        return Ok(out);
    }
    let default_of = |n: &str| fam.parameters.iter().find(|q| q.name == n).and_then(|q| q.value.as_f64());
    let value_in = |values: &BTreeMap<String, Value>, n: &str| values.get(n).and_then(Value::as_f64).or_else(|| default_of(n));
    let fits = |values: &BTreeMap<String, Value>| by_type.iter().all(|(n, v)| value_in(values, n).is_some_and(|x| (x - v).abs() < 0.01));
    if let Some((t, _)) = fam.types.iter().find(|(_, values)| fits(values)) {
        out["type"] = json!(t);
        return Ok(out);
    }
    if fam.types.len() >= crate::family::MAX_TYPES {
        return Ok(out);
    }
    let asked = p.get("type").and_then(Value::as_str).filter(|t| fam.types.contains_key(*t));
    let mut values =
        asked.or_else(|| fam.types.keys().next().map(String::as_str)).and_then(|t| fam.types.get(t)).cloned().unwrap_or_default();
    for (n, v) in &by_type {
        values.insert(n.clone(), json!(v));
    }
    let label = if g.round { format!("Ø{}", num(g.width)) } else { format!("{} x {}", num(g.width), num(g.depth)) };
    let mut type_name = label.clone();
    let mut n = 2;
    while fam.types.contains_key(&type_name) {
        type_name = format!("{label} ({n})");
        n += 1;
    }
    if let Some(f) = s.model_mut().families.get_mut(name) {
        f.types.insert(type_name.clone(), values);
    }
    out["type"] = json!(type_name);
    Ok(out)
}
