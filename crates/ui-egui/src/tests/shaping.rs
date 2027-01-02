//! What is drawn in place, the Draw panel on every tool that takes a path, and the points dragged in the 3D view, as a user does.

use super::modelling::{made, on_tab, said, select};
use super::*;
use crate::Tab;
use crate::draw::Shape;
use bimcraft_core::model::Element;

fn enter(h: &mut Harness<BimApp>) {
    h.key_press(Key::Enter);
    h.run();
}

fn volume(h: &Harness<BimApp>, id: u64) -> f64 {
    let of = |[a, b, c]: [[f64; 3]; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    bimcraft_core::view3d::element_triangles(&h.state().session.model, id).into_iter().map(|(t, _)| of(t)).sum::<f64>() / 6e9
}

#[test]
fn a_form_is_drawn_in_place_with_any_shape_and_edited() {
    let mut h = wide("");
    on_tab(&mut h, Tab::Massing, "In-Place", "Model In-Place");
    press(&mut h, "Rectangle");
    click(&mut h, P2(-2000.0, -1000.0));
    click(&mut h, P2(0.0, 1000.0));
    let one = ids(&h, "component");
    assert_eq!(one.len(), 1, "{}", said(&h));
    assert!((volume(&h, one[0]) - 12.0).abs() < 0.01, "{}", volume(&h, one[0]));
    // A circle, its tool still on.
    press(&mut h, "Circle");
    click(&mut h, P2(2000.0, 0.0));
    click(&mut h, P2(3000.0, 0.0));
    let two = ids(&h, "component");
    assert_eq!(two.len(), 2, "{}", said(&h));
    assert!((volume(&h, two[1]) - 3.0 * std::f64::consts::PI).abs() < 0.2, "{}", volume(&h, two[1]));
    // Edit changes its height.
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    select(&mut h, &one);
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Height", "1500");
    press(&mut h, "OK");
    assert!((volume(&h, one[0]) - 6.0).abs() < 0.01, "{} {}", said(&h), volume(&h, one[0]));
}

#[test]
fn a_path_goes_from_lines_to_arcs_and_back_and_picks_lines() {
    let mut h = wide("");
    h.state_mut().start_modelling("model_line");
    h.run();
    click(&mut h, P2(-3000.0, 0.0));
    click(&mut h, P2(-1000.0, 0.0));
    // An arc goes on from the line's end.
    press(&mut h, "Start-End-Radius Arc");
    click(&mut h, P2(1000.0, 0.0));
    click(&mut h, P2(0.0, 1000.0));
    assert!(h.state().drawing.drawn.len() > 5, "{}", h.state().drawing.drawn.len());
    press(&mut h, "Line");
    click(&mut h, P2(3000.0, 0.0));
    enter(&mut h);
    let line = ids(&h, "component");
    assert_eq!(line.len(), 1, "{}", said(&h));
    let Some(Element::Component(c)) = h.state().session.model.elements.get(line[0]) else { panic!() };
    let v = serde_json::to_value(c.made.as_deref()).unwrap();
    let path = v["solid"]["path"].as_array().unwrap();
    assert!(path.len() > 8, "{path:?}");
    // Esc drops what is drawn, then the tool.
    click(&mut h, P2(0.0, 2000.0));
    h.key_press(Key::Escape);
    h.run();
    assert!(matches!(&h.state().tool, Tool::Make(_, p) if p.is_empty()) && h.state().drawing.drawn.is_empty());
    h.key_press(Key::Escape);
    h.run();
    assert!(matches!(h.state().tool, Tool::Modify));
}

#[test]
fn a_mass_and_a_railing_take_the_draw_panel_too() {
    let mut h = wide("");
    h.state_mut().set_tool(Tool::Mass(Vec::new()));
    h.run();
    press(&mut h, "Rectangle");
    click(&mut h, P2(-2000.0, -1000.0));
    click(&mut h, P2(2000.0, 1000.0));
    assert_eq!(ids(&h, "mass").len(), 1, "{}", said(&h));
    h.state_mut().set_tool(Tool::Railing(Vec::new()));
    h.run();
    press(&mut h, "Circle");
    click(&mut h, P2(3500.0, 2000.0));
    click(&mut h, P2(4200.0, 2000.0));
    let r = ids(&h, "railing");
    assert_eq!(r.len(), 1, "{}", said(&h));
    let Some(Element::Railing(r)) = h.state().session.model.elements.get(r[0]) else { panic!() };
    assert_eq!(r.path.first(), r.path.last(), "it goes round");
    // Lines, their corner rounded.
    press(&mut h, "Line");
    for p in [P2(-4000.0, 2000.0), P2(-4000.0, 3000.0), P2(-2000.0, 3000.0)] {
        click(&mut h, p);
    }
    h.state_mut().drawing.radius = "500".into();
    press(&mut h, "Fillet Arc");
    click(&mut h, P2(-4000.0, 3000.0));
    enter(&mut h);
    let r = ids(&h, "railing");
    assert_eq!(r.len(), 2, "{}", said(&h));
    let Some(Element::Railing(r)) = h.state().session.model.elements.get(r[1]) else { panic!() };
    assert!(r.path.len() > 5, "{:?}", r.path);
    assert_eq!(h.state().drawing.path, Shape::Fillet);
}

#[test]
fn picked_lines_go_round_an_outline() {
    let mut h = wide("");
    let walls = made(&mut h, "wall", json!({"points": [[-2000, -1000], [2000, -1000], [2000, 1000], [-2000, 1000]], "closed": true}));
    assert_eq!(walls.len(), 4);
    h.state_mut().start_modelling("model_in_place");
    h.run();
    press(&mut h, "Pick Lines");
    for p in [P2(500.0, -1100.0), P2(2100.0, 200.0), P2(500.0, 1100.0), P2(-2100.0, 200.0)] {
        click(&mut h, p);
    }
    if ids(&h, "component").is_empty() {
        enter(&mut h);
    }
    assert_eq!(ids(&h, "component").len(), 1, "{} {:?}", said(&h), h.state().drawing.drawn);
}

#[test]
fn an_opening_a_split_face_and_a_region_are_drawn_on_what_is_selected() {
    let mut h = wide("");
    let floor = made(&mut h, "floor", json!({"boundary": [[-3000, -2000], [3000, -2000], [3000, 2000], [-3000, 2000]]}));
    let was = volume(&h, floor[0]);
    h.state_mut().start_modelling("cut_openings");
    assert!(h.state().status.error, "nothing selected");
    select(&mut h, &floor);
    h.state_mut().start_modelling("cut_openings");
    h.run();
    press(&mut h, "Rectangle");
    click(&mut h, P2(-1000.0, -500.0));
    click(&mut h, P2(1000.0, 500.0));
    assert!(volume(&h, floor[0]) < was - 0.1, "{}", said(&h));
    // Its void, by the right-click menu's item.
    select(&mut h, &floor);
    assert!(h.state().context_items().iter().flatten().any(|i| i.action == crate::context::Action::SelectVoids));
    h.state_mut().start_modelling("voids_in");
    h.run();
    assert_eq!(h.state().selection.len(), 1);
    assert_ne!(h.state().selection[0], floor[0]);
    select(&mut h, &floor);
    h.state_mut().start_modelling("split_face");
    h.run();
    press(&mut h, "Rectangle");
    click(&mut h, P2(1500.0, -1500.0));
    click(&mut h, P2(2500.0, 1500.0));
    assert_eq!(ids(&h, "component").len(), 2, "{}", said(&h));
    h.state_mut().set_tool(Tool::Modify);
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 2500], [3000, 2500]], "height": 3000}));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Facade, "Faces", "Split Face");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 3, "{}", said(&h));
}

#[test]
fn the_facade_tab_makes_curtain_systems_and_mullion_types() {
    let mut h = wide("");
    let form =
        made(&mut h, "model_in_place", json!({"boundary": [[-2000, -1000], [2000, -1000], [2000, 1000], [-2000, 1000]], "height": 6000}));
    select(&mut h, &form);
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Curtain System");
    type_into(&mut h, "Spacing Across", "1000");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 2, "{}", said(&h));
    select(&mut h, &[]);
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Mullion Types");
    choose(&mut h, "Profile", "Tee");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert!(m.types.mullion.values().any(|t| t.section() == Some(&bimcraft_core::curtain::Section::Tee)), "{}", said(&h));
}

#[test]
fn a_panel_type_takes_a_form_and_one_made_of_what_is_selected() {
    let mut h = wide("");
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]], "type": "Curtain Wall", "height": 3000}));
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Panel Types");
    choose(&mut h, "Panel Form", "Louvred");
    type_into(&mut h, "Blade Spacing", "150");
    press(&mut h, "OK");
    let panel = |h: &Harness<BimApp>| h.state().session.model.types.curtain_panel["Glazed"].clone();
    let t = panel(&h);
    let louvred = |t: &bimcraft_core::curtain::CurtainPanelType| matches!(t.form, Some(bimcraft_core::curtain::PanelForm::Louvred { spacing, .. }) if spacing == 150.0);
    assert!(louvred(&t), "{}", said(&h));
    assert_eq!(t.thickness, 75.0, "as deep as its blades");
    // Flat again, as thick as is typed.
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Panel Types");
    choose(&mut h, "Panel Form", "Flat");
    type_into(&mut h, "Thickness", "24");
    press(&mut h, "OK");
    assert!(panel(&h).form.is_none(), "{}", said(&h));
    // What is modelled in place, as a panel.
    let form = made(&mut h, "model_in_place", json!({"boundary": [[-500, 4000], [500, 4000], [300, 4100], [-300, 4100]], "height": 900}));
    select(&mut h, &form);
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Panel from Model");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    let made = m.types.curtain_panel.iter().find(|(_, t)| matches!(t.form, Some(bimcraft_core::curtain::PanelForm::Family { .. })));
    assert!(made.is_some_and(|(_, t)| t.thickness == 100.0), "{}", said(&h));
    // The drop-down has it before the equipment every project starts with.
    let Some(bimcraft_core::curtain::PanelForm::Family { family, .. }) = made.and_then(|(_, t)| t.form.as_ref()) else { panic!() };
    let listed = crate::panelform::FormDraft::families(m);
    let place = |n: &str| listed.iter().position(|l| l.starts_with(n)).unwrap();
    assert!(place(family) < place("Air Handling Unit"), "{listed:?}");
    let _ = wall;
}

#[test]
fn selections_are_saved_and_come_back() {
    let mut h = wide("");
    let walls = made(&mut h, "wall", json!({"points": [[-2000, 0], [0, 0], [0, 2000]]}));
    select(&mut h, &walls);
    h.state_mut().start_modelling("selection_set");
    h.run();
    type_into(&mut h, "Name", "Two walls");
    press(&mut h, "OK");
    assert_eq!(h.state().selection.to_vec(), walls);
    select(&mut h, &[]);
    h.state_mut().pick_selection("Two walls");
    assert_eq!(h.state().selection.to_vec(), walls);
}

#[test]
fn layouts_columns_and_downpipes_take_their_clicks() {
    let mut h = wide("");
    let grids = ids(&h, "grid").len();
    h.state_mut().start_modelling("grid_system");
    h.run();
    type_into(&mut h, "Spacings Across:", "2*2000");
    type_into(&mut h, "Spacings Up:", "2000");
    click(&mut h, P2(-2000.0, -1000.0));
    assert_eq!(ids(&h, "grid").len(), grids + 5, "{}", said(&h));
    h.state_mut().start_modelling("slanted_column");
    h.run();
    click(&mut h, P2(-500.0, -500.0));
    click(&mut h, P2(700.0, 500.0));
    h.state_mut().start_modelling("downpipe");
    h.run();
    click(&mut h, P2(3000.0, 1500.0));
    assert_eq!(ids(&h, "component").len(), 2, "{}", said(&h));
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 2500], [3000, 2500]], "height": 3000}));
    let was = volume(&h, wall[0]);
    h.state_mut().start_modelling("wall_niche");
    h.run();
    click(&mut h, P2(0.0, 2450.0));
    assert!(volume(&h, wall[0]) < was, "{}", said(&h));
}

/// Drags handle `which` of element `id` in the 3D view by `by` points on screen.
fn drag_handle(h: &mut Harness<BimApp>, id: u64, which: bimcraft_core::handles::Handle, by: egui::Vec2) {
    use bimcraft_core::handles;
    let q = handles::of(&h.state().session.model, id).into_iter().find(|(x, _)| *x == which).expect("the handle").1;
    let from = h.state().screen3(q);
    drag_screen(h, from, from + by, PointerButton::Primary);
}

#[test]
fn a_slab_and_a_form_are_shaped_by_their_points_in_3d() {
    use bimcraft_core::handles::Handle;
    let mut h = wide("");
    let floor = made(&mut h, "floor", json!({"boundary": [[-3000, -2000], [3000, -2000], [3000, 2000], [-3000, 2000]]}));
    let form =
        made(&mut h, "model_in_place", json!({"boundary": [[-1000, -1000], [1000, -1000], [1000, 1000], [-1000, 1000]], "height": 1500}));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.run();
    select(&mut h, &floor);
    let was = volume(&h, floor[0]);
    drag_handle(&mut h, floor[0], Handle::Vertex(1), vec2(60.0, 0.0));
    assert!((volume(&h, floor[0]) - was).abs() > 0.01, "{}", said(&h));
    select(&mut h, &form);
    let was = volume(&h, form[0]);
    drag_handle(&mut h, form[0], Handle::Top, vec2(0.0, -50.0));
    assert!(volume(&h, form[0]) > was + 0.01, "{}", said(&h));
}

#[test]
fn what_has_no_points_of_its_own_and_several_together_move_and_turn_by_a_gizmo_in_3d() {
    let mut h = wide("");
    let walls = made(&mut h, "wall", json!({"points": [[-2000, 0], [0, 0]], "height": 1500}));
    let floor = made(&mut h, "floor", json!({"boundary": [[-2000, 500], [0, 500], [0, 1500], [-2000, 1500]]}));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.run();
    let both = [walls[0], floor[0]];
    let boxed = |h: &Harness<BimApp>, id: u64| {
        let t = bimcraft_core::view3d::element_triangles(&h.state().session.model, id);
        let p: Vec<[f64; 3]> = t.iter().flat_map(|(t, _)| *t).collect();
        let of = |f: fn(f64, f64) -> f64, from: f64| [0, 1, 2].map(|i| p.iter().map(|q| q[i]).fold(from, f));
        [of(f64::min, f64::INFINITY), of(f64::max, f64::NEG_INFINITY)]
    };
    // Up, by the arrow: both rise as much.
    select(&mut h, &both);
    let was = both.map(|id| boxed(&h, id));
    let middle = |h: &Harness<BimApp>| {
        let [a, b] = both.map(|id| boxed(h, id));
        let lo: [f64; 3] = std::array::from_fn(|i| a[0][i].min(b[0][i]));
        let hi: [f64; 3] = std::array::from_fn(|i| a[1][i].max(b[1][i]));
        h.state().screen3(std::array::from_fn(|i| f64::midpoint(lo[i], hi[i])))
    };
    let c = middle(&h);
    drag_screen(&mut h, c - vec2(0.0, 40.0), c - vec2(0.0, 90.0), PointerButton::Primary);
    let now = both.map(|id| boxed(&h, id));
    let rise = now[0][0][2] - was[0][0][2];
    assert!(rise > 50.0 && (now[1][0][2] - was[1][0][2] - rise).abs() < 0.01, "{} {was:?} {now:?}", said(&h));
    assert_eq!(h.state().selection, both, "they stay selected");
    // Over the level, by the middle.
    let c = middle(&h);
    drag_screen(&mut h, c, c + vec2(50.0, 0.0), PointerButton::Primary);
    let then = both.map(|id| boxed(&h, id));
    let by = |k: usize| P2(then[k][0][0] - now[k][0][0], then[k][0][1] - now[k][0][1]);
    assert!(by(0).0.hypot(by(0).1) > 50.0 && (by(0) - by(1)).0.abs() < 0.01 && then[0][0][2] == now[0][0][2], "{}", said(&h));
    // Round, by the point under it.
    let c = middle(&h);
    let knob = c + vec2(-0.55, 0.85) * 58.0;
    drag_screen(&mut h, knob, knob + vec2(40.0, 10.0), PointerButton::Primary);
    let Some(Element::Wall(w)) = h.state().session.model.elements.get(walls[0]) else { panic!() };
    let angle = (w.end - w.start).1.atan2((w.end - w.start).0).to_degrees();
    assert!(angle.abs() > 1.0 && (angle / 5.0 - (angle / 5.0).round()).abs() < 1e-3, "{angle} {}", said(&h));
    // One alone with points of its own has those.
    let undone = h.state().session.model.elements.len();
    select(&mut h, &walls);
    assert!(h.state().orbit.hot_gizmo.is_none() && undone == h.state().session.model.elements.len());
}

#[test]
fn the_draw_panel_works_in_the_3d_view_on_the_face_drawn_on() {
    let mut h = wide("");
    let floor = made(&mut h, "floor", json!({"boundary": [[-3000, -2000], [3000, -2000], [3000, 2000], [-3000, 2000]], "offset": 500}));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.run();
    let at = |h: &mut Harness<BimApp>, x: f64, y: f64| {
        let q = h.state().screen3([x, y, 500.0]);
        h.hover_at(q);
        h.run();
        h.drag_at(q);
        h.drop_at(q);
        h.run();
    };
    on_tab(&mut h, Tab::Massing, "In-Place", "Model In-Place");
    assert!(matches!(h.state().tool, Tool::Make("model_in_place", _)), "{}", said(&h));
    assert!(!h.state().prompt().contains("plan views"), "{}", h.state().prompt());
    press(&mut h, "Rectangle");
    at(&mut h, -2000.0, -1000.0);
    at(&mut h, 0.0, 1000.0);
    let form = ids(&h, "component");
    assert_eq!(form.len(), 1, "{}", said(&h));
    // A snap may land a click a little off where it was meant.
    assert!((volume(&h, form[0]) - 12.0).abs() < 0.5, "{}", volume(&h, form[0]));
    let low = bimcraft_core::view3d::element_triangles(&h.state().session.model, form[0]);
    let low = low.iter().flat_map(|(t, _)| t).map(|p| p[2]).fold(f64::INFINITY, f64::min);
    assert!((low - 500.0).abs() < 1.0, "on the slab: {low}");
    h.state_mut().set_tool(Tool::Railing(Vec::new()));
    h.run();
    press(&mut h, "Line");
    at(&mut h, 1000.0, -1500.0);
    at(&mut h, 2000.0, -1500.0);
    press(&mut h, "Start-End-Radius Arc");
    at(&mut h, 2000.0, 500.0);
    at(&mut h, 2800.0, -500.0);
    enter(&mut h);
    let r = ids(&h, "railing");
    assert_eq!(r.len(), 1, "{}", said(&h));
    let Some(Element::Railing(r)) = h.state().session.model.elements.get(r[0]) else { panic!() };
    assert!(r.path.len() > 5 && (r.base_offset - 500.0).abs() < 1.0, "{} {:?}", r.base_offset, r.path);
    assert_eq!(floor.len(), 1);
}

#[test]
fn pick_lines_takes_a_slab_s_edge_in_3d() {
    let mut h = wide("");
    made(&mut h, "floor", json!({"boundary": [[-3000, -2000], [3000, -2000], [3000, 2000], [-3000, 2000]], "offset": 500}));
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.run();
    h.state_mut().set_tool(Tool::Railing(Vec::new()));
    h.run();
    press(&mut h, "Pick Lines");
    let q = h.state().screen3([0.0, -1800.0, 500.0]);
    h.hover_at(q);
    h.run();
    h.drag_at(q);
    h.drop_at(q);
    h.run();
    enter(&mut h);
    let r = ids(&h, "railing");
    assert_eq!(r.len(), 1, "{}", said(&h));
    let Some(Element::Railing(r)) = h.state().session.model.elements.get(r[0]) else { panic!() };
    assert_eq!(r.path.len(), 2);
    assert!(r.path.iter().all(|p| (p.1 + 2000.0).abs() < 1.0), "{:?}", r.path);
}

#[test]
fn cladding_mesh_and_steel_connections_are_made_from_their_buttons_and_edited() {
    let mut h = wide("");
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]], "height": 3000}));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Cladding");
    type_into(&mut h, "Panel Width", "1000");
    press(&mut h, "OK");
    let clad = ids(&h, "component");
    assert_eq!(clad.len(), 1, "{}", said(&h));
    select(&mut h, &clad);
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Stagger (0 to 1)", "0.5");
    press(&mut h, "OK");
    let made_now = |h: &Harness<BimApp>, id: u64| match h.state().session.model.elements.get(id) {
        Some(Element::Component(c)) => serde_json::to_value(c.made.as_deref().unwrap()).unwrap(),
        _ => panic!("{id} isn't a component"),
    };
    let v = made_now(&h, clad[0]);
    assert_eq!((v["stagger"].as_f64(), v["across"].as_f64()), (Some(0.5), Some(1000.0)), "{}", said(&h));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Structure, "Members & Joints", "Reinforcement Mesh");
    press(&mut h, "OK");
    let all = ids(&h, "component");
    assert_eq!(all.len(), 3, "{}", said(&h));
    select(&mut h, &all[2..]);
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Spacing", "100");
    press(&mut h, "OK");
    assert_eq!(made_now(&h, all[2])["mesh"]["spacing"], json!([100.0, 100.0]), "{}", said(&h));
    let beam = made(&mut h, "beam", json!({"points": [[-2000, 3000], [2000, 3000]], "offset": 3000}));
    select(&mut h, &beam);
    on_tab(&mut h, Tab::Structure, "Members & Joints", "Steel Connection");
    choose(&mut h, "Kind", "Haunch");
    press(&mut h, "OK");
    let all = ids(&h, "component");
    assert_eq!(all.len(), 5, "{}", said(&h));
    select(&mut h, &all[4..]);
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Bolt Rows", "4");
    press(&mut h, "OK");
    let v = made_now(&h, all[4]);
    assert_eq!((v["joining"].as_str(), v["sizes"]["rows"].as_u64()), (Some("haunch"), Some(4)), "{}", said(&h));
    let side = made(&mut h, "beam", json!({"points": [[0, 3000], [0, 6000]], "offset": 3000}));
    let was = volume(&h, side[0]);
    select(&mut h, &[side[0], beam[0]]);
    on_tab(&mut h, Tab::Structure, "Members & Joints", "Cope");
    type_into(&mut h, "Clearance", "20");
    press(&mut h, "OK");
    assert!(volume(&h, side[0]) < was, "{}", said(&h));
}

/// Pictures of the window for a look by eye: `BIMCRAFT_SHAPING_DUMP=<folder>`.
#[test]
fn shaping_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHAPING_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = wide("");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        let wall = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]], "height": 3000}));
        let floor = made(&mut h, "floor", json!({"boundary": [[-3000, 500], [3000, 500], [3000, 3500], [-3000, 3500]]}));
        made(&mut h, "cladding", json!({"ids": wall, "across": 1000, "up": 600, "stagger": 0.5}));
        let shot = |h: &mut Harness<BimApp>, name: &str| {
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        };
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        h.run();
        select(&mut h, &[wall[0], floor[0]]);
        h.state_mut().tab = Tab::Facade;
        shot(&mut h, "gizmo");
        select(&mut h, &floor);
        h.state_mut().tab = Tab::Structure;
        shot(&mut h, "points");
        select(&mut h, &wall);
        on_tab(&mut h, Tab::Facade, "Curtain & Mullions", "Curtain System");
        shot(&mut h, "dialog");
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().start_modelling("model_in_place");
        shot(&mut h, "draw");
        let mut h = super::app("");
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.run();
        press(&mut h, "Build ▾");
        shot(&mut h, "list");
    }
}
