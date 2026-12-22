use super::*;

const VERTICAL: &str = r#"
section {"name":"Rotated", "start":[1000,2000], "end":[4000,6000]}
detail_line {"view":"Rotated", "start":[0,0], "end":[4000,0]}
detail_line {"view":"Rotated", "start":[0,2000], "end":[4000,2000]}
"#;

fn vertical() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(VERTICAL);
    let id = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(id));
    h.run();
    (h, id)
}

#[test]
fn vertical_tools_dimension_move_and_cancel_use_the_section_plane() {
    let (mut h, view) = vertical();
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    h.run();
    click(&mut h, P2(2000.0, 0.0));
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(4500.0, 1000.0));
    let ds = ids(&h, "dimension");
    assert_eq!(ds.len(), 1, "{}", h.state().status.text);
    assert_eq!(field(&h, ds[0], "values"), json!([2000.0]));
    let line = ids(&h, "line")[1];
    h.state_mut().selection = vec![line];
    h.state_mut().set_tool(Tool::Move(None));
    h.run();
    click(&mut h, P2(2000.0, 2000.0));
    key(&mut h, Key::Escape);
    assert_eq!(field(&h, ds[0], "values"), json!([2000.0]));
    h.state_mut().selection = vec![line];
    h.state_mut().set_tool(Tool::Move(None));
    h.run();
    click(&mut h, P2(2000.0, 2000.0));
    click(&mut h, P2(2000.0, 2500.0));
    assert_eq!(field(&h, ds[0], "values"), json!([2500.0]));
    assert_eq!(h.state().sheet, Sheet::Section(view));
}

#[test]
fn vertical_tools_draw_trim_numeric_move_history_and_switch_cancel() {
    let (mut h, view) = vertical();
    h.state_mut().set_tool(Tool::DetailLine(Vec::new()));
    h.run();
    click(&mut h, P2(2000.0, 500.0));
    click(&mut h, P2(2000.0, 1800.0));
    let made = *ids(&h, "line").last().unwrap();
    h.state_mut().set_tool(Tool::TrimTo { boundary: None, many: false });
    h.run();
    click(&mut h, P2(1000.0, 2000.0));
    click(&mut h, P2(2000.0, 1000.0));
    let end = |h: &Harness<BimApp>| match h.state().session.model.elements.get(made).unwrap() {
        Element::DetailLine(l) => l.curve.end(),
        _ => panic!(),
    };
    assert!(end(&h).dist(P2(2000.0, 2000.0)) < 0.01, "{}", h.state().status.text);
    h.state_mut().selection = vec![made];
    h.state_mut().set_tool(Tool::Move(None));
    h.run();
    // From the line's end, which a point snaps to as in a plan.
    click(&mut h, P2(2000.0, 2000.0));
    let cursor = h.state().screen(P2(2500.0, 2000.0));
    h.hover_at(cursor);
    h.run();
    h.event(Event::Text("250".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(end(&h).dist(P2(2250.0, 2000.0)) < 0.01, "{} {:?}", h.state().status.text, end(&h));
    h.state_mut().run("undo", json!({}));
    h.run();
    assert!(end(&h).dist(P2(2000.0, 2000.0)) < 0.01);
    h.state_mut().run("redo", json!({}));
    h.run();
    assert!(end(&h).dist(P2(2250.0, 2000.0)) < 0.01);
    h.state_mut().set_tool(Tool::Dimension(DimMode::Aligned, Vec::new()));
    h.run();
    click(&mut h, P2(1000.0, 2000.0));
    let plan = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Plan(plan));
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    assert_eq!(h.state().tool, Tool::Modify);
}

#[test]
fn vertical_tools_screenshots_in_both_profiles_and_three_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_VERTICAL_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (profile, name) in [(crate::style::Profile::Rev, "rev"), (crate::style::Profile::BimCraft, "bimcraft")] {
        for (theme, light, look) in
            [(egui::Theme::Light, false, "light"), (egui::Theme::Dark, false, "dark"), (egui::Theme::Dark, true, "dark-light")]
        {
            let mut h = harness(VERTICAL, 0.25, profile);
            h.ctx.set_theme(theme);
            h.state_mut().light_canvas = light;
            let view = ids(&h, "section")[0];
            let levels = h.state().session.model.levels().iter().map(|(id, _)| *id).collect::<Vec<_>>();
            h.state_mut().run("dimension", json!({"view":view,"refs":[{"id":levels[0]},{"id":levels[1]}],"at":[4400,1500]}));
            h.state_mut().open_sheet(Sheet::Section(view));
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("vertical-{name}-{look}.png"))).unwrap();
        }
    }
}

/// Pipes drawn in a section: a riser down from the end of a pipe that runs away from the view, standing over that end and not on
/// the section's plane; then a pipe across, on the plane, at the height clicked.
#[test]
fn a_section_draws_risers_from_a_pipes_end_and_pipes_across() {
    let mut h = app(r#"section {"name":"Along", "start":[0,1000], "end":[8000,1000]}
pipe {"points": [[2000, 3000], [2000, 6000]], "offset": 2700}"#);
    // The ends checked exactly: no fittings cutting them back.
    h.state_mut().auto_fittings = false;
    let view = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    let pipe_end = {
        let m = &h.state().session.model;
        let plane = bimcraft_core::drawing_plane::DrawingPlane::of(m, view).unwrap();
        let g = m.run_geom(m.elements.get(ids(&h, "pipe")[0]).unwrap()).unwrap();
        let near = if (g.a[1] - 1000.0).abs() < (g.b[1] - 1000.0).abs() { g.a } else { g.b };
        plane.project(near)
    };
    h.state_mut().set_tool(Tool::Run("pipe", None));
    h.run();
    click(&mut h, pipe_end);
    click(&mut h, P2(pipe_end.0, pipe_end.1 - 2000.0));
    key(&mut h, Key::Escape);
    let pipes = ids(&h, "pipe");
    assert_eq!(pipes.len(), 2, "{}", h.state().status.text);
    let riser = h.state().session.model.elements.get(pipes[1]).and_then(|e| e.run()).cloned().unwrap();
    assert_eq!((riser.start, riser.end), (P2(2000.0, 3000.0), P2(2000.0, 3000.0)), "it stands over the pipe's end");
    assert!((riser.offset - 2700.0).abs() < 0.01 && riser.end_offset.is_some_and(|z| (z - 700.0).abs() < 0.01), "{riser:?}");
    // Across the view, on its plane.
    h.state_mut().set_tool(Tool::Run("pipe", None));
    h.run();
    click(&mut h, P2(pipe_end.0 + 3000.0, pipe_end.1 - 1200.0));
    click(&mut h, P2(pipe_end.0 + 5000.0, pipe_end.1 - 1200.0));
    let pipes = ids(&h, "pipe");
    assert_eq!(pipes.len(), 3, "{}", h.state().status.text);
    let across = h.state().session.model.elements.get(pipes[2]).and_then(|e| e.run()).cloned().unwrap();
    assert!((across.start.1 - 1000.0).abs() < 0.01 && (across.end.1 - 1000.0).abs() < 0.01, "on the plane: {across:?}");
    assert!((across.start.0 - across.end.0).abs() > 1999.0 && (across.offset - 1500.0).abs() < 0.01, "{across:?}");
    assert_eq!(h.state().sheet, Sheet::Section(view));
    // Split Element in the section: the riser at a height, the pipe across where it's clicked.
    key(&mut h, Key::Escape);
    h.state_mut().set_tool(Tool::Split);
    h.run();
    click(&mut h, P2(pipe_end.0, pipe_end.1 - 1000.0));
    click(&mut h, P2(pipe_end.0 + 4000.0, pipe_end.1 - 1200.0));
    assert_eq!(ids(&h, "pipe").len(), 5, "{}", h.state().status.text);
    let m = &h.state().session.model;
    let riser = m.elements.get(pipes[1]).and_then(|e| e.run()).cloned().unwrap();
    assert!(riser.end_offset.is_some_and(|z| (z - 1700.0).abs() < 0.5), "cut at its middle: {riser:?}");
}

/// A selected pipe's end in a section is a grip: dragged up, the pipe slopes; let go on another pipe's end, it joins it there.
#[test]
fn a_runs_end_drags_in_a_section_up_and_onto_another_runs_end() {
    let mut h = app(r#"section {"name":"Along", "start":[0,1000], "end":[8000,1000]}
pipe {"points": [[1000, 1000], [3000, 1000]], "offset": 2000}
pipe {"points": [[5000, 3000], [5000, 6000]], "offset": 3000}"#);
    let view = ids(&h, "section")[0];
    let (first, second) = (ids(&h, "pipe")[0], ids(&h, "pipe")[1]);
    h.state_mut().open_sheet(Sheet::Section(view));
    h.run();
    let plane = bimcraft_core::drawing_plane::DrawingPlane::of(&h.state().session.model, view).unwrap();
    let at = |p: [f64; 3]| plane.project(p);
    let run = |h: &Harness<BimApp>| h.state().session.model.elements.get(first).and_then(|e| e.run()).cloned().unwrap();
    click(&mut h, at([2000.0, 1000.0, 2000.0]));
    assert_eq!(h.state().selection, [first]);
    // Its end 500 mm up.
    drag(&mut h, at([3000.0, 1000.0, 2000.0]), at([3000.0, 1000.0, 2500.0]));
    let r = run(&h);
    assert_eq!(r.end, P2(3000.0, 1000.0), "{}", h.state().status.text);
    assert!(r.end_offset.is_some_and(|z| (z - 2500.0).abs() < 1.0), "{r:?}");
    assert_eq!(h.state().selection, [first], "the grip took the drag, not a selection box");
    // Onto the end of the pipe that runs away from the view: at that end, wherever it is.
    let far = at([5000.0, 3000.0, 3000.0]);
    drag(&mut h, at([3000.0, 1000.0, 2500.0]), P2(far.0 - 5.0, far.1 + 5.0));
    let r = run(&h);
    assert_eq!(r.end, P2(5000.0, 3000.0), "{}", h.state().status.text);
    assert!(r.end_offset.is_some_and(|z| (z - 3000.0).abs() < 0.01), "{r:?}");
    assert!(h.state().session.model.elements.get(second).is_some());
}
