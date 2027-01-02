//! Fittings placed where runs meet, as Revit places them while a run is drawn: an elbow where two pipes, ducts or cable
//! trays turn, a transition (a reducer) where one goes on in another size, and a tee where one ends on the side of another.
//! Each takes its size from the runs it joins (a 150 mm pipe's elbow is 150 across; a 600 x 300 duct's is 600 by 300, and a
//! reducing one goes from the one size to the other), and the runs are cut back so the fitting fills the joint. A fitting is
//! a component of a family made for its shape and size (`Pipe Elbow Ø150 × 90°`), reused wherever the same one is needed, and
//! a pipe fitting carries a pipe connector at each end, so `network` runs through it.

mod follow;
mod join;
mod tap;

pub(crate) use tap::is_tap;

pub(crate) use follow::{follow, retaper};
pub(crate) use join::{join, on_run};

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
        "conduit" => Some(Category::ConduitFitting),
        _ => None,
    }
}

/// How near two ends are to be one joint, mm.
const JOINT: f64 = 1.0;
/// How far apart the two ends in a union stand, mm.
const UNION_GAP: f64 = 4.0;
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
    /// Itself `t` mm bigger all round.
    fn grown(&self, t: f64) -> Section {
        Section { p: self.p + 2.0 * t, q: self.q + 2.0 * t, ..*self }
    }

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

/// A transition in its own axes: along x from `-length / 2` to `length / 2`, its section going from `a` to `b`, whose middle
/// is `offset` (along y and z) from `a`'s: none, its sides taper alike; half the difference of the sizes, one side is flat.
pub fn transition(a: Section, b: Section, length: f64, offset: (f64, f64)) -> Vec<[P3; 3]> {
    let n = sides(&a, &b);
    let rings: Vec<Vec<P3>> = [(-0.5, a), (0.5, b)]
        .iter()
        .map(|(s, sec)| {
            let c = [length * s, offset.0 * s, offset.1 * s];
            (0..n).map(|i| sec.point(i, n, c, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])).collect()
        })
        .collect();
    skin(&rings)
}

/// How far a transition's side that slopes most goes in or out, from `a` to `b` with its middle `offset` off `a`'s.
fn transition_step(a: &Section, b: &Section, offset: (f64, f64)) -> f64 {
    (offset.0.abs() + (a.p - b.p).abs() / 2.0).max(offset.1.abs() + (a.q - b.q).abs() / 2.0)
}

/// How long a transition from `a` to `b` is: its sides taper at 15°, and it is never shorter than 100 mm.
pub fn transition_length(a: &Section, b: &Section, offset: (f64, f64)) -> f64 {
    (transition_step(a, b, offset) / 15f64.to_radians().tan()).max(100.0)
}

/// Which side of a transition is flat, seen along the way its run is drawn: its left or right, its top or bottom. Neither,
/// its sides taper alike (centred).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Taper {
    /// 1 left, -1 right, 0 centred.
    pub side: f64,
    /// 1 top, -1 bottom, 0 centred.
    pub rise: f64,
}

/// What a branch gets where it meets the side of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Branch {
    /// A duct's, a tap on the main's side, the main whole, where the branch fits that side; else a tee.
    #[default]
    Auto,
    Tap,
    Tee,
}

/// How fittings are placed: how a transition tapers (none: as its runs' ends stand) and what a branch gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    pub taper: Option<Taper>,
    pub branch: Branch,
    /// Two of one size going straight on get a union between them; else nothing.
    pub unions: bool,
}

impl Options {
    /// Read from a command's `taper` and `branch`.
    pub fn read(taper: Option<&str>, branch: Option<&str>) -> Result<Options, String> {
        let taper = taper.map(Taper::read).transpose()?;
        let branch = match branch {
            None | Some("auto") => Branch::Auto,
            Some("tap") => Branch::Tap,
            Some("tee") => Branch::Tee,
            Some(o) => return Err(format!("`branch` is auto, tap (on the main's side, the main whole) or tee, not `{o}`")),
        };
        Ok(Options { taper, branch, unions: false })
    }
}

impl Taper {
    pub fn read(text: &str) -> Result<Taper, String> {
        let mut t = Taper::default();
        for w in text.split(['-', ' ']).filter(|w| !w.is_empty()) {
            match w {
                "left" => t.side = 1.0,
                "right" => t.side = -1.0,
                "top" => t.rise = 1.0,
                "bottom" => t.rise = -1.0,
                "center" | "centre" => {}
                _ => {
                    return Err(format!(
                        "`taper` is the side a transition keeps flat: center, left, right, top or bottom, or two as top-left; not `{text}`"
                    ));
                }
            }
        }
        Ok(t)
    }

    /// How far a run of size `to` stands from one of size `from` (widths and depths) with this side flat, along the way `d`
    /// they run.
    fn offset(&self, d: P3, from: (f64, f64), to: (f64, f64)) -> P3 {
        let left = width_axis(d);
        let up = cross(d, left);
        add(mul(left, self.side * (from.0 - to.0) / 2.0), mul(up, self.rise * (from.1 - to.1) / 2.0))
    }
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
        self.round == o.round && (self.width - o.width).abs() < 0.01 && (self.size().1 - o.size().1).abs() < 0.01
    }

    /// Its width and its depth, a round one's diameter both.
    fn size(&self) -> (f64, f64) {
        if self.round { (self.width, self.width) } else { (self.width, self.depth) }
    }

    /// Whether its line is level.
    fn level(&self) -> bool {
        self.away[2].abs() < 1e-6
    }

    /// Whether end `o` is at this one to be joined: at the same point; or, two going straight on, side by side as far as their
    /// sizes differ (one side of both flush); or, both level, over it by less than half their depth.
    fn meets(&self, o: &End) -> bool {
        let d = sub(o.point, self.point);
        if len(d) <= JOINT {
            return true;
        }
        let ((w, h), (ow, oh)) = (self.size(), o.size());
        // Level ones, one over the other by less than half their depth, are hung by their tops, or are meant to meet.
        let level = self.level() && o.level();
        let dw = (w - ow).abs() / 2.0 + JOINT;
        let dh = if level { h.max(oh) / 2.0 + JOINT } else { (h - oh).abs() / 2.0 + JOINT };
        if dot(self.away, o.away) < -STRAIGHT.to_radians().cos() {
            let up = cross(self.away, self.width_axis);
            return dot(d, self.away).abs() <= JOINT && dot(d, self.width_axis).abs() <= dw && dot(d, up).abs() <= dh;
        }
        level && d[0].hypot(d[1]) <= JOINT && d[2].abs() <= dh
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
        width_axis: g.across(),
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

/// Runs `ids` moved by `d`, whole.
fn nudge(m: &mut crate::model::Model, ids: impl IntoIterator<Item = Id>, d: P3) {
    let h = |x: f64| (x * 100.0).round() / 100.0;
    for id in ids {
        if let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) {
            r.start = P2(r.start.0 + d[0], r.start.1 + d[1]);
            r.end = P2(r.end.0 + d[0], r.end.1 + d[1]);
            r.offset = h(r.offset + d[2]);
            r.end_offset = r.end_offset.map(|z| h(z + d[2]));
        }
    }
}

/// Whether any of `ids` is pinned.
fn pinned(m: &crate::model::Model, ids: &[Id]) -> bool {
    ids.iter().any(|i| m.elements.guid(*i).is_some_and(|g| m.pinned.contains(&g)))
}

/// What placing fittings did: the fittings made, and why a joint got none.
#[derive(Default)]
pub struct Placed {
    pub fittings: Vec<Id>,
    pub notes: Vec<String>,
}

/// Places the fittings at the ends of runs `ids` (pipes, ducts or cable trays) where they meet runs of their category: an
/// elbow where two ends meet and turn, a transition where they go straight on in two sizes, and a tee where an end meets
/// another run along its length (which is split there), or, for a duct, a tap on that run's side, which stays whole; and the
/// same where another run's end meets one of these along it. Runs already joined by a fitting are left as they are. `ids`,
/// drawn together, move together where one has to move to meet what it joins.
pub fn place(s: &mut Session, ids: &[Id], o: &Options) -> Result<Placed, String> {
    let mut out = Placed::default();
    let mut group: Vec<Id> = ids.to_vec();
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
            && !pinned(&s.model, &[id, other])
        {
            // A smaller duct through a bigger one's sides: a tap on each, the bigger one whole.
            if fc == Category::DuctFitting
                && o.branch != Branch::Tee
                && let Some((taps, rest, of)) = tap::through(s, fc, (id, t), (other, u))
            {
                out.fittings.extend(taps);
                if of == id {
                    group.push(rest);
                    queue.push_front(rest);
                }
                queue.push_front(id);
                continue;
            }
            // Brought to the other's height whole, never one end of it.
            if let Some((a, b)) = end_of(&s.model, id, false).zip(end_of(&s.model, other, false)).filter(|(a, b)| a.level() && b.level()) {
                let dz = b.point[2] - a.point[2];
                if dz.abs() > 0.01 {
                    nudge(s.model_mut(), group.iter().copied(), [0.0, 0.0, dz]);
                }
            }
            match cross_at(s, fc, id, other, t, u) {
                Ok((f, rest)) => {
                    out.fittings.push(f);
                    group.push(rest);
                    queue.push_front(rest);
                    queue.push_front(id);
                    continue;
                }
                Err(why) => out.notes.push(why),
            }
        }
        for at_end in [false, true] {
            let m = &s.model;
            let Some(e) = m.elements.get(id) else { continue };
            let run_category = e.category();
            let Some(fitting_category) = category(run_category) else { continue };
            let Some(g) = m.run_geom(e) else { continue };
            let me = ends(id, &g)[usize::from(at_end)];
            if e.run().is_some_and(|r| !joints_at(m, r.level, me.point).is_empty()) {
                continue;
            }
            let others = runs(m, run_category, me.point);
            let meeting: Vec<End> =
                others.iter().filter(|(o, _)| *o != id).flat_map(|(o, og)| ends(*o, og)).filter(|o| me.meets(o)).collect();
            match meeting.as_slice() {
                [other] => {
                    if pinned(m, &[id, other.id]) {
                        continue;
                    }
                    // Which way it is moved to meet it: as the taper asked puts it, or, where they turn, to its height.
                    let straight = dot(me.away, other.away) < -STRAIGHT.to_radians().cos();
                    let gap = sub(other.point, me.point);
                    let by = if straight && !me.same_size(other) {
                        o.taper.map(|t| {
                            let d = if me.at_end { mul(me.away, -1.0) } else { me.away };
                            add(gap, t.offset(d, other.size(), me.size()))
                        })
                    } else {
                        (me.level() && gap[2].abs() > 0.01).then_some([0.0, 0.0, gap[2]])
                    };
                    if let Some(by) = by
                        && !group.contains(&other.id)
                    {
                        nudge(s.model_mut(), group.iter().copied(), by);
                    }
                    let Some(me) = end_of(&s.model, id, at_end) else { continue };
                    // The other run came first: the flow comes from it into this one.
                    match joint(s, fitting_category, other, &me, o.unions) {
                        Ok(Some(f)) => out.fittings.push(f),
                        Ok(None) => {}
                        Err(why) => out.notes.push(why),
                    }
                }
                [] => {
                    // An end on another run's side: a tap or a tee.
                    let host = others.iter().filter(|(o, _)| *o != id).find_map(|(o, og)| on_side(*o, og, &me));
                    if let Some((host, _)) = host {
                        if pinned(m, &[id, host]) {
                            continue;
                        }
                        match branch_off(s, fitting_category, host, &me, o, &group) {
                            Ok((f, _)) => out.fittings.push(f),
                            Err(why) => out.notes.push(why),
                        }
                    }
                }
                _ => out.notes.push(format!("{id}: more than two runs meet at one end; no fitting placed there")),
            }
        }
        // The ends of others on its own side: it was drawn past branches already there.
        let Some(e) = s.model.elements.get(id) else { continue };
        let (Some(fc), Some(g), run_category) = (category(e.category()), s.model.run_geom(e), e.category()) else { continue };
        for end in ends_on(&s.model, id, &g, run_category) {
            let Some(me) = end_of(&s.model, end.0, end.1) else { continue };
            let Some((g, l)) = s.model.elements.get(id).and_then(|e| Some((s.model.run_geom(e)?, e.run()?.level))) else { break };
            if on_side(id, &g, &me).is_none() || pinned(&s.model, &[id, me.id]) || !joints_at(&s.model, l, me.point).is_empty() {
                continue;
            }
            let moved = [me.id];
            match branch_off(s, fc, id, &me, o, &moved) {
                Ok((f, rest)) => {
                    out.fittings.push(f);
                    if let Some(rest) = rest {
                        group.push(rest);
                        queue.push_back(rest);
                    }
                }
                Err(why) => out.notes.push(why),
            }
        }
    }
    Ok(out)
}

/// Whether one fitting is at an end of run `a` and at an end of run `b`.
pub(crate) fn share_one(m: &crate::model::Model, a: Id, b: Id) -> bool {
    let at = |id: Id| -> Vec<Id> {
        let Some((r, g)) = m.elements.get(id).and_then(|e| Some((e.run()?, m.run_geom(e)?))) else { return Vec::new() };
        [g.a, g.b].into_iter().flat_map(|p| joints_at(m, r.level, p)).collect()
    };
    let of_b = at(b);
    at(a).iter().any(|f| of_b.contains(f))
}

/// The systems component `c` is on, by the runs at its connectors, in alphabetical order; none, it is on none.
pub(crate) fn systems_at(m: &crate::model::Model, c: &Component) -> Option<String> {
    m.families.get(&c.family)?.connectors.iter().any(|k| k.kind.sectioned()).then_some(())?;
    let index = m.wall_index();
    let mut found = std::collections::BTreeSet::new();
    for (cat, p, _) in follow::ports(m, c) {
        for id in index.runs_near(P2(p[0], p[1]), p[2] - JOINT, p[2] + JOINT) {
            let Some(e) = m.elements.get(id).filter(|e| e.category() == cat) else { continue };
            let Some(system) = e.run().map(|r| r.system.as_str()).filter(|s| !s.is_empty()) else { continue };
            if m.run_geom(e).is_some_and(|g| [g.a, g.b].iter().any(|q| len(sub(*q, p)) <= JOINT)) {
                found.insert(system);
            }
        }
    }
    (!found.is_empty()).then(|| found.into_iter().collect::<Vec<_>>().join(", "))
}

/// The systems the project's pipes, ducts, cable trays and conduits are on, by name.
pub fn systems(m: &crate::model::Model) -> std::collections::BTreeSet<String> {
    m.elements
        .iter()
        .filter(|(_, e)| crate::run_props::sectioned(e.category()))
        .filter_map(|(_, e)| e.run().map(|r| &r.system).filter(|s| !s.is_empty()))
        .cloned()
        .collect()
}

/// Runs `ids` of no system put on the one of the runs their fittings join them to, as Revit's go on in the system they are
/// drawn from.
pub(crate) fn inherit_system(s: &mut Session, ids: &[Id]) {
    for _ in 0..2 {
        for id in ids {
            let m = &s.model;
            let Some(r) = m.elements.get(*id).and_then(Element::run).filter(|r| r.system.is_empty()) else { continue };
            let Some(g) = m.elements.get(*id).and_then(|e| m.run_geom(e)) else { continue };
            let found = [g.a, g.b].into_iter().flat_map(|p| joints_at(m, r.level, p)).find_map(|f| match m.elements.get(f) {
                Some(Element::Component(c)) => tap::main_of(m, f).map(|r| r.system.clone()).filter(|s| !s.is_empty()).or_else(|| {
                    follow::ports(m, c).into_iter().find_map(|(cat, p, _)| {
                        runs(m, cat, p)
                            .into_iter()
                            .filter(|(_, g)| [g.a, g.b].iter().any(|q| len(sub(*q, p)) <= JOINT))
                            .find_map(|(o, _)| m.elements.get(o)?.run().map(|r| r.system.clone()).filter(|s| !s.is_empty()))
                    })
                }),
                _ => None,
            });
            if let Some(system) = found
                && let Some(r) = s.model_mut().elements.get_mut(*id).and_then(Element::run_mut)
            {
                r.system = system;
            }
        }
    }
}

/// The ends of other runs of `run_category` on run `id`'s side, joined to no other run: which run, and whether its end.
fn ends_on(m: &crate::model::Model, id: Id, g: &crate::runs::Geom, run_category: &str) -> Vec<(Id, bool)> {
    let (lo, hi) = g.z_span();
    let b = [g.a[0].min(g.b[0]), g.a[1].min(g.b[1]), g.a[0].max(g.b[0]), g.a[1].max(g.b[1])];
    let mut out = Vec::new();
    for o in crate::walls::RunsNear::new(m).runs_near_box(b, g.width / 2.0 + JOINT, lo, hi) {
        let Some(e) = m.elements.get(o).filter(|e| o != id && e.category() == run_category) else { continue };
        let Some(og) = m.run_geom(e).filter(|g| g.length() > JOINT) else { continue };
        for me in ends(o, &og) {
            let free = || {
                !runs(m, run_category, me.point)
                    .iter()
                    .filter(|(k, _)| *k != o && *k != id)
                    .any(|(k, kg)| ends(*k, kg).iter().any(|x| me.meets(x)))
            };
            if on_side(id, g, &me).is_some() && free() {
                out.push((o, me.at_end));
            }
        }
    }
    out
}

/// The fitting where end `me` meets run `host` along its length: for a duct, a tap on its side unless a tee is asked for or
/// it doesn't fit there, the host whole; else a tee, the host split, `group` (the runs drawn with `me`) brought to the host's
/// height first. With a tee, the host's part past it.
fn branch_off(s: &mut Session, fc: Category, host: Id, me: &End, o: &Options, group: &[Id]) -> Result<(Id, Option<Id>), String> {
    if fc == Category::DuctFitting && o.branch != Branch::Tee {
        match tap::tap(s, fc, host, me) {
            Ok(f) => return Ok((f, None)),
            Err(why) if o.branch == Branch::Tap => return Err(why),
            Err(_) => {}
        }
    }
    let g = s.model.elements.get(host).and_then(|e| s.model.run_geom(e)).ok_or_else(|| format!("there's no run {host}"))?;
    let (_, along) = on_side(host, &g, me).ok_or_else(|| format!("{}: it doesn't meet {host} along its side", me.id))?;
    let margin = me.width.max(me.depth);
    if along <= margin || along >= g.length() - margin {
        return Err(format!("{}: it meets {host} too near its end for a tee", me.id));
    }
    let dz = g.a[2] - me.point[2];
    if me.level() && (g.b[2] - g.a[2]).abs() < 1e-6 && dz.abs() > 0.01 && !group.contains(&host) {
        nudge(s.model_mut(), group.iter().copied(), [0.0, 0.0, dz]);
    }
    let me = end_of(&s.model, me.id, me.at_end).ok_or_else(|| format!("there's no run {}", me.id))?;
    branch(s, fc, host, along, &me).map(|(f, rest)| (f, Some(rest)))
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
    let mut name = format!("{} Cross {} × {}°", word(category), size, num(angle));
    let tray = tray_of(&s.model, a).filter(|_| opens(a, x, z) == crate::trays::Open::Z);
    name.push_str(&tray_suffix(&tray));
    let mesh = match &tray {
        Some(t) => crate::trays::branched(t, (main.p, main.q), (br.p, br.q), angle, half, out, true),
        None => cross_mesh(main, br, angle, half, out),
    };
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
    family(s, &name, category, kind, mesh, &mat, &sizes, &ports)?;
    let name = wrapped(s, name, &[a.id, b.id, c.id, d.id], |t| cross_mesh(main.grown(t), br.grown(t), angle, half, out));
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
/// where its point lies within the host's section and between the host's ends.
fn on_side(host: Id, g: &crate::runs::Geom, me: &End) -> Option<(Id, f64)> {
    let l = g.length();
    let d = mul(sub(g.b, g.a), 1.0 / l);
    let along = dot(sub(me.point, g.a), d);
    let foot = add(g.a, mul(d, along));
    let off = sub(me.point, foot);
    let margin = me.width / 2.0 + JOINT;
    let within = if g.round {
        len(off) <= g.width / 2.0 + JOINT
    } else {
        let w = g.across();
        dot(off, w).abs() <= g.width / 2.0 + JOINT && dot(off, cross(d, w)).abs() <= g.depth / 2.0 + JOINT
    };
    let across = dot(me.away, d).abs() < 20f64.to_radians().cos();
    (within && across && along > margin && along < l - margin).then_some((host, along))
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
            Category::ConduitFitting => json!({"kind": "conduit", "at": r(*at), "direction": r(*way), "size": h(sec.p)}),
            _ => json!({"kind": "cabletray", "at": r(*at), "direction": r(*way), "size": h(sec.p), "height": h(sec.q)}),
        })
        .collect();
    let mut f: Family = serde_json::from_value(json!({
        "category": category,
        // A coupling is only pipes' and ducts': the others' says none.
        "kind": category.kinds().iter().any(|(k, _)| *k == kind).then_some(kind),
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
        made: None,
    };
    Ok(s.model_mut().insert(Element::Component(c)))
}

/// The word a fitting's family name starts with for its category.
fn word(category: Category) -> &'static str {
    match category {
        Category::PipeFitting => "Pipe",
        Category::ConduitFitting => "Conduit",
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
fn joint(s: &mut Session, category: Category, from: &End, to: &End, unions: bool) -> Result<Option<Id>, String> {
    let x = mul(from.away, -1.0);
    let b = to.away;
    let turn = dot(x, b).clamp(-1.0, 1.0).acos().to_degrees();
    let at = to.point;
    if turn < STRAIGHT {
        // Its own y along the first run's width, so its z is that run's depth.
        let z = unit(cross(x, from.width_axis)).unwrap_or([0.0, 0.0, 1.0]);
        let y = cross(z, x);
        let gap = sub(to.point, from.point);
        let h = |v: f64| if v.abs() < 0.05 { 0.0 } else { (v * 100.0).round() / 100.0 };
        let (along, offset) = (dot(gap, x), (h(dot(gap, y)), h(dot(gap, z))));
        if from.same_size(to) && offset == (0.0, 0.0) {
            return if unions { union(s, category, from, to, x, z).map(Some) } else { Ok(None) };
        }
        let (a, bs) = (from.section(z), to.section(z));
        let mut length = transition_length(&a, &bs, offset);
        // Short runs: steeper, up to 30°.
        let most = (2.0 * SHARE * from.length.min(to.length) * 100.0).floor() / 100.0;
        if length > most {
            length = most;
            if length < (transition_step(&a, &bs, offset) / 30f64.to_radians().tan()).max(50.0) {
                return Err(format!("{} and {}: too short for a transition from {} to {}", from.id, to.id, a.label(), bs.label()));
            }
        }
        let mut name = format!("{} Transition {} - {}", word(category), a.label(), bs.label());
        if offset != (0.0, 0.0) {
            name = format!("{name} offset {}, {}", num(offset.0), num(offset.1));
        }
        if length < transition_length(&a, &bs, offset) {
            name = format!("{name} L{}", num(length));
        }
        let tray = tray_of(&s.model, from);
        name.push_str(&tray_suffix(&tray));
        let mesh = match &tray {
            Some(t) => {
                let open = opens(from, x, z);
                name.push_str(open_word(open));
                crate::trays::transition(t, (a.p, a.q), (bs.p, bs.q), length, offset, open)
            }
            None => transition(a, bs, length, offset),
        };
        let (oy, oz) = (offset.0 / 2.0, offset.1 / 2.0);
        let ports = [([-length / 2.0, -oy, -oz], [-1.0, 0.0, 0.0], a), ([length / 2.0, oy, oz], [1.0, 0.0, 0.0], bs)];
        let at = mul(add(from.point, to.point), 0.5);
        let sizes = sizes_of(&a, &bs);
        let mat = material(s, from.id);
        family(s, &name, category, "transition", mesh, &mat, &sizes, &ports)?;
        let name = wrapped(s, name, &[from.id, to.id], |t| transition(a.grown(t), bs.grown(t), length, offset));
        let made = put(s, &name, from.id, at, x, z)?;
        let m = s.model_mut();
        trim(m, from.id, from.at_end, (length - along) / 2.0);
        trim(m, to.id, to.at_end, (length - along) / 2.0);
        return Ok(Some(made));
    }
    if turn > MAX_TURN {
        return Err(format!("{} and {}: they turn {turn:.0}°, more than an elbow does", from.id, to.id));
    }
    let Some(z) = unit(cross(x, b)) else { return Ok(None) };
    let (a, bs) = (from.section(z), to.section(z));
    let turn = (turn * 100.0).round() / 100.0;
    // A conduit is bent wide, for its wires to be pulled through.
    let wide = if category == Category::ConduitFitting { 4.0 } else { 1.0 };
    let mut r = radius(&a, &bs) * wide;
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
    let mut name = format!("{} Elbow {} × {}° R{}", word(category), size, num(turn), num(r));
    let tray = tray_of(&s.model, from);
    name.push_str(&tray_suffix(&tray));
    let mesh = match &tray {
        Some(tr) => {
            let open = opens(from, x, z);
            name.push_str(open_word(open));
            // A riser past it is turned to open the way the elbow does.
            if to.away[0].hypot(to.away[1]) < 1e-6 && open != crate::trays::Open::Z {
                let out = mul(x, if open == crate::trays::Open::Y(true) { -1.0 } else { 1.0 });
                turn_riser(s.model_mut(), to.id, out);
            }
            crate::trays::elbow(tr, (a.p, a.q), (bs.p, bs.q), turn, r, open)
        }
        None => elbow(a, bs, turn, r),
    };
    let th = turn.to_radians();
    let ports = [([-t, 0.0, 0.0], [-1.0, 0.0, 0.0], a), ([t * th.cos(), t * th.sin(), 0.0], [th.cos(), th.sin(), 0.0], bs)];
    let sizes = sizes_of(&a, &bs);
    let mat = material(s, from.id);
    family(s, &name, category, "bend", mesh, &mat, &sizes, &ports)?;
    let name = wrapped(s, name, &[from.id, to.id], |t| elbow(a.grown(t), bs.grown(t), turn, r));
    let made = put(s, &name, from.id, at, x, z)?;
    let m = s.model_mut();
    trim(m, from.id, from.at_end, t);
    trim(m, to.id, to.at_end, t);
    Ok(Some(made))
}

/// What joins two ends of one size that go straight on, along `x` with their depth along `z`: a coupling's sleeve on pipes, a pair
/// of flanges on ducts, a splice plate on each side of a cable tray. The ends stand [`UNION_GAP`] apart in it.
fn union(s: &mut Session, category: Category, from: &End, to: &End, x: P3, z: P3) -> Result<Id, String> {
    let a = from.section(z);
    if from.length.min(to.length) < 4.0 * UNION_GAP {
        return Err(format!("{} and {}: too short for a union", from.id, to.id));
    }
    let sleeve = |length: f64, t: f64| transition(a.grown(t), a.grown(t), length, (0.0, 0.0));
    let (length, t) = match category {
        Category::PipeFitting | Category::ConduitFitting => ((a.p * 1.2).clamp(30.0, 300.0), (a.p * 0.08).clamp(2.0, 12.0)),
        Category::DuctFitting => (20.0, 25.0),
        _ => (200.0, 3.0),
    };
    let mesh = match category {
        Category::PipeFitting | Category::DuctFitting | Category::ConduitFitting => sleeve(length, t),
        _ => {
            let plate = Section { round: false, p: t, q: (a.q - 10.0).max(5.0) };
            let across = (a.p + t) / 2.0;
            let one = transition(plate, plate, length, (0.0, 0.0));
            [-across, across].into_iter().flat_map(|y| one.iter().map(move |f| f.map(|p| add(p, [0.0, y, 0.0])))).collect()
        }
    };
    let name = format!("{} Union {}", word(category), a.label());
    let half = UNION_GAP / 2.0;
    let ports = [([-half, 0.0, 0.0], [-1.0, 0.0, 0.0], a), ([half, 0.0, 0.0], [1.0, 0.0, 0.0], a)];
    let mat = material(s, from.id);
    family(s, &name, category, "coupling", mesh, &mat, &sizes_of(&a, &a), &ports)?;
    let name = wrapped(s, name, &[from.id, to.id], |i| sleeve(length, t.max(i)));
    let along = dot(sub(to.point, from.point), x);
    let made = put(s, &name, from.id, mul(add(from.point, to.point), 0.5), x, z)?;
    let m = s.model_mut();
    trim(m, from.id, from.at_end, (UNION_GAP - along) / 2.0);
    trim(m, to.id, to.at_end, (UNION_GAP - along) / 2.0);
    Ok(made)
}

/// Fitting family `name` inside insulation as thick as the thinnest of runs `ids`, `outer` its shape grown by as much all round:
/// the name of the family that is so; `name` itself where one of them has none.
fn wrapped(s: &mut Session, name: String, ids: &[Id], outer: impl FnOnce(f64) -> Vec<[P3; 3]>) -> String {
    let theirs: Option<Vec<crate::model::Insulation>> =
        ids.iter().map(|id| s.model.run_of(*id)?.insulation.clone().filter(|i| i.thickness > 0.0)).collect();
    let Some(ins) = theirs.and_then(|t| t.into_iter().min_by(|a, b| a.thickness.total_cmp(&b.thickness))) else { return name };
    let new = format!(
        "{name} Insulation {}{}",
        num(ins.thickness),
        if ins.material.is_empty() { String::new() } else { format!(" {}", ins.material) }
    );
    if !s.model.families.contains_key(&new)
        && let Some(mut f) = s.model.families.get(&name).cloned()
    {
        let r = |v: P3| v.map(|x| (x * 1000.0).round() / 1000.0 + 0.0);
        let mesh = Arc::new(outer(ins.thickness).into_iter().map(|t| t.map(r)).collect());
        f.forms.push(Form { mesh, material: ins.material, ..Form::default() });
        // A family of its own in the library.
        let m = s.model_mut();
        m.families.insert(new.clone(), f);
        m.adopt_materials();
    }
    new
}

/// The shape of the cable tray the run of `e` is, for its fittings to be of; none for another run or a plain box.
fn tray_of(m: &crate::model::Model, e: &End) -> Option<crate::trays::Tray> {
    m.elements.get(e.id).and_then(|x| m.run_type(x)).and_then(|t| t.tray)
}

/// Which way a tray's fitting out of its plane opens, in its name: two of one size opening opposite ways are two shapes.
fn open_word(o: crate::trays::Open) -> &'static str {
    match o {
        crate::trays::Open::Z => "",
        crate::trays::Open::Y(true) => " Inside",
        crate::trays::Open::Y(false) => " Outside",
    }
}

/// Upright run `id` turned so its depth goes toward `way`, where it is turned that way or the opposite.
fn turn_riser(m: &mut crate::model::Model, id: Id, way: P3) {
    let Some(r) = m.elements.get_mut(id).and_then(Element::run_mut) else { return };
    // Its width runs a quarter turn back from its depth.
    let want = (way[1].atan2(way[0]).to_degrees() - 90.0).rem_euclid(360.0);
    let apart = (want - r.angle).rem_euclid(360.0);
    if (apart - 180.0).abs() < 1.0 {
        r.angle = (want * 100.0).round() / 100.0;
    }
}

/// What a tray's fitting says after its size: its kind, and its rungs' spacing where that isn't the usual.
fn tray_suffix(tray: &Option<crate::trays::Tray>) -> String {
    let Some(t) = tray else { return String::new() };
    let usual = crate::trays::Tray::new(t.kind);
    let mut out = format!(" {}", t.kind.label());
    if (t.spacing, t.thickness) != (usual.spacing, usual.thickness) {
        out = format!("{out} {} t{}", num(t.spacing), num(t.thickness));
    }
    out
}

/// Which way a tray's fitting opens in its own axes, `x` along the first run and `z` its normal: up its z, level; turning up or
/// down, along its y, toward which way up lies.
fn opens(e: &End, x: P3, z: P3) -> crate::trays::Open {
    let s = e.section(z);
    if (s.p - e.width).abs() < 1e-9 && dot(e.width_axis, z).abs() < 0.5 {
        return crate::trays::Open::Z;
    }
    let y = cross(z, x);
    let up = end_up(e, x);
    crate::trays::Open::Y(dot(up, y) > 0.0)
}

/// The way end `e`'s trough opens: up out of a level run's; an upright one's, the way its depth goes.
fn end_up(e: &End, x: P3) -> P3 {
    let w = e.width_axis;
    if x[0].hypot(x[1]) < 1e-6 {
        return [-w[1], w[0], 0.0];
    }
    let up = cross(x, w);
    if up[2] < 0.0 { mul(up, -1.0) } else { up }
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
/// from the joint as far as the tee's main reaches, and the branch as far as its branch does. The tee, and the host's part
/// past it.
fn branch(s: &mut Session, category: Category, host: Id, along: f64, me: &End) -> Result<(Id, Id), String> {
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
    made.map(|f| (f, rest)).inspect_err(|_| {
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
    let mut name = format!("{} Tee {} × {}°", word(category), size, num(angle));
    let tray = tray_of(&s.model, a).filter(|_| opens(a, x, z) == crate::trays::Open::Z);
    name.push_str(&tray_suffix(&tray));
    let mesh = match &tray {
        Some(t) => crate::trays::branched(t, (main.p, main.q), (bs.p, bs.q), angle, half, out, false),
        None => tee(main, bs, angle, half, out),
    };
    let r = angle.to_radians();
    let ports = [
        ([-half, 0.0, 0.0], [-1.0, 0.0, 0.0], main),
        ([half, 0.0, 0.0], [1.0, 0.0, 0.0], main),
        ([out * r.cos(), out * r.sin(), 0.0], [r.cos(), r.sin(), 0.0], bs),
    ];
    let sizes = sizes_of(&main, &bs);
    let mat = material(s, a.id);
    family(s, &name, category, "tee", mesh, &mat, &sizes, &ports)?;
    let name = wrapped(s, name, &[a.id, b.id, br.id], |t| tee(main.grown(t), bs.grown(t), angle, half, out));
    let made = put(s, &name, a.id, at, x, z)?;
    let m = s.model_mut();
    trim(m, a.id, a.at_end, half);
    trim(m, b.id, b.at_end, half);
    trim(m, br.id, br.at_end, out);
    Ok(made)
}

/// Whether family `name` is a fitting this module made: `Pipe Elbow …`, `Duct Transition …`, `Cable Tray Tee …`, `… Cross …`, `Pipe Union …`.
pub fn made_here(name: &str) -> bool {
    ["Pipe ", "Duct ", "Cable Tray ", "Conduit "]
        .iter()
        .filter_map(|w| name.strip_prefix(w))
        .any(|rest| ["Elbow ", "Transition ", "Tee ", "Cross ", "Tap ", "Union "].iter().any(|k| rest.starts_with(k)))
}

/// How far from a fitting's insertion point its ends may be, mm: past the biggest one's reach.
const FITTING_REACH: f64 = 20000.0;

/// Whether component `c` is a fitting or an accessory of runs, made here or placed by hand.
fn is_fitting(m: &crate::model::Model, c: &Component) -> bool {
    c.made.is_none()
        && m.families.get(&c.family).is_some_and(|f| {
            matches!(
                f.category,
                Category::PipeFitting
                    | Category::PipeAccessory
                    | Category::DuctFitting
                    | Category::CableTrayFitting
                    | Category::ConduitFitting
            )
        })
}

/// The fittings and accessories on `level` with a connector at `p` (within a millimetre), in `m`.
fn joints_at(m: &crate::model::Model, level: crate::ids::Guid, p: P3) -> Vec<Id> {
    m.lookup()
        .components_near(level, P2(p[0], p[1]), FITTING_REACH)
        .into_iter()
        .filter(|id| {
            let Some(Element::Component(c)) = m.elements.get(*id) else { return false };
            is_fitting(m, c) && m.component_connectors(c).iter().any(|(_, at, _)| at.is_some_and(|q| len(sub(q, p)) <= JOINT))
        })
        .collect()
}
