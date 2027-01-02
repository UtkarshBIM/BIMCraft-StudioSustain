//! Ducts sized by equal friction with a limit on speed, and the air each duct of a network carries. The numbers (how much friction,
//! how fast in a main, a branch or a runout, the sizes made) are the mechanical code's Duct Sizing section
//! (`data/codes/mechanical/duct-practice.json`); here are the method and the physics:
//!
//! - the friction of air in a duct is Darcy and Weisbach's, its factor Swamee and Jain's (1976) for turbulent flow and `64 / Re`
//!   for laminar;
//! - a rectangular duct has the friction, at the same flow, of the round one of Huebscher's equivalent diameter,
//!   `1.30 (a b)^0.625 / (a + b)^0.25` (1948), which the ASHRAE Handbook gives.
//!
//! The network is worked out from the model and never stored: ducts' ends and duct connectors that meet are one node, a tap on a
//! duct's side is a node along it, and a fitting joins its connectors. From the source (the mechanical equipment, or the one end
//! left open) out, each duct carries what the terminals beyond it take.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::family::Category;
use crate::ids::Id;
use crate::model::{Element, Model};

/// Air's density (kg/m³) and kinematic viscosity (m²/s) at 20 °C and sea level.
const AIR_DENSITY: f64 = 1.204;
const AIR_VISCOSITY: f64 = 1.516e-5;
/// Below it a flow is laminar.
const LAMINAR: f64 = 2300.0;
/// How close two points are to be one node, mm.
const EPS: f64 = 1.5;
/// The parameter a terminal's air is kept in, l/s.
pub const AIR_FLOW: &str = "Air Flow";

/// The rules ducts are sized by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuctRules {
    /// The pressure lost to friction, Pa for each metre.
    pub friction: f64,
    /// The fastest air by the duct's role: `main`, `branch` or `runout` (the last one to a terminal), m/s.
    pub speeds: Vec<Speed>,
    /// The duct's absolute roughness, mm.
    pub roughness: f64,
    /// The round ducts made, and the sides of the rectangular ones, mm.
    pub round: Vec<f64>,
    pub sides: Vec<f64>,
    /// The most a rectangular duct is wider than it is deep.
    pub max_aspect: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Speed {
    pub role: String,
    pub speed: f64,
}

/// What a duct is in its network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    Branch,
    Runout,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Main => "main",
            Role::Branch => "branch",
            Role::Runout => "runout",
        }
    }
    pub fn parse(s: &str) -> Option<Role> {
        [Role::Main, Role::Branch, Role::Runout].into_iter().find(|r| r.key() == s)
    }
}

impl crate::codes::Section for DuctRules {
    const DISCIPLINE: crate::codes::Discipline = crate::codes::Discipline::Mechanical;
    const KEY: &'static str = "duct_sizing";
    fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0 && v < 1.0e5;
        for (k, v) in [("friction", self.friction), ("roughness", self.roughness)] {
            if !positive(v) {
                return Err(format!("duct sizing: `{k}` is a positive number, not {v}"));
            }
        }
        if !(1.0..=100.0).contains(&self.max_aspect) {
            return Err("duct sizing: `max_aspect` is 1 to 100".into());
        }
        if let Some(r) = [Role::Main, Role::Branch, Role::Runout].into_iter().find(|r| !positive(self.speed(*r))) {
            return Err(format!("duct sizing: `speeds` has a speed for `{}`, m/s", r.key()));
        }
        for (k, list) in [("round", &self.round), ("sides", &self.sides)] {
            let sizes = |v: &f64| (1.0..=5000.0).contains(v);
            if list.is_empty() || list.len() > 200 || !list.iter().all(sizes) || list.windows(2).any(|w| w[0] >= w[1]) {
                return Err(format!("duct sizing: `{k}` is sizes of 1 to 5000 mm from the smallest up, 200 at most"));
            }
        }
        Ok(())
    }
}

/// A duct's section: round, its diameter, or a width and a depth, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Round(f64),
    Rect(f64, f64),
}

impl Size {
    /// Its area, m².
    pub fn area(self) -> f64 {
        match self {
            Size::Round(d) => std::f64::consts::PI * d * d / 4.0e6,
            Size::Rect(w, h) => w * h / 1.0e6,
        }
    }

    /// The diameter of the round duct with its friction at the same flow, mm.
    pub fn equivalent(self) -> f64 {
        match self {
            Size::Round(d) => d,
            Size::Rect(a, b) => 1.30 * (a * b).powf(0.625) / (a + b).powf(0.25),
        }
    }

    /// The air's speed at `flow` l/s, m/s.
    pub fn speed(self, flow: f64) -> f64 {
        flow / 1000.0 / self.area()
    }
}

/// What `flow` l/s loses to friction in a round duct `d` mm across of `roughness` mm, Pa for each metre.
pub fn friction(flow: f64, d: f64, roughness: f64) -> f64 {
    let (d, e) = (d / 1000.0, roughness / 1000.0);
    let v = flow / 1000.0 / (std::f64::consts::PI * d * d / 4.0);
    let re = v * d / AIR_VISCOSITY;
    if re <= 0.0 {
        return 0.0;
    }
    let f = if re < LAMINAR { 64.0 / re } else { 0.25 / (e / (3.7 * d) + 5.74 / re.powf(0.9)).log10().powi(2) };
    f / d * AIR_DENSITY * v * v / 2.0
}

impl DuctRules {
    /// The fastest air in a duct of `role`, m/s; 0 where the rules give none.
    pub fn speed(&self, role: Role) -> f64 {
        self.speeds.iter().find(|s| s.role == role.key()).map_or(0.0, |s| s.speed)
    }

    /// Whether `size` carries `flow` within the friction and the speed asked.
    fn carries(&self, size: Size, flow: f64, rate: f64, speed: f64) -> bool {
        size.speed(flow) <= speed * (1.0 + 1e-9) && friction(flow, size.equivalent(), self.roughness) <= rate * (1.0 + 1e-9)
    }

    /// The smallest round duct made that carries `flow` l/s losing at most `rate` Pa/m, no faster than `speed` m/s.
    pub fn round(&self, flow: f64, rate: f64, speed: f64) -> Option<Size> {
        self.round.iter().map(|d| Size::Round(*d)).find(|s| self.carries(*s, flow, rate, speed))
    }

    /// The rectangular duct made of the least area that carries it, no deeper than `deep` mm (and no narrower than it is deep), the
    /// squarest of those of one area.
    pub fn rect(&self, flow: f64, rate: f64, speed: f64, deep: f64) -> Option<Size> {
        let mut best: Option<(f64, f64, Size)> = None;
        for h in self.sides.iter().filter(|h| **h <= deep) {
            let fits = |w: &&f64| **w >= *h && **w / h <= self.max_aspect && self.carries(Size::Rect(**w, *h), flow, rate, speed);
            let Some(w) = self.sides.iter().find(fits) else { continue };
            let (area, aspect) = (w * h, w / h);
            if best.is_none_or(|(a, k, _)| (area, aspect) < (a, k)) {
                best = Some((area, aspect, Size::Rect(*w, *h)));
            }
        }
        best.map(|(.., s)| s)
    }
}

/// The air a duct carries, l/s, and what it is in its network.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    pub flow: f64,
    pub role: Role,
}

/// What the terminals ask of each duct, and what stopped a network from being worked out.
#[derive(Debug, Default)]
pub struct Flows {
    pub ducts: BTreeMap<Id, Carried>,
    pub notes: Vec<String>,
}

/// The air terminal `e` takes, l/s, by its parameter.
pub fn air_of(e: &Element) -> f64 {
    e.params().and_then(|p| p.get(AIR_FLOW)).and_then(serde_json::Value::as_f64).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0)
}

type P3 = [f64; 3];

fn apart(a: P3, b: P3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The points found so far, by the cube of space each is in.
#[derive(Default)]
struct Nodes {
    at: Vec<P3>,
    cells: HashMap<[i64; 3], Vec<usize>>,
}

/// How big those cubes are, mm.
const EPS_CELL: f64 = 100.0;

impl Nodes {
    fn cell(p: P3) -> [i64; 3] {
        p.map(|v| (v / EPS_CELL).floor() as i64)
    }

    /// The node at `p`, made where there is none.
    fn node(&mut self, p: P3) -> usize {
        let c = Self::cell(p);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let near = self.cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten();
                    if let Some(n) = near.copied().find(|n| self.at.get(*n).is_some_and(|q| apart(*q, p) <= EPS)) {
                        return n;
                    }
                }
            }
        }
        self.at.push(p);
        self.cells.entry(c).or_default().push(self.at.len() - 1);
        self.at.len() - 1
    }
}

/// What the terminals ask of every duct of the model. `source` is where the air comes from, where it can't be told.
pub fn flows(m: &Model, source: Option<Id>) -> Flows {
    let mut nodes = Nodes::default();
    // Each duct: its line, and the nodes along it, by how far along.
    struct Duct {
        id: Id,
        line: [P3; 2],
        along: Vec<(f64, usize)>,
    }
    let mut ducts: Vec<Duct> = Vec::new();
    let mut ends: BTreeSet<usize> = BTreeSet::new();
    for (id, e) in m.elements.iter().filter(|(_, e)| e.category() == "duct") {
        let Some(g) = m.run_geom(e) else { continue };
        let along = vec![(0.0, nodes.node(g.a)), (1.0, nodes.node(g.b))];
        ends.extend(along.iter().map(|(_, n)| *n));
        ducts.push(Duct { id: *id, line: [g.a, g.b], along });
    }
    // Each component with duct connectors: the nodes they are at (a tap's own too, on its main's centre line), the air it takes, and
    // whether it moves the air.
    struct Part {
        id: Id,
        nodes: Vec<usize>,
        air: f64,
        mover: bool,
    }
    let mut parts: Vec<Part> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Component(c) = e else { continue };
        let mut at: Vec<P3> = m
            .component_connectors(c)
            .into_iter()
            .filter(|(k, ..)| k.kind.run_category() == Some("duct"))
            .filter_map(|(_, at, _)| at)
            .collect();
        if at.is_empty() {
            continue;
        }
        if crate::fittings::is_tap(&c.family) {
            at.push([c.at.0, c.at.1, m.elevation(c.level) + c.offset]);
        }
        let mover = source == Some(*id) || m.families.get(&c.family).is_some_and(|f| f.category == Category::MechanicalEquipment);
        let nodes: BTreeSet<usize> = at.into_iter().map(|p| nodes.node(p)).collect();
        parts.push(Part { id: *id, nodes: nodes.into_iter().collect(), air: air_of(e), mover });
    }
    // What is on a duct's line away from its ends: a tap, or a branch drawn to it. By the squares of the plan it goes through.
    const SQUARE: f64 = 2000.0;
    let mut squares: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (n, p) in nodes.at.iter().enumerate() {
        squares.entry([(p[0] / SQUARE).floor() as i64, (p[1] / SQUARE).floor() as i64]).or_default().push(n);
    }
    for d in &mut ducts {
        let [a, b] = d.line;
        let l = apart(a, b);
        if l <= EPS {
            continue;
        }
        let steps = ((l / SQUARE).ceil() as i64).clamp(1, 100_000);
        let mut near: BTreeSet<usize> = BTreeSet::new();
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let (x, y) = (((a[0] + (b[0] - a[0]) * t) / SQUARE).floor() as i64, ((a[1] + (b[1] - a[1]) * t) / SQUARE).floor() as i64);
            for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
                near.extend(squares.get(&[x + dx, y + dy]).into_iter().flatten());
            }
        }
        let own: Vec<usize> = d.along.iter().map(|(_, n)| *n).collect();
        for n in near.into_iter().filter(|n| !own.contains(n)) {
            let Some(p) = nodes.at.get(n).copied() else { continue };
            let t = (0..3).map(|i| (p[i] - a[i]) * (b[i] - a[i])).sum::<f64>() / (l * l);
            let on: P3 = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            if t * l > EPS && (1.0 - t) * l > EPS && apart(on, p) <= EPS {
                d.along.push((t, n));
            }
        }
        d.along.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    // What joins node to node: a stretch of a duct, or a component, by way of a node of its own.
    let inner = nodes.at.len();
    let mut joins: Vec<Vec<(usize, Option<usize>)>> = vec![Vec::new(); inner + parts.len()];
    let mut join = |a: usize, b: usize, duct: Option<usize>| {
        joins[a].push((b, duct));
        joins[b].push((a, duct));
    };
    for (i, d) in ducts.iter().enumerate() {
        for w in d.along.windows(2) {
            if let [(_, a), (_, b)] = w
                && a != b
            {
                join(*a, *b, Some(i));
            }
        }
    }
    for (i, part) in parts.iter().enumerate() {
        for n in &part.nodes {
            join(inner + i, *n, None);
        }
    }
    let joins = joins;
    let mut out = Flows::default();
    // The networks, each from its source out.
    let mut group = vec![usize::MAX; joins.len()];
    let mut count = 0;
    for start in 0..joins.len() {
        if group[start] != usize::MAX {
            continue;
        }
        let mut queue = vec![start];
        group[start] = count;
        let mut members = Vec::new();
        while let Some(n) = queue.pop() {
            members.push(n);
            for (to, _) in &joins[n] {
                if group[*to] == usize::MAX {
                    group[*to] = count;
                    queue.push(*to);
                }
            }
        }
        let here = count;
        count += 1;
        let part = |n: usize| n.checked_sub(inner).and_then(|i| parts.get(i));
        let asked: f64 = members.iter().filter_map(|n| part(*n)).map(|p| p.air).sum();
        if asked <= 0.0 {
            continue;
        }
        let named = |n: usize| part(n).map(|p| p.id);
        let given: Vec<usize> = members.iter().copied().filter(|n| source.is_some() && named(*n) == source).collect();
        let by_duct: Vec<usize> = (ducts.iter().filter(|d| Some(d.id) == source))
            .flat_map(|d| d.along.iter().map(|(_, n)| *n))
            .filter(|n| group[*n] == here && joins[*n].len() == 1)
            .collect();
        let movers: Vec<usize> = members.iter().copied().filter(|n| part(*n).is_some_and(|p| p.mover && p.air <= 0.0)).collect();
        let open: Vec<usize> = members.iter().copied().filter(|n| ends.contains(n) && joins[*n].len() == 1).collect();
        let first = [given, by_duct, movers, open].into_iter().find(|v| !v.is_empty()).unwrap_or_default();
        let somewhere = || members.iter().filter_map(|n| part(*n)).find(|p| p.air > 0.0).map_or(0, |p| p.id);
        let [root] = first.as_slice() else {
            out.notes.push(format!(
                "the ducts that serve terminal {} have {} places the air may come from: give `source`, the equipment or the duct it comes in by",
                somewhere(),
                if first.is_empty() { "no".to_string() } else { first.len().to_string() }
            ));
            continue;
        };
        // Out from the source: each node's way back, and the order they were reached.
        let mut back: HashMap<usize, (usize, Option<usize>)> = HashMap::new();
        let (mut order, mut queue, mut round) = (vec![*root], VecDeque::from([*root]), false);
        let mut seen = BTreeSet::from([*root]);
        while let Some(n) = queue.pop_front() {
            for (to, duct) in &joins[n] {
                if back.get(&n).is_some_and(|(b, d)| b == to && d == duct) {
                    continue;
                }
                if !seen.insert(*to) {
                    round = true;
                    continue;
                }
                back.insert(*to, (n, *duct));
                order.push(*to);
                queue.push_back(*to);
            }
        }
        if round {
            out.notes.push(format!(
                "the ducts that serve terminal {} run in a ring: how the air shares out there isn't worked out",
                somewhere()
            ));
            continue;
        }
        let mut beyond: HashMap<usize, f64> = HashMap::new();
        for n in order.iter().rev() {
            let here = part(*n).map_or(0.0, |p| p.air) + beyond.get(n).copied().unwrap_or(0.0);
            beyond.insert(*n, here);
            let Some((to, duct)) = back.get(n) else { continue };
            *beyond.entry(*to).or_default() += here;
            if let Some(d) = duct.and_then(|d| ducts.get(d)) {
                let now = out.ducts.entry(d.id).or_insert(Carried { flow: 0.0, role: Role::Runout });
                now.flow = now.flow.max(here);
            }
        }
        // To one terminal alone: a runout. Half or more of what left the source that way: a main.
        let mut terminals: HashMap<usize, usize> = HashMap::new();
        for n in order.iter().rev() {
            *terminals.entry(*n).or_default() += usize::from(part(*n).is_some_and(|p| p.air > 0.0));
            if let (Some((to, _)), Some(k)) = (back.get(n), terminals.get(n).copied()) {
                *terminals.entry(*to).or_default() += k;
            }
        }
        let mut left: HashMap<usize, f64> = HashMap::new();
        for n in &order {
            let Some((from, duct)) = back.get(n) else { continue };
            let first = left.get(from).copied().or_else(|| duct.and_then(|_| beyond.get(n).copied()));
            let Some(first) = first else { continue };
            left.insert(*n, first);
            let serving = terminals.get(n).copied().unwrap_or(0);
            let Some(now) = duct.and_then(|d| ducts.get(d)).and_then(|d| out.ducts.get_mut(&d.id)) else { continue };
            let role = match serving {
                0 | 1 => Role::Runout,
                _ if now.flow >= first * 0.5 => Role::Main,
                _ => Role::Branch,
            };
            // A duct with taps along it is what its fullest stretch is.
            if now.role == Role::Runout || role == Role::Main {
                now.role = role;
            }
        }
    }
    out.ducts.retain(|_, c| c.flow > 0.0);
    out
}
