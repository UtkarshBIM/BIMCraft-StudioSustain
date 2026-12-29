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
    let form = made(&mut h, "model_in_place", json!({"boundary": [[-2000, -1000], [2000, -1000], [2000, 1000], [-2000, 1000]], "height": 6000}));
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
    let form = made(&mut h, "model_in_place", json!({"boundary": [[-1000, -1000], [1000, -1000], [1000, 1000], [-1000, 1000]], "height": 1500}));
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
