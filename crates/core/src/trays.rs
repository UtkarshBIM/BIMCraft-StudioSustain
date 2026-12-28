//! Cable trays with their real shape: a ladder tray (two side rails and the rungs between them) and a perforated tray (a
//! slotted base between two flanks with a lip). A run's type says which it is ([`crate::model::RunType::tray`]); one that says
//! nothing is the plain box its size makes. The same shapes follow a path: a straight run's, an elbow's arc, a transition's
//! taper, a tee's and a cross's branches, so the fittings (`fittings.rs`) are of the trays they join. What a plan draws of
//! one, and what IFC writes, come from here too.

use bimcraft_i18n::ui_msg;
use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::runs::{Geom, Swept};
use crate::view3d::{P3, add, mul};

/// What a cable tray is made as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Two side rails with rungs across.
    Ladder,
    /// A sheet folded up: a base with rows of slots, a flank each side.
    Perforated,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ladder" => Some(Kind::Ladder),
            "perforated" => Some(Kind::Perforated),
            _ => None,
        }
    }

    /// How it is said: in a command, a file and a fitting's name.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Ladder => "ladder",
            Kind::Perforated => "perforated",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Ladder => ui_msg!("Ladder"),
            Kind::Perforated => ui_msg!("Perforated"),
        }
    }
}

/// A cable tray type's shape, beside its width and depth.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tray {
    pub kind: Kind,
    /// From rung to rung, or from slot to slot, along the tray, mm.
    pub spacing: f64,
    /// The sheet's thickness, mm.
    pub thickness: f64,
}

/// How a rung's section is, along the tray and up, mm.
const RUNG: (f64, f64) = (30.0, 20.0);
/// How far a ladder's rail is folded in at its top and bottom, and a perforated tray's flank at its top, mm.
const FLANGE: f64 = 20.0;
const LIP: f64 = 10.0;
/// About how wide each row of slots takes across a base, and a slot in it, mm.
const ROW: f64 = 60.0;
const SLOT: f64 = 14.0;
/// The most rungs, or slots along, one run is drawn with: a longer one's are further apart.
const MAX_RUNGS: usize = 400;
const MAX_SLOTS: usize = 100;

impl Tray {
    pub fn new(kind: Kind) -> Tray {
        Tray { kind, spacing: if kind == Kind::Ladder { 300.0 } else { 100.0 }, thickness: if kind == Kind::Ladder { 2.0 } else { 1.5 } }
    }

    /// Why a type `width` by `depth` can't be one, if it can't.
    pub fn check(&self, who: &str, category: &str, width: f64, depth: f64, round: bool) -> Result<(), String> {
        if category != "cabletray" {
            return Err(format!("{who}: `tray` (ladder or perforated) is a cable tray's, not a {category}'s"));
        }
        if round {
            return Err(format!("{who}: a {} cable tray isn't round", self.kind.word()));
        }
        if !(20.0..=3000.0).contains(&self.spacing) {
            return Err(format!("{who}: its rungs or slots are 20 to 3000 mm apart, not {}", self.spacing));
        }
        if !(0.5..=20.0).contains(&self.thickness) {
            return Err(format!("{who}: its sheet is 0.5 to 20 mm thick, not {}", self.thickness));
        }
        if width < 30.0 || depth < 15.0 || width < 6.0 * self.thickness || depth < 4.0 * self.thickness {
            return Err(format!("{who}: a {} cable tray is at least 30 by 15 mm, not {width} by {depth}", self.kind.word()));
        }
        Ok(())
    }

    /// How far its side is folded in at the top of a tray `width` across.
    fn fold(&self, width: f64) -> f64 {
        (if self.kind == Kind::Ladder { FLANGE } else { LIP }).min(width / 5.0).max(self.thickness)
    }

    /// Where its rungs (or slots' middles) are along `length` of it, evenly about its middle; `most` of them.
    fn steps(&self, length: f64, room: f64, most: usize) -> Vec<f64> {
        if length < room {
            return Vec::new();
        }
        let n = ((length - room) / self.spacing).floor() + 1.0;
        let (n, pitch) = if n > most as f64 { (most, (length - room) / (most - 1) as f64) } else { (n as usize, self.spacing) };
        let first = (length - pitch * (n - 1) as f64) / 2.0;
        (0..n).map(|i| first + pitch * i as f64).collect()
    }

    /// Its side's section pieces, across and up from its middle: (from, to) rectangles, `side` 1 the left's, -1 the right's.
    fn side(&self, side: f64, w: f64, d: f64) -> Vec<(P2, P2)> {
        let (t, f) = (self.thickness, self.fold(w));
        let rect = |y0: f64, y1: f64, z0: f64, z1: f64| {
            let (a, b) = (side * y0, side * y1);
            (P2(a.min(b), z0), P2(a.max(b), z1))
        };
        let (hw, hd) = (w / 2.0, d / 2.0);
        let mut out = vec![rect(hw - t, hw, -hd, hd)];
        if f > t {
            out.push(rect(hw - f, hw - t, hd - t, hd));
            if self.kind == Kind::Ladder {
                out.push(rect(hw - f, hw - t, -hd, -hd + t));
            }
        }
        out
    }

    /// How high its rungs stand over its bottom sheet.
    fn rung_height(&self, d: f64) -> f64 {
        RUNG.1.min(d / 2.0 - self.thickness).max(self.thickness)
    }
}

/// Where a trough is at one place along its path: its section's middle, the way across it (left) and up out of it, how wide
/// and how deep it is there.
#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub c: P3,
    pub u: P3,
    pub v: P3,
    pub w: f64,
    pub d: f64,
}

impl Station {
    fn at(&self, y: f64, z: f64) -> P3 {
        add(self.c, add(mul(self.u, y), mul(self.v, z)))
    }
}

type Tri = [P3; 3];
/// A corner of a strip's section, across and up, where the trough is `w` by `d`.
type Corner<'a> = &'a dyn Fn(f64, f64) -> (P2, P2);

/// A bar along the path from `s0` to `s1` in `n` steps, its section the rectangle `corner` gives where it is.
fn strip(path: &dyn Fn(f64) -> Station, s0: f64, s1: f64, n: usize, corner: Corner, out: &mut Vec<Tri>) {
    let rings: Vec<[P3; 4]> = (0..=n.max(1))
        .map(|k| {
            let at = path(s0 + (s1 - s0) * k as f64 / n.max(1) as f64);
            let (lo, hi) = corner(at.w, at.d);
            [at.at(hi.0, hi.1), at.at(lo.0, hi.1), at.at(lo.0, lo.1), at.at(hi.0, lo.1)]
        })
        .collect();
    for w in rings.windows(2) {
        if let [a, b] = w {
            for (i, j) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
                out.push([a[i], a[j], b[j]]);
                out.push([a[i], b[j], b[i]]);
            }
        }
    }
    if let (Some(a), Some(b)) = (rings.first(), rings.last()) {
        out.extend([[a[0], a[2], a[1]], [a[0], a[3], a[2]], [b[0], b[1], b[2]], [b[0], b[2], b[3]]]);
    }
}

/// A perforated base from `s0` to `s1`: a sheet at the trough's bottom with rows of slots along it, closed all round.
fn base(tray: &Tray, path: &dyn Fn(f64) -> Station, s0: f64, s1: f64, n: usize, out: &mut Vec<Tri>) {
    let t = tray.thickness;
    let slots = tray.steps(s1 - s0, tray.spacing, MAX_SLOTS);
    let pitch = slots.windows(2).next().map_or(tray.spacing, |w| w[1] - w[0]);
    let long = pitch * 0.55;
    let w = path(s0).w.min(path(s1).w);
    let rows = ((w - 2.0 * t) / ROW).floor().clamp(1.0, 12.0) as usize;
    // Along: the slots' ends, or, with none, the path's own steps. A slot's column is an odd one.
    let along: Vec<f64> = if slots.is_empty() {
        (0..=n.max(1)).map(|k| s0 + (s1 - s0) * k as f64 / n.max(1) as f64).collect()
    } else {
        std::iter::once(s0)
            .chain(slots.iter().flat_map(|s| [s0 + s - long / 2.0, s0 + s + long / 2.0]))
            .chain(std::iter::once(s1))
            .collect()
    };
    let slotted = !slots.is_empty();
    let columns = along.len();
    // Across, as shares of the inside width: a slot's row is an odd one.
    let narrow = (SLOT / (w - 2.0 * t).max(1.0)).min(0.4 / rows as f64);
    let across: Vec<f64> = if slotted {
        let mid = |r: usize| (r as f64 + 0.5) / rows as f64 - 0.5;
        std::iter::once(-0.5)
            .chain((0..rows).flat_map(|r| [mid(r) - narrow / 2.0, mid(r) + narrow / 2.0]))
            .chain(std::iter::once(0.5))
            .collect()
    } else {
        vec![-0.5, 0.5]
    };
    let grid = |z: f64| -> Vec<Vec<P3>> {
        along
            .iter()
            .map(|s| {
                let at = path(*s);
                across.iter().map(|y| at.at(y * (at.w - 2.0 * t), -at.d / 2.0 + z)).collect()
            })
            .collect()
    };
    let (under, over) = (grid(0.0), grid(t));
    let hole = |i: usize, j: usize| slotted && i % 2 == 1 && j % 2 == 1;
    let mut quad = |a: P3, b: P3, c: P3, d: P3| out.extend([[a, b, c], [a, c, d]]);
    let whole = |i: isize, j: isize| {
        i >= 0 && j >= 0 && (i as usize) + 1 < columns && (j as usize) + 1 < across.len() && !hole(i as usize, j as usize)
    };
    for i in 0..columns.saturating_sub(1) {
        for j in 0..across.len().saturating_sub(1) {
            if hole(i, j) {
                continue;
            }
            quad(over[i][j], over[i + 1][j], over[i + 1][j + 1], over[i][j + 1]);
            quad(under[i][j], under[i][j + 1], under[i + 1][j + 1], under[i + 1][j]);
            // Its sides, where nothing is beside it: the sheet's edge, or a slot's.
            let (a, b) = (i as isize, j as isize);
            if !whole(a - 1, b) {
                quad(under[i][j], over[i][j], over[i][j + 1], under[i][j + 1]);
            }
            if !whole(a + 1, b) {
                quad(under[i + 1][j], under[i + 1][j + 1], over[i + 1][j + 1], over[i + 1][j]);
            }
            if !whole(a, b - 1) {
                quad(under[i][j], under[i + 1][j], over[i + 1][j], over[i][j]);
            }
            if !whole(a, b + 1) {
                quad(under[i][j + 1], over[i][j + 1], over[i + 1][j + 1], under[i + 1][j + 1]);
            }
        }
    }
}

/// Its bottom from `s0` to `s1` of a path: a ladder's rungs, or a perforated tray's base.
fn bottom(tray: &Tray, path: &dyn Fn(f64) -> Station, s0: f64, s1: f64, n: usize, out: &mut Vec<Tri>) {
    let t = tray.thickness;
    match tray.kind {
        Kind::Perforated => base(tray, path, s0, s1, n, out),
        Kind::Ladder => {
            for s in tray.steps(s1 - s0, RUNG.0, MAX_RUNGS) {
                let corner = |w: f64, d: f64| (P2(-w / 2.0 + t, -d / 2.0 + t), P2(w / 2.0 - t, -d / 2.0 + t + tray.rung_height(d)));
                strip(path, s0 + s - RUNG.0 / 2.0, s0 + s + RUNG.0 / 2.0, 1, &corner, out);
            }
        }
    }
}

/// A side of it along `path` from `s0` to `s1`: `side` 1 the left, -1 the right.
fn flank(tray: &Tray, path: &dyn Fn(f64) -> Station, side: f64, s0: f64, s1: f64, n: usize, out: &mut Vec<Tri>) {
    let pieces = tray.side(side, 1000.0, 1000.0).len();
    if s1 - s0 <= 1e-6 {
        return;
    }
    for k in 0..pieces {
        let corner = |w: f64, d: f64| {
            let v = tray.side(side, w, d);
            v.get(k).or(v.first()).copied().unwrap_or((P2(0.0, 0.0), P2(0.0, 0.0)))
        };
        strip(path, s0, s1, n, &corner, out);
    }
}

/// A tray along `path`, `length` mm of it, in `n` steps: its two sides and its bottom, closed solids side by side.
pub fn trough(tray: &Tray, path: &dyn Fn(f64) -> Station, length: f64, n: usize) -> Vec<Tri> {
    let mut out = Vec::new();
    for side in [1.0, -1.0] {
        flank(tray, path, side, 0.0, length, n, &mut out);
    }
    bottom(tray, path, 0.0, length, n, &mut out);
    out
}

/// The way across a run and up out of it, at its line's start: level and, along a slope, upright, as its prism's ends are; an
/// upright one's as it is turned, its open side the way its depth goes.
fn frame(g: &Geom) -> (P3, P3) {
    let across = g.across();
    if g.vertical() {
        return (across, [-across[1], across[0], 0.0]);
    }
    (across, [0.0, 0.0, g.length() / g.plan_length()])
}

/// A straight run's tray: a mesh, and, where an end is mitred to a neighbour's (`caps`), its sides as prisms cut there.
pub fn run(g: &Geom, tray: &Tray, caps: [Option<&[P2]>; 2]) -> (Vec<Tri>, Vec<Swept>) {
    let l = g.length();
    let (u, v) = frame(g);
    let path = |s: f64| {
        let k = s / l;
        let c = [0, 1, 2].map(|i| g.a[i] + (g.b[i] - g.a[i]) * k);
        Station { c, u, v, w: g.width, d: g.depth }
    };
    if g.vertical() || caps.iter().all(Option::is_none) {
        return (trough(tray, &path, l, 1), Vec::new());
    }
    let mut pieces: Vec<crate::profiles::Piece> = Vec::new();
    for side in [1.0, -1.0] {
        pieces.extend(tray.side(side, g.width, g.depth).into_iter().map(|(lo, hi)| crate::profiles::Piece::Rect(lo, hi)));
    }
    let mut swept = g.swept(&pieces, caps);
    // How far in from a mitred end the bottom is whole: past its cap's nearest point, by half its width at most.
    let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
    let way = (b - a).unit();
    let into = |cap: Option<&[P2]>, end: P2, way: P2| {
        cap.map_or(0.0, |c| c.iter().map(|p| (*p - end).dot(way)).fold(0.0, f64::max).clamp(0.0, l / 2.0))
    };
    let (s0, s1) = (into(caps[0], a, way), l - into(caps[1], b, way * -1.0));
    let mut mesh = Vec::new();
    bottom(tray, &path, s0, s1, 1, &mut mesh);
    if tray.kind == Kind::Perforated {
        let (t, hw, hd) = (tray.thickness, g.width / 2.0, g.depth / 2.0);
        let sheet = [crate::profiles::Piece::Rect(P2(-hw + t, -hd), P2(hw - t, -hd + t))];
        let part = |s0: f64, s1: f64| Geom { a: path(s0).c, b: path(s1).c, ..*g };
        if caps[0].is_some() {
            swept.extend(part(0.0, s0.max(0.1)).swept(&sheet, [caps[0], None]));
        }
        if caps[1].is_some() {
            swept.extend(part(s1.min(l - 0.1), l).swept(&sheet, [None, caps[1]]));
        }
    }
    (mesh, swept)
}

/// What a plan draws inside a run's outline: the inner edges of its sides, its rungs, and, `fine`, a perforated one's slots.
/// Each a line, or a ring where it is closed. Upright, its section.
pub fn marks(g: &Geom, tray: &Tray, fine: bool) -> Vec<(Vec<P2>, bool)> {
    let (a, b) = (P2(g.a[0], g.a[1]), P2(g.b[0], g.b[1]));
    let rect = |o: P2, x: P2, y: P2, (lo, hi): (P2, P2)| {
        vec![o + x * lo.0 + y * lo.1, o + x * hi.0 + y * lo.1, o + x * hi.0 + y * hi.1, o + x * lo.0 + y * hi.1]
    };
    if g.vertical() {
        return vec![(section(g, tray), true)];
    }
    let (way, n) = ((b - a).unit(), (b - a).unit().perp());
    // Along the plan, as much shorter as it slopes.
    let k = g.plan_length() / g.length();
    let inner = g.width / 2.0 - tray.fold(g.width);
    let mut out = vec![(vec![a + n * inner, b + n * inner], false), (vec![a - n * inner, b - n * inner], false)];
    let l = g.length();
    match tray.kind {
        Kind::Ladder => {
            for s in tray.steps(l, RUNG.0, MAX_RUNGS) {
                let h = RUNG.0 / 2.0;
                out.push((rect(a, way, n, (P2((s - h) * k, -inner), P2((s + h) * k, inner))), true));
            }
        }
        Kind::Perforated if fine => {
            let t = tray.thickness;
            let slots = tray.steps(l, tray.spacing, MAX_SLOTS);
            let pitch = slots.windows(2).next().map_or(tray.spacing, |w| w[1] - w[0]);
            let wide = g.width - 2.0 * t;
            let rows = (wide / ROW).floor().clamp(1.0, 12.0) as usize;
            let narrow = SLOT.min(0.4 * wide / rows as f64);
            for s in slots {
                for r in 0..rows {
                    let y = ((r as f64 + 0.5) / rows as f64 - 0.5) * wide;
                    let h = pitch * 0.55 / 2.0;
                    out.push((rect(a, way, n, (P2((s - h) * k, y - narrow / 2.0), P2((s + h) * k, y + narrow / 2.0))), true));
                }
            }
        }
        Kind::Perforated => {}
    }
    out
}

/// An upright tray's section in plan, one outline: its base (a ladder's rungs) and its sides, open the way its depth goes.
pub fn section(g: &Geom, tray: &Tray) -> Vec<P2> {
    let (u, v) = frame(g);
    let o = P2(g.a[0], g.a[1]);
    let (x, y) = (P2(u[0], u[1]), P2(v[0], v[1]));
    let (hw, hd, t) = (g.width / 2.0, g.depth / 2.0, tray.thickness);
    let f = tray.fold(g.width);
    let b = -hd + t + if tray.kind == Kind::Ladder { tray.rung_height(g.depth) } else { 0.0 };
    [
        (-hw, -hd),
        (hw, -hd),
        (hw, hd),
        (hw - f, hd),
        (hw - f, hd - t),
        (hw - t, hd - t),
        (hw - t, b),
        (-hw + t, b),
        (-hw + t, hd - t),
        (-hw + f, hd - t),
        (-hw + f, hd),
        (-hw, hd),
    ]
    .into_iter()
    .map(|(p, q)| o + x * p + y * q)
    .collect()
}

/// A ladder's rungs: one's section across, and where each stands along the tray.
pub type Rungs = (Vec<P2>, Vec<f64>);

/// A tray's section as closed outlines, across and up from its middle, for a swept body: a perforated one's channel, a
/// ladder's two rails; and, a ladder's, one rung's section across and where each stands along `length`.
pub fn outlines(tray: &Tray, w: f64, d: f64, length: f64) -> (Vec<Vec<P2>>, Option<Rungs>) {
    let (t, f, hw, hd) = (tray.thickness, tray.fold(w), w / 2.0, d / 2.0);
    match tray.kind {
        Kind::Perforated => {
            let ring = vec![
                P2(-hw, -hd),
                P2(hw, -hd),
                P2(hw, hd),
                P2(hw - f, hd),
                P2(hw - f, hd - t),
                P2(hw - t, hd - t),
                P2(hw - t, -hd + t),
                P2(-hw + t, -hd + t),
                P2(-hw + t, hd - t),
                P2(-hw + f, hd - t),
                P2(-hw + f, hd),
                P2(-hw, hd),
            ];
            (vec![ring], None)
        }
        Kind::Ladder => {
            let rail = |s: f64| {
                let mut ring = vec![
                    P2(s * hw, -hd),
                    P2(s * hw, hd),
                    P2(s * (hw - f), hd),
                    P2(s * (hw - f), hd - t),
                    P2(s * (hw - t), hd - t),
                    P2(s * (hw - t), -hd + t),
                    P2(s * (hw - f), -hd + t),
                    P2(s * (hw - f), -hd),
                ];
                if s < 0.0 {
                    ring.reverse();
                }
                ring
            };
            let h = tray.rung_height(d);
            let rung = vec![P2(-hw + t, -hd + t), P2(hw - t, -hd + t), P2(hw - t, -hd + t + h), P2(-hw + t, -hd + t + h)];
            let at = tray.steps(length, RUNG.0, MAX_RUNGS).into_iter().map(|s| s - RUNG.0 / 2.0).collect();
            (vec![rail(1.0), rail(-1.0)], Some((rung, at)))
        }
    }
}

/// How long a rung is along its tray, mm.
pub const RUNG_LENGTH: f64 = RUNG.0;

/// Which way a fitting's trough opens, in its own axes: up its z, or, turning up or down out of its plane, along its y.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Z,
    /// Toward the centre it turns on, or away from it.
    Y(bool),
}

impl Open {
    /// The section across and up of a fitting whose plane has `y` (in it, square to its line) and `z`: the ways and the sizes,
    /// `p` in its plane and `q` square to it.
    fn station(self, c: P3, y: P3, z: P3, p: f64, q: f64) -> Station {
        match self {
            Open::Z => Station { c, u: y, v: z, w: p, d: q },
            Open::Y(true) => Station { c, u: mul(z, -1.0), v: y, w: q, d: p },
            Open::Y(false) => Station { c, u: z, v: mul(y, -1.0), w: q, d: p },
        }
    }
}

/// An elbow of a tray in the axes `fittings::elbow` has: the joint at the origin, in along x, out `turn` degrees toward +y on
/// an arc of `radius`; `a` and `b` its section's sizes in its plane and square to it, at each end.
pub fn elbow(tray: &Tray, a: (f64, f64), b: (f64, f64), turn: f64, radius: f64, open: Open) -> Vec<Tri> {
    let th = turn.to_radians();
    let t = radius * (th / 2.0).tan();
    let length = radius * th;
    let path = |s: f64| {
        let k = (s / length).clamp(0.0, 1.0);
        let phi = th * k;
        let c = [-t + radius * phi.sin(), radius * (1.0 - phi.cos()), 0.0];
        open.station(c, [-phi.sin(), phi.cos(), 0.0], [0.0, 0.0, 1.0], a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    };
    trough(tray, &path, length, ((turn / 7.5).ceil() as usize).clamp(2, 24))
}

/// A transition of a tray in the axes `fittings::transition` has.
pub fn transition(tray: &Tray, a: (f64, f64), b: (f64, f64), length: f64, offset: (f64, f64), open: Open) -> Vec<Tri> {
    let path = |s: f64| {
        let k = s / length;
        let c = [length * (k - 0.5), offset.0 * (k - 0.5), offset.1 * (k - 0.5)];
        open.station(c, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k)
    };
    trough(tray, &path, length, 1)
}

/// A level tee of a tray, or with `through` a cross, in the axes `fittings::tee` has: its main along x from `-half` to `half`,
/// `main` its width and depth, its branch toward `angle` degrees off x as far as `out` (and as far the other way), the main's
/// sides open where a branch goes in.
pub fn branched(tray: &Tray, main: (f64, f64), branch: (f64, f64), angle: f64, half: f64, out: f64, through: bool) -> Vec<Tri> {
    let mut tris = Vec::new();
    let z = [0.0, 0.0, 1.0];
    let along = |s: f64| Station { c: [s - half, 0.0, 0.0], u: [0.0, 1.0, 0.0], v: z, w: main.0, d: main.1 };
    bottom(tray, &along, 0.0, 2.0 * half, 1, &mut tris);
    let (sn, cs) = angle.to_radians().sin_cos();
    // Where a branch's sides cross the main's: along the main, either side of the branch's own line.
    let (mid, gap) = (main.0 / 2.0 * cs / sn, branch.0 / 2.0 / sn);
    for side in [1.0, -1.0] {
        if side > 0.0 || through {
            let (from, to) = (side * mid - gap, side * mid + gap);
            flank(tray, &along, side, 0.0, (from + half).clamp(0.0, 2.0 * half), 1, &mut tris);
            flank(tray, &along, side, (to + half).clamp(0.0, 2.0 * half), 2.0 * half, 1, &mut tris);
            let path = |s: f64| Station { c: mul([cs, sn, 0.0], side * s), u: mul([-sn, cs, 0.0], side), v: z, w: branch.0, d: branch.1 };
            // Each side starts where it leaves the main's.
            let start = |y: f64| (main.0 / 2.0 - y * cs) / sn;
            for left in [1.0, -1.0] {
                flank(tray, &path, left, start(left * branch.0 / 2.0).max(0.0), out, 1, &mut tris);
            }
            bottom(tray, &path, start(-branch.0 / 2.0).max(start(branch.0 / 2.0)).max(0.0), out, 1, &mut tris);
        } else {
            flank(tray, &along, side, 0.0, 2.0 * half, 1, &mut tris);
        }
    }
    tris
}

/// The cable tray types a project starts with: each kind in the widths and depths trays are commonly made in, of `material`.
pub fn starter_types(material: &str) -> std::collections::BTreeMap<String, crate::model::RunType> {
    const PERFORATED: [(f64, f64); 9] = [
        (100.0, 50.0),
        (150.0, 50.0),
        (200.0, 50.0),
        (300.0, 50.0),
        (300.0, 100.0),
        (450.0, 50.0),
        (450.0, 100.0),
        (600.0, 50.0),
        (600.0, 100.0),
    ];
    const LADDER: [(f64, f64); 8] =
        [(150.0, 100.0), (200.0, 100.0), (300.0, 100.0), (450.0, 100.0), (600.0, 100.0), (750.0, 150.0), (900.0, 150.0), (1000.0, 150.0)];
    let of = |kind: Kind, sizes: &[(f64, f64)]| -> Vec<(String, crate::model::RunType)> {
        sizes
            .iter()
            .map(|&(width, depth)| {
                let t = crate::model::RunType {
                    width,
                    depth,
                    material: material.to_string(),
                    tray: Some(Tray::new(kind)),
                    ..crate::model::RunType::default()
                };
                (format!("{} {width} x {depth}", kind.label()), t)
            })
            .collect()
    };
    of(Kind::Perforated, &PERFORATED).into_iter().chain(of(Kind::Ladder, &LADDER)).collect()
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
