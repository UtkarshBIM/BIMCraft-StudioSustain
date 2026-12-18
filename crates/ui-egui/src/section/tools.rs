//! Vertical drawing tools share the core's plane and reference resolver. Model XY never receives
//! a section cursor position; all mutations use the same commands as CLI/MCP.
use super::*;
use crate::canvas::{Place, paint};
use bimcraft_core::{
    draw::Shape,
    drawing_plane,
    model::{Dimension, Element},
};

impl BimApp {
    /// Where a point picked at `q` lands in section or elevation `id`: on what the view draws of its own, the levels and grids
    /// across it and the lines of `hovered`, the model element under the cursor (`drawing_plane::snap`), as Manage > Snaps
    /// says; else on the background grid while it snaps; else on the nearest 10 mm.
    pub(crate) fn section_snap(&self, m: &Model, id: Id, view: View, hovered: Option<Id>, q: P2, from: &[P2]) -> P2 {
        let reach = bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(PICK) / view.scale };
        // Drawing a run: the ends of the runs it may join (a riser from a pipe's end, a pipe on to a riser's), first.
        if matches!(self.tool, Tool::Run(..))
            && let Some(plane) = drawing_plane::DrawingPlane::of(m, id)
            && let Some((at, _)) = run_end_near(m, plane, q, reach.point.max(reach.line))
        {
            return at;
        }
        let found = drawing_plane::snap(m, id, hovered, q, reach, from, false, &self.snaps_now());
        if !matches!(found.kind, bimcraft_core::snap::Kind::Free) {
            return found.at;
        }
        if self.grid_snapping
            && let Some(q) = self.background_grid().nearest(q)
        {
            return q;
        }
        P2((q.0 / 10.0).round() * 10.0, (q.1 / 10.0).round() * 10.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn vertical_tools(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        rect: Rect,
        view: View,
        id: Id,
        local: Option<(f32, f32)>,
        clicked: Option<(f32, f32)>,
        hovered: Option<Id>,
    ) -> bool {
        // Move with a curtain grid picked moves that grid, on the wall's face (`curtain_face_tool`).
        if !matches!(
            self.tool,
            Tool::Dimension(..)
                | Tool::Move(_)
                | Tool::Copy(_)
                | Tool::Level
                | Tool::Scale(_)
                | Tool::DetailLine(_)
                | Tool::DetailView(_)
                | Tool::Trim(_)
                | Tool::TrimTo { .. }
                | Tool::Run(..)
                | Tool::Split
        ) || self.curtain_face_tool()
        {
            return false;
        }
        let model = Arc::clone(&self.session.model);
        let m = &model;
        let guid = m.guid(id);
        let near = 2.0 * f64::from(PICK) / view.scale;
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + egui::vec2(x, y)
        };
        let stroke = egui::Stroke::new(1.5, canvas_pal().accent);
        let raw = local.map(|q| view.mm(q));
        let from: Vec<P2> = self.base().into_iter().collect();
        let mut cursor = raw.map(|q| self.section_snap(m, id, view, hovered, q, &from));
        if let (Some(base), Some(q)) = (self.base(), cursor)
            && (ui.input(|i| i.modifiers.shift) || self.constrain && matches!(self.tool, Tool::Move(_)))
        {
            let d = q - base;
            cursor = Some(base + if d.0.abs() > d.1.abs() { P2(d.0, 0.0) } else { P2(0.0, d.1) });
        }
        self.canvas.cursor = cursor;
        // The plan's cached snap/guide belongs to a different coordinate system.
        self.canvas.found.set(None);
        self.tab_cycle = false;
        match self.tool.clone() {
            Tool::Dimension(mode, mut refs) => {
                let candidate = raw.and_then(|q| hovered.and_then(|h| drawing_plane::pick(m, guid, h, q, near, &refs)));
                for r in refs.iter().chain(candidate.iter()) {
                    if let Ok((a, b)) = drawing_plane::reference(m, Some(guid), r) {
                        if r.point.is_some() {
                            p.circle_stroke(screen(a), 5.0, stroke);
                        } else {
                            let u = (b - a).unit();
                            let centre = raw.unwrap_or(a);
                            let on = a + u * (centre - a).dot(u);
                            p.line_segment([screen(on - u * near * 8.0), screen(on + u * near * 8.0)], stroke);
                        }
                    }
                }
                if candidate.is_none()
                    && refs.len() >= 2
                    && let Some(at) = cursor
                {
                    let (kind, orient) = mode.kind_in(m, Some(guid), &refs, at);
                    let dm = Dimension {
                        level: guid,
                        view: Some(guid),
                        kind,
                        orient,
                        refs: refs.clone(),
                        at,
                        type_name: self.dimension_type_for(kind).unwrap_or_default(),
                        ..Dimension::default()
                    };
                    let drawing = render::sketch(m, view, 0, &Element::Dimension(dm));
                    paint(p, Place::at(rect.min), &drawing, &[], None, self.thin, &[]);
                }
                if clicked.is_some() {
                    if let Some(r) = candidate {
                        if let Some(i) = refs.iter().position(|a| *a == r) {
                            refs.remove(i);
                        } else {
                            refs.push(r);
                        }
                        self.tool = Tool::Dimension(mode, refs);
                    } else if refs.len() >= 2
                        && let Some(at) = cursor
                    {
                        let (kind, orient) = mode.kind_in(m, Some(guid), &refs, at);
                        let mut params = json!({"view":id,"refs":refs,"at":[at.0,at.1],"kind":kind});
                        if let Some(o) = orient {
                            params["orient"] = json!(o);
                        }
                        if let Some(t) = self.dimension_type_for(kind) {
                            params["type"] = json!(t);
                        }
                        if self.run("dimension", params).is_some() {
                            self.tool = Tool::Dimension(mode, Vec::new());
                        }
                    } else {
                        self.status = Status {
                            text: crate::lang::t(
                                "Pick levels, perpendicular grids, this view's detail lines, or the faces, tops and bottoms of walls, floors, ceilings, columns, doors and windows.",
                            )
                            .into(),
                            error: true,
                        };
                    }
                }
            }
            // A level where the click is: its line across the view at the cursor's height until then.
            // Split Element: what is under the cursor, cut where it is clicked.
            Tool::Split => {
                if let (Some(_), Some(at)) = (hovered, cursor) {
                    let c = screen(at);
                    p.line_segment([c - egui::vec2(0.0, 9.0), c + egui::vec2(0.0, 9.0)], stroke);
                    p.line_segment([c - egui::vec2(9.0, 0.0), c + egui::vec2(9.0, 0.0)], stroke);
                }
                if clicked.is_some()
                    && let (Some(element), Some(at)) = (hovered, cursor)
                {
                    self.section_split(id, element, at);
                }
            }
            // A pipe, a duct, a conduit, a tray: from the point clicked last to the cursor, its length beside it.
            Tool::Run(_, start) => {
                if let (Some(a), Some(b)) = (start, cursor) {
                    p.line_segment([screen(a), screen(b)], egui::Stroke::new(3.0, stroke.color));
                    p.text(
                        screen(b) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        m.length(a.dist(b)),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.vertical_point(id, at);
                }
            }
            Tool::Level => {
                if let Some(at) = cursor {
                    let y = screen(at).y;
                    p.extend(egui::Shape::dashed_line(&[egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], stroke, 10.0, 6.0));
                    let z = drawing_plane::DrawingPlane::of(m, id).map_or(at.1, |pl| pl.point(at)[2]);
                    p.text(
                        screen(at) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        crate::lang::tf("Level at {}", &[&m.with_unit(z)]),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.vertical_point(id, at);
                }
            }
            Tool::Move(base) | Tool::Copy(base) => {
                if let (Some(a), Some(b)) = (base, cursor) {
                    p.line_segment([screen(a), screen(b)], stroke);
                    p.text(
                        screen(b) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        m.length(a.dist(b)),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.vertical_point(id, at);
                }
            }
            // Scale: the point that stays, or two points and the line between them, in the view's own terms.
            Tool::Scale(step) => {
                use crate::scale::Step;
                let cross = |c: egui::Pos2| {
                    p.circle_stroke(c, 5.0, stroke);
                    p.line_segment([c - egui::vec2(8.0, 0.0), c + egui::vec2(8.0, 0.0)], stroke);
                    p.line_segment([c - egui::vec2(0.0, 8.0), c + egui::vec2(0.0, 8.0)], stroke);
                };
                let to = |a: P2, b: P2| {
                    p.line_segment([screen(a), screen(b)], stroke);
                    p.text(
                        screen(b) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        m.length(a.dist(b)),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                };
                match (step, cursor) {
                    (Step::Base(_) | Step::First, Some(at)) => cross(screen(at)),
                    (Step::Second(a), Some(b)) => {
                        cross(screen(a));
                        to(a, b);
                    }
                    (Step::Length(a, b), _) => {
                        cross(screen(a));
                        to(a, b);
                    }
                    _ => {}
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.scale_point(at);
                }
            }
            Tool::DetailLine(ref path) => {
                if self.shape() == Shape::Line
                    && let (Some(a), Some(b)) = (path.last(), cursor)
                {
                    p.line_segment([screen(*a), screen(b)], stroke);
                }
                if let Some(cursor) = cursor {
                    for curve in self.shape_preview(cursor) {
                        p.add(egui::Shape::line(curve.points().into_iter().map(screen).collect(), stroke));
                    }
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    if matches!(self.shape(), Shape::PickLines | Shape::Fillet) {
                        self.status = Status {
                            text: crate::lang::t("Use drawn detail shapes in this view; Pick Lines and Fillet are not supported yet.")
                                .into(),
                            error: true,
                        };
                    } else {
                        self.place_detail_line(id, at);
                    }
                }
            }
            Tool::DetailView(first) => {
                if let (Some(a), Some(b)) = (first, cursor) {
                    let c = [a, P2(b.0, a.1), b, P2(a.0, b.1)].map(screen);
                    p.add(egui::Shape::closed_line(c.to_vec(), stroke));
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    match first {
                        None => self.tool = Tool::DetailView(Some(at)),
                        Some(a) if a.dist(at) > 1e-6 && self.make_callout(id, a, at) => self.tool = Tool::DetailView(None),
                        Some(_) => {}
                    }
                }
            }
            Tool::Trim(_) | Tool::TrimTo { .. } => {
                if let Some(at) = clicked.map(|q| view.mm(q)) {
                    let own = hovered.filter(|h| matches!(m.elements.get(*h),Some(Element::DetailLine(l)) if m.same(l.view,id)));
                    if own.is_some() {
                        self.vertical_trim(own, at);
                    } else {
                        self.status = Status {
                            text: crate::lang::t("Trim in this view supports its detail lines; model edges are not supported yet.").into(),
                            error: true,
                        };
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn vertical_trim(&mut self, hovered: Option<Id>, at: P2) {
        let before = self.tool.clone();
        self.status = Status::default();
        self.trim_click(hovered, at);
        if self.status.error {
            self.tool = before;
        }
    }

    pub(crate) fn vertical_point(&mut self, view: Id, at: P2) {
        match self.tool.clone() {
            Tool::Move(None) => self.tool = Tool::Move(Some(at)),
            Tool::Move(Some(base)) if base.dist(at) > 1e-6 => {
                let by = at - base;
                if self.run("move", json!({"view":view,"ids":self.selection,"by":[by.0,by.1]})).is_some() {
                    self.tool = Tool::Modify;
                }
            }
            Tool::Copy(None) => self.tool = Tool::Copy(Some(at)),
            // A copy as far along and up in the model as the view says: a level's only up or down.
            Tool::Copy(Some(base)) if base.dist(at) > 1e-6 => {
                let Some(plane) = drawing_plane::DrawingPlane::of(&self.session.model, view) else { return };
                let d = plane.vector(at - base).map(|v| v.round() + 0.0);
                let m = &self.session.model;
                let levels = self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Level(_))));
                let by = if levels { [0.0, 0.0, d[2]] } else { d };
                if let Some(made) = self.run("copy", json!({"ids": self.selection, "by": by}))
                    && !self.multiple
                {
                    self.selection =
                        made["ids"].as_array().map(|a| a.iter().filter_map(serde_json::Value::as_u64).collect()).unwrap_or_default();
                    self.tool = Tool::Modify;
                }
            }
            Tool::Level => {
                let z = drawing_plane::DrawingPlane::of(&self.session.model, view).map_or(at.1, |pl| pl.point(at)[2]);
                self.run("level", json!({"elevation": z.round() + 0.0}));
            }
            Tool::Run(category, None) => self.tool = Tool::Run(category, Some(at)),
            Tool::Run(category, Some(a)) if a.dist(at) > 1.0 => self.section_run(view, category, a, at),
            Tool::DetailLine(_) => self.place_detail_line(view, at),
            _ => {}
        }
    }

    /// Split Element in section or elevation `view`: `element` cut at `at`, a point of the drawing plane. A run is cut at the
    /// point of its centre line drawn there (a riser at that height); anything else where the plane meets it.
    fn section_split(&mut self, view: Id, element: Id, at: P2) {
        let m = Arc::clone(&self.session.model);
        let Some(plane) = drawing_plane::DrawingPlane::of(&m, view) else { return };
        let point = match m.elements.get(element).and_then(|e| m.run_geom(e)) {
            Some(g) => {
                let (a, b) = (plane.project(g.a), plane.project(g.b));
                let d = b - a;
                let len2 = d.0 * d.0 + d.1 * d.1;
                if len2 < 1.0 {
                    self.status = Status {
                        text: crate::lang::t("This run points straight at the view: split it in a plan or another section").into(),
                        error: true,
                    };
                    return;
                }
                let t = (((at.0 - a.0) * d.0 + (at.1 - a.1) * d.1) / len2).clamp(0.0, 1.0);
                [g.a[0] + (g.b[0] - g.a[0]) * t, g.a[1] + (g.b[1] - g.a[1]) * t, g.a[2] + (g.b[2] - g.a[2]) * t]
            }
            None => plane.point(at),
        };
        self.run("split", json!({"id": element, "at": [point[0], point[1]], "z": point[2]}));
    }

    /// The run selected alone, with Modify, in section or elevation `id`: a grip on each end of it. A drag moves that end on
    /// the plane through it square to the view (along, up and down), or onto the end of another run it is let go near
    /// (`run_end`); the other end stays. What to paint over the view.
    pub(crate) fn run_grips(&mut self, ui: &Ui, response: &egui::Response, rect: Rect, view: &View, id: Id) -> Vec<egui::Shape> {
        let m = Arc::clone(&self.session.model);
        let picked = match self.selection.as_slice() {
            &[r] if self.tool == Tool::Modify => m.elements.get(r).filter(|e| e.run().is_some()).map(|e| (r, e)),
            _ => None,
        };
        let found = picked.and_then(|(rid, e)| Some((rid, e.run()?, m.run_geom(e)?, drawing_plane::DrawingPlane::of(&m, id)?)));
        let Some((rid, r, g, plane)) = found else {
            self.canvas.run_grip = None;
            return Vec::new();
        };
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + egui::vec2(x, y)
        };
        let end_of = |start: bool| if start { g.a } else { g.b };
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(start) = [true, false].into_iter().find(|s| screen(plane.project(end_of(*s))).distance(o) <= 8.0)
        {
            self.canvas.run_grip = Some((rid, start));
        }
        let held = self.canvas.run_grip.filter(|(h, _)| *h == rid).map(|(_, s)| s);
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let reach = 8.0 / view.scale;
        // Where the held end would go: onto another run's end near the cursor, else as far along and up as the cursor went.
        let target = |start: bool, q: P2| -> [f64; 3] {
            let from = end_of(start);
            run_end_near_but(&m, plane, q, reach, Some(rid)).map_or_else(
                || {
                    let d = plane.vector(q - plane.project(from));
                    [from[0] + d[0], from[1] + d[1], from[2] + d[2]]
                },
                |(_, p)| p,
            )
        };
        if response.drag_stopped()
            && let (Some(start), Some(q)) = (held, now)
        {
            self.canvas.run_grip = None;
            let (from, to) = (end_of(start), target(start, q));
            let base = m.elevation(r.level);
            let (xy, z) = if start { (r.start, base + r.offset) } else { (r.end, base + r.end_offset.unwrap_or(r.offset)) };
            let round = |x: f64| (x * 1e3).round() / 1e3 + 0.0;
            self.run(
                "run_end",
                json!({
                    "id": rid,
                    "end": if start { "start" } else { "end" },
                    "at": [round(xy.0 + to[0] - from[0]), round(xy.1 + to[1] - from[1])],
                    "z": round(z + to[2] - from[2]),
                }),
            );
        }
        let accent = crate::style::pal().accent;
        let mut ends = [plane.project(g.a), plane.project(g.b)];
        let mut shapes = Vec::new();
        if let (Some(start), Some(q)) = (held, now) {
            ends[usize::from(!start)] = plane.project(target(start, q));
            shapes.push(egui::Shape::line_segment([screen(ends[0]), screen(ends[1])], egui::Stroke::new(2.0, accent)));
        }
        for e in ends {
            let box_ = Rect::from_center_size(screen(e), egui::vec2(9.0, 9.0));
            shapes.push(egui::Shape::rect_filled(box_, 1.0, crate::style::pal().surface));
            shapes.push(egui::Shape::rect_stroke(box_, 1.0, egui::Stroke::new(1.5, accent), egui::StrokeKind::Middle));
        }
        shapes
    }

    /// A run of `category` drawn in section or elevation `view` from `a` to `b`, points of its drawing plane: at the true end of a
    /// run either lands on, else on the plane through its start, square to the view, so a riser drawn from a pipe's end stands
    /// over it wherever the pipe is. Its level is the highest at or under its lower end; then the tool goes on from `b`.
    fn section_run(&mut self, view: Id, category: &'static str, a: P2, b: P2) {
        let m = Arc::clone(&self.session.model);
        let Some(plane) = drawing_plane::DrawingPlane::of(&m, view) else { return };
        let pa = run_end_near(&m, plane, a, 0.5).map_or_else(|| plane.point(a), |(_, p)| p);
        let pb = run_end_near(&m, plane, b, 0.5).map_or_else(
            || {
                let d = plane.vector(b - a);
                [pa[0] + d[0], pa[1] + d[1], pa[2] + d[2]]
            },
            |(_, p)| p,
        );
        if self.run_between(category, pa, pb) {
            self.tool = Tool::Run(category, Some(b));
        }
    }

    /// A run of `category` from `pa` to `pb`, points in the model (its justification line's): upright where they are one over
    /// the other, on the highest level at or under its lower end. Whether it was made.
    pub(crate) fn run_between(&mut self, category: &'static str, pa: [f64; 3], pb: [f64; 3]) -> bool {
        let m = Arc::clone(&self.session.model);
        let round = |x: f64| (x * 1e3).round() / 1e3 + 0.0;
        let start = P2(round(pa[0]), round(pa[1]));
        let mut end = P2(round(pb[0]), round(pb[1]));
        // Straight up or down: one point in plan, so it stands.
        if start.dist(end) < 1.0 {
            end = start;
        }
        let low = pa[2].min(pb[2]);
        let mut levels = m.levels();
        levels.sort_by(|x, y| x.1.elevation.total_cmp(&y.1.elevation));
        let Some((level, elevation)) =
            levels.iter().rev().find(|(_, l)| l.elevation <= low + 1e-6).or(levels.first()).map(|(id, l)| (*id, l.elevation))
        else {
            self.status = Status { text: crate::lang::t("Make a level first: a run stands on one").into(), error: true };
            return false;
        };
        let mut p = match self.run_params(&m, category, level, start, end) {
            Ok(p) => p,
            Err(e) => {
                self.status = Status { text: e, error: true };
                return false;
            }
        };
        p["offset"] = json!(round(pa[2] - elevation));
        p["end_offset"] = json!(round(pb[2] - elevation));
        self.run(crate::structure::command(category), p).is_some()
    }

    pub(crate) fn vertical_enter(&mut self, view: Id) {
        if self.typed_length.is_empty() {
            if matches!(self.tool, Tool::DetailLine(_)) {
                self.finish_detail_line(view);
            }
            return;
        }
        let (Some(base), Some(cursor)) = (self.base(), self.canvas.cursor) else { return };
        let Some(length) = self.units.parse(&self.typed_length).filter(|n| n.is_finite() && *n > 0.0) else {
            self.status = Status { text: crate::lang::t("Enter a positive length.").into(), error: true };
            return;
        };
        if base.dist(cursor) <= 1e-6 {
            return;
        }
        let at = base + (cursor - base).unit() * length;
        self.vertical_point(view, at);
        self.clear_typed();
    }
}

/// The end of a run (its centre line's) nearest `q` in `plane`'s terms and within `reach` of it there, and where it is in the
/// model; of two ends drawn at one point, the one nearer the plane.
pub(crate) fn run_end_near(m: &Model, plane: drawing_plane::DrawingPlane, q: P2, reach: f64) -> Option<(P2, [f64; 3])> {
    run_end_near_but(m, plane, q, reach, None)
}

/// [`run_end_near`], leaving out the ends of run `skip`.
fn run_end_near_but(m: &Model, plane: drawing_plane::DrawingPlane, q: P2, reach: f64, skip: Option<Id>) -> Option<(P2, [f64; 3])> {
    let normal = [
        plane.right[1] * plane.up[2] - plane.right[2] * plane.up[1],
        plane.right[2] * plane.up[0] - plane.right[0] * plane.up[2],
        plane.right[0] * plane.up[1] - plane.right[1] * plane.up[0],
    ];
    let depth = |p: [f64; 3]| {
        ((p[0] - plane.origin[0]) * normal[0] + (p[1] - plane.origin[1]) * normal[1] + (p[2] - plane.origin[2]) * normal[2]).abs()
    };
    let mut best: Option<(f64, f64, P2, [f64; 3])> = None;
    for (&eid, e) in &m.elements {
        if Some(eid) == skip {
            continue;
        }
        let Some(g) = m.run_geom(e) else { continue };
        for p in [g.a, g.b] {
            let at = plane.project(p);
            let d = at.dist(q);
            if !d.is_finite() || d > reach {
                continue;
            }
            // Nearer on screen first, to the tenth of a millimetre; then nearer the plane.
            let key = ((d * 10.0).round(), depth(p));
            if best.is_none_or(|(bd, bz, ..)| key.0 < bd || (key.0 == bd && key.1 < bz)) {
                best = Some((key.0, key.1, at, p));
            }
        }
    }
    best.map(|(_, _, at, p)| (at, p))
}
