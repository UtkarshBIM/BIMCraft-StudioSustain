//! The modelling tools of `modelling.rs`: from their tab's button or their keys, through their window or the clicks they take, to
//! what they make; Edit on what they made; a cable tray type's shape in Type Properties.

use super::*;
use bimcraft_core::model::Element;

use crate::Tab;

/// The tool `label` of the ribbon tab `tab`, from its panel's list where a narrow ribbon has folded it.
pub(super) fn on_tab(h: &mut Harness<BimApp>, tab: crate::Tab, panel: &str, label: &str) {
    h.state_mut().tab = tab;
    h.run();
    press_in_panel(h, panel, label);
}

pub(super) fn made(h: &mut Harness<BimApp>, command: &str, p: Value) -> Vec<u64> {
    let v = h.state_mut().session.execute(command, &p).unwrap_or_else(|e| panic!("{e}"));
    h.run();
    v["ids"].as_array().map_or_else(|| v["id"].as_u64().into_iter().collect(), |a| a.iter().filter_map(Value::as_u64).collect())
}

pub(super) fn select(h: &mut Harness<BimApp>, ids: &[u64]) {
    h.state_mut().selection = ids.to_vec();
    h.run();
}

pub(super) fn said(h: &Harness<BimApp>) -> String {
    h.state().status.text.clone()
}

#[test]
fn parallel_runs_and_hangers_ask_in_a_window_and_go_along_the_selection() {
    let mut h = app("");
    let pipe = made(&mut h, "pipe", json!({"points": [[0, 0], [4000, 0]], "offset": 2500}));
    // Nothing selected: it says what to do.
    on_tab(&mut h, Tab::Plumbing, "Along Runs", "Parallel Runs");
    assert!(h.state().status.error, "{}", said(&h));
    select(&mut h, &pipe);
    on_tab(&mut h, Tab::Plumbing, "Along Runs", "Parallel Runs");
    type_into(&mut h, "Horizontal Number", "3");
    type_into(&mut h, "Horizontal Offset", "300");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "pipe").len(), 3, "{}", said(&h));
    select(&mut h, &pipe);
    on_tab(&mut h, Tab::Plumbing, "Along Runs", "Hanger");
    type_into(&mut h, "Spacing", "nothing");
    press(&mut h, "OK");
    assert!(h.query_by_label("Horizontal Number").is_none() && h.state().modelling.is_open(), "a bad length keeps it open");
    type_into(&mut h, "Spacing", "1000");
    press(&mut h, "OK");
    let hangers = ids(&h, "component");
    assert_eq!(hangers.len(), 5, "{}", said(&h));
    // What it made is selected, and Edit changes it.
    assert_eq!(h.state().selection.len(), 5);
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Rod Diameter", "16");
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert!(hangers.iter().all(|i| matches!(m.elements.get(*i), Some(Element::Component(c)) if c.family.contains("M16"))), "{}", said(&h));
}

#[test]
fn a_flexible_duct_is_drawn_by_clicks_and_ended_with_enter() {
    let mut h = app("");
    shortcut(&mut h, "FD");
    assert!(matches!(h.state().tool, Tool::Make("flex_duct", _)), "{}", said(&h));
    type_into(&mut h, "Diameter:", "200");
    for p in [P2(-2000.0, 0.0), P2(0.0, 800.0), P2(2000.0, 0.0)] {
        click(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(ids(&h, "component").len(), 1, "{}", said(&h));
    // The tool stays on for the next; Esc leaves its points, then the tool.
    click(&mut h, P2(-2000.0, 2000.0));
    h.key_press(Key::Escape);
    h.run();
    assert!(matches!(&h.state().tool, Tool::Make(_, p) if p.is_empty()));
    h.key_press(Key::Escape);
    h.run();
    assert!(matches!(h.state().tool, Tool::Modify));
}

#[test]
fn an_array_and_a_split_with_a_gap_take_clicks() {
    let mut h = wide("");
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]]}));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Modify, "Modify", "Array");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(0.0, 1500.0));
    assert_eq!(ids(&h, "wall").len(), 2, "{}", said(&h));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Modify, "Modify", "Split with Gap");
    click(&mut h, P2(500.0, 0.0));
    assert_eq!(ids(&h, "wall").len(), 3, "{}", said(&h));
}

#[test]
fn structure_goes_on_the_grids_and_fills_an_outline() {
    let mut h = app("");
    for (n, a, b) in [
        ("1", [-3000, -3000], [-3000, 3000]),
        ("2", [3000, -3000], [3000, 3000]),
        ("A", [-4000, -2000], [4000, -2000]),
        ("B", [-4000, 2000], [4000, 2000]),
    ] {
        made(&mut h, "grid", json!({"name": n, "start": a, "end": b}));
    }
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Columns at Grids");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "structuralcolumn").len(), 4, "{}", said(&h));
    select(&mut h, &[]);
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Beams on Grids");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "beam").len(), 4, "{}", said(&h));
    select(&mut h, &[]);
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Beam System");
    for p in [P2(-2500.0, -1500.0), P2(2500.0, -1500.0), P2(2500.0, 1500.0), P2(-2500.0, 1500.0)] {
        click(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    assert!(ids(&h, "beam").len() > 6, "{}", said(&h));
    let columns = ids(&h, "structuralcolumn");
    let before = ids(&h, "beam").len();
    select(&mut h, &columns[..2]);
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Brace");
    assert_eq!(ids(&h, "beam").len(), before + 1, "between the two selected, at once: {}", said(&h));
}

#[test]
fn a_wall_sweep_and_model_text_come_from_the_architecture_tab() {
    let mut h = app("");
    let wall = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]]}));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Architecture, "Build", "Wall Sweep");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 1, "{}", said(&h));
    select(&mut h, &[]);
    on_tab(&mut h, Tab::Architecture, "Build", "Model Text");
    type_into(&mut h, "Text:", "EXIT");
    click(&mut h, P2(-1000.0, 1500.0));
    let made = ids(&h, "component");
    assert_eq!(made.len(), 2, "{}", said(&h));
    let m = &h.state().session.model;
    assert!(made.iter().any(|i| matches!(m.elements.get(*i), Some(Element::Component(c)) if matches!(c.made.as_deref(), Some(bimcraft_core::made::Made::Text { text, .. }) if text == "EXIT"))));
}

#[test]
fn openings_are_made_for_every_run_with_nothing_selected() {
    let mut h = app("");
    made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]]}));
    made(&mut h, "duct", json!({"points": [[0, -2000], [0, 2000]], "offset": 2000}));
    select(&mut h, &[]);
    on_tab(&mut h, Tab::Hvac, "Along Runs", "Openings for Runs");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "window").len(), 1, "{}", said(&h));
    assert!(said(&h).starts_with("1 openings in walls and 0 in slabs"), "{}", said(&h));
}

#[test]
fn a_cable_tray_type_is_a_ladder_a_perforated_one_or_a_box() {
    use bimcraft_core::trays::Kind;
    let mut h = app("");
    let name = "Ladder 300 x 100";
    let tray = made(&mut h, "cable_tray", json!({"points": [[-2000, 0], [2000, 0]], "type": name}));
    let of = |h: &Harness<BimApp>| h.state().session.model.types.runs["cabletray"][name].tray;
    assert_eq!(of(&h).map(|t| t.kind), Some(Kind::Ladder));
    select(&mut h, &tray);
    press(&mut h, "Edit Type");
    type_into(&mut h, "Rung Spacing", "250");
    press(&mut h, "OK");
    assert_eq!(of(&h).map(|t| t.spacing), Some(250.0), "{}", said(&h));
    press(&mut h, "Edit Type");
    choose(&mut h, "Tray Shape", "Perforated");
    press(&mut h, "OK");
    assert_eq!(of(&h).map(|t| t.kind), Some(Kind::Perforated), "{}", said(&h));
    press(&mut h, "Edit Type");
    choose(&mut h, "Tray Shape", "Solid Box");
    press(&mut h, "OK");
    assert_eq!(of(&h), None, "{}", said(&h));
}

#[test]
fn a_pad_is_graded_in_the_selected_toposolid_and_a_soffit_put_under_a_roof() {
    let mut h = app("");
    let site = made(&mut h, "toposolid", json!({"boundary": [[-9000, -9000], [9000, -9000], [9000, 9000], [-9000, 9000]]}));
    on_tab(&mut h, Tab::Massing, "Modify Site", "Graded Region");
    assert!(h.state().status.error, "nothing selected: {}", said(&h));
    select(&mut h, &site);
    on_tab(&mut h, Tab::Massing, "Modify Site", "Graded Region");
    type_into(&mut h, "Elevation:", "500");
    for p in [P2(-2000.0, -1500.0), P2(2000.0, -1500.0), P2(2000.0, 1500.0), P2(-2000.0, 1500.0)] {
        click(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    let shaped = |h: &Harness<BimApp>| match h.state().session.model.elements.get(site[0]) {
        Some(Element::Toposolid(t)) => t.shape.points.len(),
        _ => 0,
    };
    assert!(shaped(&h) >= 8, "{}", said(&h));
    let roof = made(
        &mut h,
        "roof",
        json!({"boundary": [[-4000, -3000], [4000, -3000], [4000, 3000], [-4000, 3000]], "slope": 30, "overhang": 400}),
    );
    select(&mut h, &roof);
    on_tab(&mut h, Tab::Architecture, "Build", "Roof Soffit");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "ceiling").len(), 1, "{}", said(&h));
}

#[test]
fn a_tray_goes_around_a_beam_and_an_arrays_number_changes() {
    let mut h = app("");
    let tray = made(&mut h, "cable_tray", json!({"points": [[0, 0], [9000, 0]], "offset": 2500}));
    let beam = made(&mut h, "beam", json!({"points": [[4500, -2000], [4500, 2000]], "offset": 2600}));
    select(&mut h, &[tray[0], beam[0]]);
    on_tab(&mut h, Tab::Electrical, "Along Runs", "Route Around");
    type_into(&mut h, "Clearance", "100");
    press(&mut h, "OK");
    assert_eq!((ids(&h, "cabletray").len(), ids(&h, "component").len()), (5, 4), "{}", said(&h));
    let column = made(&mut h, "structural_column", json!({"at": [0, 5000]}));
    made(&mut h, "array", json!({"ids": column, "count": 3, "by": [1000, 0]}));
    select(&mut h, &column);
    on_tab(&mut h, Tab::Modify, "Modify Array", "Edit Array");
    type_into(&mut h, "Number", "6");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "structuralcolumn").len(), 6, "{}", said(&h));
}

#[test]
fn a_reveal_is_cut_in_the_selected_wall_and_a_pile_cap_placed_at_a_click() {
    let mut h = app("");
    let wall = made(&mut h, "wall", json!({"points": [[0, 0], [6000, 0]]}));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Architecture, "Build", "Wall Reveal");
    type_into(&mut h, "Offset from Base", "1000");
    press(&mut h, "OK");
    let reveal = ids(&h, "component");
    assert!(reveal.len() == 1 && h.state().selection == reveal, "{}", said(&h));
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Depth", "40");
    press(&mut h, "OK");
    assert!(!h.state().status.error, "{}", said(&h));
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Pile Cap");
    click(&mut h, P2(3000.0, 3000.0));
    assert_eq!((ids(&h, "footing").len(), ids(&h, "component").len()), (1, 5), "{}", said(&h));
}

#[test]
fn the_selected_columns_get_footings_and_base_plates() {
    let mut h = app("");
    let mut columns = made(&mut h, "structural_column", json!({"at": [0, 0], "height": 3000}));
    columns.extend(made(&mut h, "structural_column", json!({"at": [5000, 0], "height": 3000})));
    select(&mut h, &columns);
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Footings at Columns");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "footing").len(), 2, "{}", said(&h));
    select(&mut h, &columns);
    on_tab(&mut h, Tab::Structure, "Structural Layout", "Base Plates");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 2, "{}", said(&h));
}

#[test]
fn what_is_joined_offers_unjoin_and_switch() {
    let mut h = wide("");
    let mut both = made(&mut h, "wall", json!({"points": [[-3000, 0], [3000, 0]]}));
    both.extend(made(&mut h, "structural_column", json!({"at": [0, 0]})));
    select(&mut h, &both);
    h.state_mut().tab = Tab::Modify;
    h.run();
    assert!(h.query_by_label("Unjoin Geometry").is_none(), "nothing is joined yet");
    press_in_panel(&mut h, "Geometry", "Join Geometry");
    assert_eq!(h.state().session.model.cuts.len(), 1, "{}", said(&h));
    press_in_panel(&mut h, "Geometry", "Switch Join Order");
    press_in_panel(&mut h, "Geometry", "Unjoin Geometry");
    assert!(h.state().session.model.cuts.is_empty(), "{}", said(&h));
}

#[test]
fn a_selected_roof_becomes_glass_and_its_mullions_are_edited() {
    let mut h = app("");
    let roof = made(&mut h, "roof", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}));
    select(&mut h, &roof);
    on_tab(&mut h, Tab::Architecture, "Build", "Sloped Glazing");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 1, "{}", said(&h));
    on_tab(&mut h, Tab::Modify, "Edit", "Edit Made");
    type_into(&mut h, "Mullions Up", "1500");
    press(&mut h, "OK");
    assert!(!h.state().status.error, "{}", said(&h));
}

#[test]
fn a_wide_window_has_the_edge_tools_on_the_ribbon_and_a_narrow_one_in_builds_list() {
    let mut h = app("");
    h.state_mut().tab = Tab::Architecture;
    h.run();
    assert!(h.query_by_label("Wall Sweep").is_none() && h.query_by_label("Grid").is_some(), "no room for both");
    h.set_size(egui::vec2(2200.0, 800.0));
    h.run();
    assert!(h.query_by_label("Wall Sweep").is_some() && h.query_by_label("Grid").is_some());
}
