//! Area plans: areas measured the way an area scheme says (carpet, built-up, gross or the project's own), apart from rooms.
//!
//! An [`Area`] is one or more spaces of a level, named by a point in each, or a drawn outline. Its boundary is found from the
//! walls each time it is asked for, as a room's is, so it follows them. Its [`AreaScheme`] says to where it is measured
//! ([`Measure`]), and a plan shows the areas of one scheme, the one its graphics name (`Graphics::area_scheme`), and none
//! unless it names one.
//!
//! What an area covers is put together from the pieces the level's walls and rooms cut the plan into: each piece is in it or
//! not, asked at a point inside, and the pieces in it are joined ([`joined`]).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::geom::{self, P2, Region};
use crate::ids::Guid;
use crate::model::{MAX_TEXT, Model, RoomArea, TOL, region_holds};
use crate::rooms::Rooms;
use crate::walls::{self, Axis};

/// The category of an area.
pub const CATEGORY: &str = "area";
/// The most schemes a project holds, and the most spaces one area joins.
pub const MAX_SCHEMES: usize = 100;
pub const MAX_SPACES: usize = 200;
/// The schemes a new area plan starts from, by name, with what each measures.
pub const STARTERS: [(&str, Measure, bool); 3] =
    [("Carpet Area", Measure::Finish, true), ("Built-up Area", Measure::Outer, true), ("Gross Building", Measure::Building, true)];

/// To where an area is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Measure {
    /// The walls' finish faces: the floor inside them.
    #[default]
    Finish,
    /// The walls' centre lines.
    Centre,
    /// The outer face of the walls to the outside, and the centre line of those shared with what is next to it.
    Outer,
    /// The whole building on the level, to its outer walls' outer face.
    Building,
}

impl Measure {
    pub const ALL: [Measure; 4] = [Measure::Finish, Measure::Centre, Measure::Outer, Measure::Building];

    pub fn name(self) -> &'static str {
        match self {
            Measure::Finish => "finish",
            Measure::Centre => "centre",
            Measure::Outer => "outer",
            Measure::Building => "building",
        }
    }
}

/// A way of measuring areas, by name in the project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AreaScheme {
    pub measure: Measure,
    /// Measured to the finish faces, the walls between its own spaces count.
    #[serde(skip_serializing_if = "is_true")]
    pub partitions: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
}

fn is_true(b: &bool) -> bool {
    *b
}

impl Default for AreaScheme {
    fn default() -> AreaScheme {
        AreaScheme { measure: Measure::Finish, partitions: true, description: String::new() }
    }
}

impl AreaScheme {
    pub fn check(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT || self.description.chars().count() > MAX_TEXT {
            return Err(format!("an area scheme's name is 1 to {MAX_TEXT} characters and its description up to {MAX_TEXT}"));
        }
        Ok(())
    }
}

/// An area of a scheme on a level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub level: Guid,
    pub scheme: String,
    /// A point in each space it covers; the first is where its name stands. One drawn has the one.
    pub points: Vec<P2>,
    /// Its outline where it is drawn rather than found from the walls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundary: Vec<P2>,
    pub name: String,
    pub number: String,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
}

/// What `a` covers in `m`, in one piece or more; empty where nothing encloses it.
pub fn regions(m: &Model, rooms: &Rooms, a: &Area) -> Vec<Region> {
    if !a.boundary.is_empty() {
        let mut outer = a.boundary.clone();
        if geom::area(&outer) < 0.0 {
            outer.reverse();
        }
        return vec![Region { outer, holes: Vec::new() }];
    }
    let scheme = m.area_schemes.get(&a.scheme).cloned().unwrap_or_default();
    if scheme.measure == Measure::Building {
        let Some(at) = a.points.first() else { return Vec::new() };
        let Ok((outer, holes)) = crate::commands::floor_outline_faces(m, a.level, walls::Face::ExteriorFinish, 0.0) else {
            return Vec::new();
        };
        let found = Region { outer, holes };
        return if region_holds(&found, *at) { vec![found] } else { Vec::new() };
    }
    let centre = |p: P2| rooms.loop_at(a.level, RoomArea::Centre, p);
    // The spaces it covers, each once.
    let mut spaces: Vec<Region> = Vec::new();
    for p in &a.points {
        if !spaces.iter().any(|g| region_holds(g, *p)) {
            spaces.extend(centre(*p));
        }
    }
    if spaces.is_empty() {
        return spaces;
    }
    let edges = |g: &Region| -> Vec<(P2, P2)> { std::iter::once(&g.outer).chain(&g.holes).flat_map(|r| geom::ring_edges(r)).collect() };
    let in_space = |p: P2| spaces.iter().any(|g| region_holds(g, p));
    let mut lines: Vec<(P2, P2)> = spaces.iter().flat_map(edges).collect();
    if scheme.measure == Measure::Centre {
        return joined(&lines, in_space);
    }
    // The floor inside the faces of its spaces.
    let clear: Vec<Region> = match scheme.measure {
        Measure::Finish => a.points.iter().filter_map(|p| rooms.loop_at(a.level, RoomArea::Finish, *p)).collect(),
        _ => Vec::new(),
    };
    if scheme.measure == Measure::Finish && !scheme.partitions {
        let lines: Vec<(P2, P2)> = clear.iter().flat_map(edges).collect();
        return joined(&lines, |p| clear.iter().any(|g| region_holds(g, p)));
    }
    lines.extend(clear.iter().flat_map(edges));
    // The walls round its spaces, each cut across where a space's corner comes to it: a wall runs past more than one space.
    let corners: Vec<P2> = spaces.iter().flat_map(|g| std::iter::once(&g.outer).chain(&g.holes).flatten().copied()).collect();
    let near = spaces
        .iter()
        .map(|g| geom::ring_box(&g.outer, 0.0))
        .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, x| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])]);
    struct Body {
        ring: Vec<P2>,
        reach: [f64; 4],
        axis: Axis,
        /// Its faces, off its axis, mm: to the left, to the right.
        faces: (f64, f64),
    }
    let mut bodies: Vec<Body> = Vec::new();
    for (id, ring) in rooms.wall_rings(a.level) {
        let reach = geom::ring_box(&ring, 1.0);
        if reach[0] > near[2] || reach[2] < near[0] || reach[1] > near[3] || reach[3] < near[1] {
            continue;
        }
        let Some(w) = m.wall(id) else { continue };
        let (ext, int) = walls::faces(m, w);
        let body = Body { ring, reach, axis: Axis::of(w), faces: (ext.max(int), ext.min(int)) };
        lines.extend(geom::ring_edges(&body.ring));
        let length = body.axis.length();
        for c in corners.iter().filter(|c| geom::contains(&body.ring, **c) || on_axis(&body.axis, **c)) {
            let (s, _) = body.axis.project(*c);
            if s > TOL && s < length - TOL {
                lines.push((body.axis.at(s, body.faces.0), body.axis.at(s, body.faces.1)));
            }
        }
        bodies.push(body);
    }
    // Just past each face of the wall `p` is in, beside it.
    let sides = |p: P2| -> Vec<(P2, P2)> {
        bodies
            .iter()
            .filter(|b| b.reach[0] <= p.0 && p.0 <= b.reach[2] && b.reach[1] <= p.1 && p.1 <= b.reach[3] && geom::contains(&b.ring, p))
            .map(|b| {
                let (length, half) = (b.axis.length(), (b.faces.0 - b.faces.1).abs() / 2.0 + 1.0);
                let s = b.axis.project(p).0.clamp(half.min(length / 2.0), (length - half).max(length / 2.0));
                (b.axis.at(s, b.faces.0 + 1.0), b.axis.at(s, b.faces.1 - 1.0))
            })
            .collect()
    };
    match scheme.measure {
        Measure::Finish => joined(&lines, |p| {
            clear.iter().any(|g| region_holds(g, p)) || in_space(p) && sides(p).iter().any(|(l, r)| in_space(*l) && in_space(*r))
        }),
        _ => joined(&lines, |p| in_space(p) || centre(p).is_none() && sides(p).iter().any(|(l, r)| in_space(*l) || in_space(*r))),
    }
}

fn on_axis(axis: &Axis, p: P2) -> bool {
    let (s, off) = axis.project(p);
    off.abs() <= TOL && (-TOL..=axis.length() + TOL).contains(&s)
}

/// A point just inside face `ring` (counter-clockwise) and in none of `holes`.
fn inside(ring: &Region) -> Option<P2> {
    let mut edges: Vec<(P2, P2)> = geom::ring_edges(&ring.outer).collect();
    edges.sort_by(|a, b| b.0.dist(b.1).total_cmp(&a.0.dist(a.1)));
    [1.0, 0.1, 0.01].into_iter().find_map(|off| {
        edges.iter().take(64).find_map(|(a, b)| {
            let p = (*a + *b) * 0.5 + (*b - *a).unit().perp() * off;
            region_holds(ring, p).then_some(p)
        })
    })
}

/// The pieces `lines` cut the plan into that `keep` says, of a point in each, are in: joined where they meet.
pub fn joined(lines: &[(P2, P2)], keep: impl Fn(P2) -> bool) -> Vec<Region> {
    let key = |p: P2| ((p.0 * 1000.0).round() as i64, (p.1 * 1000.0).round() as i64);
    let rings = geom::faces(lines, TOL);
    let all = geom::Faces::new(rings.clone());
    let face_of = |ring: &Vec<P2>| -> Option<(Region, P2)> {
        if geom::area(ring) <= TOL * TOL {
            return None;
        }
        // The region this ring is the outside of, less what stands free inside it.
        let p = inside(&Region { outer: ring.clone(), holes: Vec::new() })?;
        let g = all.region_in(p, TOL)?;
        let p = inside(&g)?;
        Some((g, p))
    };
    // The edges of the pieces kept; one between two of them is in neither's outline.
    type Node = (i64, i64);
    let mut left: HashMap<(Node, Node), (P2, P2)> = HashMap::new();
    for (g, _) in rings.iter().filter_map(&face_of).filter(|(_, p)| keep(*p)) {
        for (a, b) in std::iter::once(&g.outer).chain(&g.holes).flat_map(|r| geom::ring_edges(r)) {
            let (ka, kb) = (key(a), key(b));
            if ka != kb && left.remove(&(kb, ka)).is_none() {
                left.insert((ka, kb), (a, b));
            }
        }
    }
    let mut edges: Vec<(P2, P2)> = left.into_values().collect();
    edges.sort_by(|a, b| {
        [a.0.0, a.0.1, a.1.0, a.1.1]
            .iter()
            .zip([b.0.0, b.0.1, b.1.0, b.1.1])
            .fold(std::cmp::Ordering::Equal, |o, (x, y)| o.then(x.total_cmp(&y)))
    });
    let rings = geom::faces(&edges, TOL);
    let all = geom::Faces::new(rings.clone());
    let mut out: Vec<Region> = Vec::new();
    for ring in rings.iter().filter(|r| geom::area(r) > TOL * TOL) {
        let Some(p) = inside(&Region { outer: ring.clone(), holes: Vec::new() }) else { continue };
        let Some(g) = all.region_in(p, TOL) else { continue };
        if inside(&g).is_some_and(&keep) {
            out.push(Region { outer: geom::corners(&g.outer), holes: g.holes.iter().map(|h| geom::corners(h)).collect() });
        }
    }
    out.sort_by(|a, b| b.area().total_cmp(&a.area()));
    out
}

/// The areas of scheme `scheme` on `level`, by id.
pub fn on_level<'a>(m: &'a Model, level: Guid, scheme: &str) -> Vec<(crate::ids::Id, &'a Area)> {
    m.lookup()
        .rare(CATEGORY)
        .filter_map(|id| match m.elements.get(id) {
            Some(crate::model::Element::Area(a)) if a.scheme == scheme && m.same(a.level, level) => Some((id, a)),
            _ => None,
        })
        .collect()
}
