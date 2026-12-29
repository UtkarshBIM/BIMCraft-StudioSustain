//! What a plan in the Shaded visual style fills the surfaces it sees with: each its material's colour, flat, from the lowest up,
//! under every line the plan draws. What the plan cuts keeps its poché and its cut patterns.

use super::*;

/// A surface seen from above, or for a ceiling plan from below.
struct Shade {
    id: Id,
    /// How high it is, for which covers which.
    z: f64,
    rings: Vec<Vec<P2>>,
    color: Rgb,
}

#[derive(Default)]
pub(super) struct Shades {
    /// Floors, roofs, sites, stairs and ceilings: under the rooms' colours.
    ground: Vec<Shade>,
    /// What stands on them: components, and walls, columns and runs under the cut plane.
    objects: Vec<Shade>,
}

fn color_of(m: &Model, material: Option<&str>, or: Rgb) -> Rgb {
    material.and_then(|n| m.materials.get(n)).map_or(or, |x| Rgb(x.color[0], x.color[1], x.color[2]))
}

/// The part of a stair's or a ramp's run under height `cut`: all of it, its lower stretch, or nothing.
fn run_under(run: &crate::stairs::Run, cut: f64) -> Option<Vec<P2>> {
    let (lo, hi) = run.z;
    if lo.max(hi) <= cut {
        return Some(run.ring());
    }
    if lo.min(hi) >= cut {
        return None;
    }
    let at = ((cut - lo) / (hi - lo)).clamp(0.0, 1.0) * run.length;
    let (from, length) = if lo < hi { (0.0, at) } else { (at, run.length - at) };
    Some(crate::stairs::Run { start: run.start + run.u * from, length, ..run.clone() }.ring())
}

impl Shades {
    /// The surfaces the plan of `level` sees of `elements` between its view depth and its cut plane; `up`, the ceilings a
    /// ceiling plan sees.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn of(
        m: &Model,
        elements: &[(Id, &Element)],
        range: &PlanRange,
        up: bool,
        level: Guid,
        look: &Look,
        components: &mut crate::component_geometry::Components<'_>,
        index: Option<&walls::Index>,
        detail: Detail,
    ) -> Shades {
        let mut s = Shades::default();
        let mut ground = |id: Id, z: f64, rings: Vec<Vec<P2>>, color: Rgb| s.ground.push(Shade { id, z, rings, color });
        for &(id, e) in elements.iter().filter(|(id, _)| look.shows(*id) && !look.no_fill(*id, false)) {
            match e {
                Element::Ceiling(c) if up => {
                    let z = m.elevation(c.level) + c.offset;
                    if !(range.cut < z && z <= range.top) {
                        continue;
                    }
                    let color = color_of(m, m.type_layers("ceiling", &c.type_name).last().map(|l| l.material.as_str()), view3d::CEILING);
                    let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Bottom);
                    // The lowest covers the ones over it.
                    for (face, rise) in m.ceiling_slabs(c) {
                        ground(id, -z, less_holes(m.less_shafts(&face, rise).0, &cut_by), color);
                    }
                }
                _ if up => {}
                Element::Floor(f) => {
                    let top = m.floor_top(f);
                    let (lo, hi) = heights(f.boundary.iter().map(|q| top.at(*q)));
                    if hi < range.depth - TOL || lo > range.cut {
                        continue;
                    }
                    let color = color_of(m, m.type_layers("floor", &f.type_name).first().map(|l| l.material.as_str()), view3d::SLAB);
                    let cut_by = slab_holes(m, id, crate::hosting::FaceRole::Top);
                    for (face, rise) in m.floor_slabs(f) {
                        ground(id, hi, less_holes(m.less_shafts(&face, rise).0, &cut_by), color);
                    }
                }
                Element::Toposolid(t) if t.level == level || toposolid_seen(m, t, range).is_some() => {
                    let color = color_of(m, m.type_layers("toposolid", &t.type_name).first().map(|l| l.material.as_str()), view3d::SLAB);
                    for (face, rise) in m.toposolid_slabs(t) {
                        // The ground, under what is built on it however high its top runs.
                        ground(id, f64::NEG_INFINITY, m.less_shafts(&face, rise).0, color);
                    }
                }
                Element::Roof(r) => {
                    let faces = m.roof_faces(r).unwrap_or_default();
                    let (eave, ridge) = heights(faces.iter().flat_map(|(loops, p)| loops.iter().flatten().map(move |q| p.at(*q))));
                    let seen = matches!(range.zone(eave, ridge), Some(Zone::Projection | Zone::Underlay));
                    if !seen && !(r.level == level && eave <= range.cut) {
                        continue;
                    }
                    let color = color_of(m, m.type_layers("roof", &r.type_name).first().map(|l| l.material.as_str()), view3d::ROOF);
                    for (loops, _) in faces {
                        ground(id, ridge, loops, color);
                    }
                }
                Element::Stair(Stair { level: from, top_level: to, .. }) | Element::Ramp(Ramp { level: from, top_level: to, .. })
                    if *from == level || *to == Some(level) =>
                {
                    let material = match e {
                        Element::Stair(st) => m
                            .types
                            .stair
                            .get(&st.type_name)
                            .map(|t| if t.cover_material.is_empty() { t.material.as_str() } else { t.cover_material.as_str() }),
                        _ => None,
                    };
                    let color = color_of(m, material, view3d::SLAB);
                    let Some(l) = stairs::layout(m, e) else { continue };
                    for run in &l.runs {
                        if let Some(ring) = run_under(run, range.cut) {
                            ground(id, run.z.0.max(run.z.1), vec![ring], color);
                        }
                    }
                    for pad in l.pads.iter().filter(|p| p.z <= range.cut) {
                        ground(id, pad.z, vec![pad.ring.clone()], color);
                    }
                }
                _ => {}
            }
        }
        if !up {
            for (id, outline, top) in seen_below(m, elements, range, look, index) {
                let Some(e) = m.elements.get(id).filter(|_| !look.no_fill(id, false)) else { continue };
                let color = match e {
                    Element::Wall(w) => {
                        let layers = m.type_layers("wall", &w.type_name);
                        let core = layers.iter().find(|l| l.function == Function::Structure).or(layers.first());
                        color_of(m, core.map(|l| l.material.as_str()), view3d::WALL)
                    }
                    Element::Column(_) => view3d::WALL,
                    _ => color_of(m, m.run_type(e).map(|t| t.material.as_str()), view3d::STRUCTURE),
                };
                s.objects.push(Shade { id, z: top, rings: vec![outline], color });
            }
            for &(id, e) in elements.iter().filter(|(id, _)| look.shows(*id) && !look.no_fill(*id, false)) {
                let Element::Component(c) = e else { continue };
                let pieces = components.pieces(c);
                if pieces.is_empty() {
                    continue;
                }
                let (bottom, top) = components.heights(c);
                // Over the cut plane it is overhead: its outline alone.
                if !(bottom < range.cut && top > range.depth) {
                    continue;
                }
                for p in pieces.into_iter().filter(|p| plan_draws(p, detail, range.cut)) {
                    let color = color_of(m, Some(&p.material), view3d::COMPONENT);
                    s.objects.push(Shade { id, z: p.top, rings: std::iter::once(p.outline).chain(p.holes).collect(), color });
                }
            }
        }
        // The sort is stable: of two at a height, the one made later covers the other, as it does in the model's order.
        for shades in [&mut s.ground, &mut s.objects] {
            shades.sort_by(|a, b| a.z.total_cmp(&b.z));
        }
        s
    }

    pub(super) fn ground(&self, d: &mut Drawing) {
        paint(d, &self.ground);
    }

    pub(super) fn objects(&self, d: &mut Drawing) {
        paint(d, &self.objects);
    }

    /// The colour of the ground at `p`: the paper's where nothing is.
    pub(super) fn under(&self, p: P2) -> Rgb {
        let on = |s: &&Shade| s.rings.iter().filter(|r| geom::contains(r, p)).count() % 2 == 1;
        self.ground.iter().rev().find(on).map_or(PAPER, |s| s.color)
    }
}

fn heights(z: impl Iterator<Item = f64>) -> (f64, f64) {
    z.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
}

fn paint(d: &mut Drawing, shades: &[Shade]) {
    let (part, owner) = (std::mem::replace(&mut d.part, Part::Shade), d.owner);
    for s in shades.iter().filter(|s| !s.rings.is_empty()) {
        d.drawing(Some(s.id));
        d.owner = Some(s.id);
        d.fill(&s.rings, s.color);
    }
    (d.part, d.owner) = (part, owner);
}
