//! The 3D view's move and turn gizmo, for what has no handles of its own (`handles.rs`): several elements selected together, or
//! one placed whole. An arrow along each of the model's axes, a point in the middle that moves over the level, and a round one
//! that turns in plan. A drag previews the box round what is selected; its end is one `move` or `rotate`.

use std::collections::HashSet;

use bimcraft_core::geom::P2;
use bimcraft_core::guides3d::Guides;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::view3d::{Camera, P3, Scene};
use egui::{Color32, Pos2, Stroke, StrokeKind, Vec2, vec2};
use serde_json::{Value, json};

/// What of it a drag holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The arrow along x, y or z.
    Axis(usize),
    /// The middle, over the level.
    Plane,
    /// The round point, turning about the middle.
    Turn,
}

/// The gizmo of a selection: what it moves, the box round it and the middle of that.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gizmo {
    pub(crate) ids: Vec<Id>,
    pub(crate) bounds: [P3; 2],
    pub(crate) at: P3,
}

/// How far a drag has taken it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    By(P3),
    /// Degrees, counter-clockwise.
    Turn(f64),
}

/// The arrows' length on screen, points, and where the turning point stands from the middle.
const REACH: f32 = 58.0;
/// Where an arrow is first taken hold of, clear of the middle.
const CLEAR: f32 = 12.0;
/// How near a press has to be.
const NEAR: f32 = 8.0;

/// The gizmo of `selection` as the scene draws it. None when nothing of it is drawn, or part of it is a linked model's.
pub(crate) fn of(scene: &Scene, selection: &[Id]) -> Option<Gizmo> {
    if selection.is_empty() || selection.iter().any(|id| bimcraft_core::link::is_linked(*id)) {
        return None;
    }
    let boxes = scene.boxes(&selection.iter().copied().collect::<HashSet<_>>());
    let bounds = boxes
        .values()
        .copied()
        .map(|(lo, hi)| [lo, hi])
        .reduce(|a, b| [std::array::from_fn(|i| a[0][i].min(b[0][i])), std::array::from_fn(|i| a[1][i].max(b[1][i]))])?;
    let at = std::array::from_fn(|i| f64::midpoint(bounds[0][i], bounds[1][i]));
    Some(Gizmo { ids: selection.to_vec(), bounds, at })
}

/// Model point a step along axis `k` from `at`, as long as a screen point.
fn toward(cam: &Camera, at: P3, k: usize) -> P3 {
    let step = 1.0 / cam.scale.max(1e-12);
    std::array::from_fn(|i| if i == k { at[i] + step } else { at[i] })
}

impl Gizmo {
    /// The tip of arrow `k` on screen. None where that axis points at the eye.
    fn tip(&self, cam: &Camera, k: usize, screen: &impl Fn(P3) -> Pos2) -> Option<Pos2> {
        let c = screen(self.at);
        let d = screen(toward(cam, self.at, k)) - c;
        (c.is_finite() && d.length() >= 0.25).then(|| c + d.normalized() * REACH)
    }

    /// Where the turning point is on screen: under the arrows and to their left, where none of them runs.
    fn knob(&self, screen: &impl Fn(P3) -> Pos2) -> Pos2 {
        screen(self.at) + vec2(-0.55, 0.85) * REACH
    }

    /// The part under `pos`.
    pub(crate) fn part_at(&self, cam: &Camera, pos: Pos2, screen: impl Fn(P3) -> Pos2) -> Option<Part> {
        let c = screen(self.at);
        if !c.is_finite() {
            return None;
        }
        if c.distance(pos) <= NEAR {
            return Some(Part::Plane);
        }
        if self.knob(&screen).distance(pos) <= NEAR {
            return Some(Part::Turn);
        }
        (0..3)
            .filter_map(|k| {
                let tip = self.tip(cam, k, &screen)?;
                let u = (tip - c).normalized();
                let d = crate::sketch3d::to_segment(pos, c + u * CLEAR, tip + u * 12.0);
                (d <= NEAR).then_some((k, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| Part::Axis(k))
    }

    /// What a drag of `part` from pixel `from` to pixel `to` does: whole millimetres, or turns of 5 degrees, of 1 with `fine`.
    pub(crate) fn change(&self, cam: &Camera, part: Part, from: (f64, f64), to: (f64, f64), fine: bool) -> Option<Change> {
        match part {
            Part::Axis(k) => {
                let by = cam.along(k, self.at, from, to)?.round();
                Some(Change::By(std::array::from_fn(|i| if i == k { by } else { 0.0 })))
            }
            Part::Plane => {
                let (a, b) = (cam.on_plane(from, self.at[2])?, cam.on_plane(to, self.at[2])?);
                Some(Change::By([(b[0] - a[0]).round(), (b[1] - a[1]).round(), 0.0]))
            }
            Part::Turn => {
                let c = P2(self.at[0], self.at[1]);
                let angle = |q: (f64, f64)| {
                    let p = cam.on_plane(q, self.at[2])?;
                    let d = P2(p[0], p[1]) - c;
                    (d.0.hypot(d.1) > 1.0).then(|| d.1.atan2(d.0).to_degrees())
                };
                let by = (angle(to)? - angle(from)? + 540.0).rem_euclid(360.0) - 180.0;
                let step = if fine { 1.0 } else { 5.0 };
                Some(Change::Turn((by / step).round() * step))
            }
        }
        .filter(|c| match c {
            Change::By(d) => d.iter().all(|v| v.is_finite()),
            Change::Turn(a) => a.is_finite(),
        })
    }

    /// `change` lined up with what `align` finds near the box it leaves, along the arrow held, or over the level by the middle.
    pub(crate) fn lined_up(&self, part: Part, change: Change, align: impl Fn([P3; 2], [bool; 3]) -> Guides) -> (Change, Guides) {
        let (Change::By(d), true) = (change, part != Part::Turn) else { return (change, [None; 3]) };
        let free = std::array::from_fn(|k| if let Part::Axis(a) = part { a == k } else { k < 2 });
        let guides = align(self.bounds.map(|c| std::array::from_fn(|k| c[k] + d[k])), free);
        let by = bimcraft_core::guides3d::moved(&guides);
        (Change::By(std::array::from_fn(|k| ((d[k] + by[k]) * 1e3).round() / 1e3)), guides)
    }

    /// The command that change is. None for no change.
    pub(crate) fn command(&self, change: Change) -> Option<(&'static str, Value)> {
        match change {
            Change::By([0.0, 0.0, 0.0]) => None,
            Change::By([x, y, 0.0]) => Some(("move", json!({"ids": self.ids, "by": [x, y]}))),
            Change::By(d) => Some(("move", json!({"ids": self.ids, "by": d}))),
            Change::Turn(0.0) => None,
            Change::Turn(a) => Some(("rotate", json!({"ids": self.ids, "about": [self.at[0].round(), self.at[1].round()], "angle": a}))),
        }
    }

    /// The edges of the box round the selection, as that change leaves it.
    fn edges(&self, change: Change) -> Vec<[P3; 2]> {
        let [lo, hi] = self.bounds;
        let put = |p: P3| match change {
            Change::By(d) => std::array::from_fn(|i| p[i] + d[i]),
            Change::Turn(a) => {
                let (s, c) = a.to_radians().sin_cos();
                let (x, y) = (p[0] - self.at[0], p[1] - self.at[1]);
                [self.at[0] + x * c - y * s, self.at[1] + x * s + y * c, p[2]]
            }
        };
        let ring = |z: f64| [[lo[0], lo[1], z], [hi[0], lo[1], z], [hi[0], hi[1], z], [lo[0], hi[1], z]].map(put);
        let (foot, top) = (ring(lo[2]), ring(hi[2]));
        (0..4).flat_map(|k| [[foot[k], foot[(k + 1) % 4]], [top[k], top[(k + 1) % 4]], [foot[k], top[k]]]).collect()
    }

    /// The gizmo over the picture, `hot` or `held` lit, and while it is held the box where it would stand with how far beside it.
    pub(crate) fn draw(
        &self,
        p: &egui::Painter,
        model: &Model,
        cam: &Camera,
        hot: Option<Part>,
        held: Option<(Part, Option<Change>)>,
        screen: impl Fn(P3) -> Pos2,
    ) {
        let c = screen(self.at);
        if !c.is_finite() {
            return;
        }
        let accent = crate::pal().accent;
        if let Some((_, Some(change))) = held {
            for [a, b] in self.edges(change) {
                let (a, b) = (screen(a), screen(b));
                if a.is_finite() && b.is_finite() {
                    p.line_segment([a, b], Stroke::new(1.5, accent));
                }
            }
            let text = match change {
                Change::By(d) => {
                    let name = ["X", "Y", "Z"];
                    let parts: Vec<String> =
                        (0..3).filter(|i| d[*i] != 0.0).map(|i| format!("{} {}", name[i], model.with_unit(d[i]))).collect();
                    if parts.is_empty() { model.with_unit(0.0) } else { parts.join("   ") }
                }
                Change::Turn(a) => format!("{a}°"),
            };
            crate::canvas::tag(p, c + vec2(16.0, -REACH - 16.0), egui::Align2::LEFT_BOTTOM, text);
        }
        let lit = |part: Part| hot == Some(part) || held.is_some_and(|(h, _)| h == part);
        let edge = Stroke::new(1.5, Color32::WHITE);
        // As the triad colours them: x red, y green, z blue.
        for (k, colour) in
            [Color32::from_rgb(214, 62, 54), Color32::from_rgb(58, 158, 74), Color32::from_rgb(52, 112, 214)].into_iter().enumerate()
        {
            let Some(tip) = self.tip(cam, k, &screen) else { continue };
            let u: Vec2 = (tip - c).normalized();
            let (fill, wide) = if lit(Part::Axis(k)) { (accent, 4.0) } else { (colour, 2.5) };
            p.line_segment([c + u * 6.0, tip], Stroke::new(wide + 2.0, Color32::from_white_alpha(170)));
            p.line_segment([c + u * 6.0, tip], Stroke::new(wide, fill));
            crate::section_box::arrow(p, tip, u, fill, edge);
        }
        let knob = self.knob(&screen);
        let fill = |part: Part| if lit(part) { accent } else { Color32::from_gray(70) };
        p.extend(egui::Shape::dashed_line(&[c, knob], Stroke::new(1.0, fill(Part::Turn)), 4.0, 3.0));
        p.circle(knob, 6.0, fill(Part::Turn), edge);
        let r = egui::Rect::from_center_size(c, vec2(11.0, 11.0));
        p.rect_filled(r, 1.0, fill(Part::Plane));
        p.rect_stroke(r, 1.0, edge, StrokeKind::Middle);
    }
}
