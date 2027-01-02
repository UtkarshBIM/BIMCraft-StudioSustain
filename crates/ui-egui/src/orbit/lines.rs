//! The guides of the 3D view (`bimcraft_core::guides3d`): a point drawn, a handle dragged and a selection moved line up with
//! what is near them along x, y and z, and the guide is drawn back to what it came from, each leg in its axis's colour.

use super::*;
use bimcraft_core::guides3d::{self, Guides, Near};

/// How far off on screen, in points, an element may be and still lend a line.
const WINDOW: f64 = 1200.0;

/// What a point lines up with in the 3D view as it is now.
pub(super) struct Lines<'a> {
    scene: &'a Scene,
    look: std::borrow::Cow<'a, Look>,
    /// What is moved or drawn, which lends nothing.
    avoid: &'a [Id],
    /// None with the guides off (Manage > Snaps).
    near: Option<Near>,
}

impl<'a> Lines<'a> {
    pub(super) fn of(model: &Model, scene: &'a Scene, cam: &Camera, o: &Orbit, snaps: &Snaps, avoid: &'a [Id]) -> Lines<'a> {
        Lines::with(std::borrow::Cow::Owned(o.look(model)), scene, cam, o.ppp, snaps, avoid)
    }

    pub(super) fn with(
        look: std::borrow::Cow<'a, Look>,
        scene: &'a Scene,
        cam: &Camera,
        ppp: f32,
        snaps: &Snaps,
        avoid: &'a [Id],
    ) -> Lines<'a> {
        let mm = f64::from(ppp) / cam.scale.max(1e-9);
        let near = snaps.alignment_guides.then(|| Near { reach: f64::from(snaps.alignment_tolerance) * mm, window: WINDOW * mm });
        Lines { scene, look, avoid, near }
    }

    /// How `what` lines up along the axes `free` leaves it, with `from`, the points picked before, among the rest.
    pub(super) fn align(&self, from: &[P3], what: [P3; 2], free: [bool; 3]) -> Guides {
        let Some(near) = self.near else { return [None; 3] };
        let own = from.iter().map(|q| (None, [*q, *q]));
        let others = self.scene.guide_boxes(&self.look).filter(|(id, _)| id.is_none_or(|id| !self.avoid.contains(&id)));
        guides3d::align(own.chain(others), what, free, near)
    }

    /// Point `f` of the plane at height `z`, lined up where it snapped to nothing: held to an angle from the last point of `from`,
    /// along x or y only where that is the way it goes.
    pub(super) fn drawn(&self, f: Found, z: f64, from: &[P2], square: bool) -> (P3, Guides) {
        let at = [f.at.0, f.at.1, z];
        let last = from.last().copied();
        let held = f.kind == Kind::Angle || (square && last.is_some());
        let free = match (f.kind, last) {
            (Kind::Free | Kind::Angle, Some(l)) if held => {
                let d = f.at - l;
                [d.1.abs() <= TOL && d.0.abs() > TOL, d.0.abs() <= TOL && d.1.abs() > TOL, false]
            }
            (Kind::Free, _) => [true, true, false],
            _ => return (at, [None; 3]),
        };
        let before: Vec<P3> = from.iter().map(|q| [q.0, q.1, z]).collect();
        let guides = self.align(&before, [at, at], free);
        // One that took it back onto the point before would draw nothing.
        let by = guides3d::moved(&guides);
        let to: P3 = std::array::from_fn(|k| ((at[k] + by[k]) * 1e3).round() / 1e3 + 0.0);
        if last.is_some_and(|l| l.dist(P2(to[0], to[1])) <= TOL) { (at, [None; 3]) } else { (to, guides) }
    }
}

/// The guides through `to`, dashed, and by each what it lines up with.
pub(super) fn paint(p: &egui::Painter, m: &Model, guides: &Guides, to: P3, screen: &dyn Fn(P3) -> Pos2) {
    for g in guides.iter().flatten() {
        for (axis, ends) in guides3d::legs(g, to) {
            let [a, b] = ends.map(screen);
            if a.is_finite() && b.is_finite() {
                p.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(1.5, crate::triad::axis_color(axis)), 7.0, 4.0));
            }
        }
        let at = screen(g.from);
        let Some((id, e)) = g.id.and_then(|id| Some((id, m.elements.get(id)?))).filter(|_| at.is_finite()) else { continue };
        p.circle_filled(at, 3.0, crate::triad::axis_color(g.axis));
        let text = tf("In line with {} {}", &[&crate::lang::category(e.category(), false), &id.to_string()]);
        crate::canvas::tag(p, at + vec2(8.0, -6.0), egui::Align2::LEFT_BOTTOM, text);
    }
}
