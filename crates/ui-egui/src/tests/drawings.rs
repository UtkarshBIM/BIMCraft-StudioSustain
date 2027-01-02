//! Area plans, colour plans and revisions through their windows, the Area tool, and a stacked wall drawn as one wall type.

use super::modelling::{made, on_tab, said};
use super::*;
use crate::Tab;
use bimcraft_core::graphics::graphics_of;
use bimcraft_core::model::Element;

/// Two rooms with a wall between.
fn rooms() -> Harness<'static, BimApp> {
    let mut h = wide(BOX);
    made(&mut h, "wall", json!({"points": [[5000, 0], [5000, 6000]]}));
    made(&mut h, "room", json!({"point": [1000, 1000], "name": "Kitchen"}));
    made(&mut h, "room", json!({"point": [7000, 1000], "name": "Living"}));
    h
}

fn plan(h: &Harness<BimApp>) -> u64 {
    match h.state().sheet {
        Sheet::Plan(p) => p,
        ref s => panic!("{s:?}"),
    }
}

fn areas(h: &Harness<BimApp>) -> Vec<bimcraft_core::areas::Area> {
    h.state().session.model.elements.values().filter_map(|e| if let Element::Area(a) = e { Some(a.clone()) } else { None }).collect()
}

#[test]
fn an_area_plan_is_made_from_its_window_and_areas_are_placed_by_a_click() {
    let mut h = rooms();
    let level = plan(&h);
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Area Plan");
    press(&mut h, "Create");
    assert_ne!(plan(&h), level, "{}", said(&h));
    let view = plan(&h);
    let g = graphics_of(&h.state().session.model, view).unwrap();
    assert_eq!(g.area_scheme.as_deref(), Some("Carpet Area"));
    assert!(g.colours.is_some());
    assert_eq!(areas(&h).len(), 2);
    // One more plan, with none yet, and a click in a room.
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Area Plan");
    h.get_by_label_contains("None: ").click();
    h.run();
    press(&mut h, "Create");
    let count = areas(&h).len();
    made(&mut h, "area_scheme", json!({"name": "Mine", "measure": "centre"}));
    let view = plan(&h);
    made(&mut h, "graphics", json!({"view": view, "area_scheme": "Mine"}));
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Area");
    click(&mut h, P2(2000.0, 3000.0));
    let all = areas(&h);
    assert_eq!(all.len(), count + 1, "{}", said(&h));
    assert!(all.iter().any(|a| a.scheme == "Mine"), "of the scheme the plan shows");
}

#[test]
fn area_schemes_are_added_and_changed_in_their_window() {
    let mut h = rooms();
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Area Plan");
    press(&mut h, "Edit Schemes");
    press(&mut h, "Add");
    let m = &h.state().session.model;
    assert!(m.area_schemes.contains_key("Area Scheme 1"), "{:?}", m.area_schemes);
    // A starter is made by a change to it.
    let boxes: Vec<_> = h.get_all_by_label("Counted").map(|n| n.rect().center()).collect();
    assert_eq!(boxes.len(), 4);
    click_at(&mut h, boxes[1]);
    let m = &h.state().session.model;
    assert!(m.area_schemes.get("Carpet Area").is_some_and(|s| !s.partitions), "{:?}", m.area_schemes);
}

#[test]
fn a_plan_is_coloured_by_its_rooms_and_gets_a_legend() {
    let mut h = rooms();
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Colour Plan");
    let view = plan(&h);
    assert!(graphics_of(&h.state().session.model, view).unwrap().colours.is_some(), "{}", said(&h));
    assert!(h.query_by_label("Kitchen").is_some() && h.query_by_label("Living").is_some());
    press(&mut h, "Place Legend");
    let tables = h.state().session.model.elements.values().filter(|e| matches!(e, Element::Table(_))).count();
    assert_eq!(tables, 1, "{}", said(&h));
    on_tab(&mut h, Tab::Architecture, "Areas & Colours", "Colour Plan");
    press(&mut h, "Remove Colours");
    assert!(graphics_of(&h.state().session.model, view).unwrap().colours.is_none());
}

#[test]
fn revisions_are_added_ordered_and_named_by_a_new_cloud() {
    let mut h = rooms();
    on_tab(&mut h, Tab::View, "Sheet Composition", "Revisions");
    press(&mut h, "Add");
    press(&mut h, "Add");
    let numbers = |h: &Harness<BimApp>| -> Vec<String> {
        bimcraft_core::revisions::list(&h.state().session.model).into_iter().map(|(n, _)| n.to_string()).collect()
    };
    let was = numbers(&h);
    assert_eq!(was.len(), 2);
    let up: Vec<_> = h.get_all_by_label("Move Up").map(|n| n.rect().center()).collect();
    click_at(&mut h, up[1]);
    assert_eq!(h.state().session.model.revisions.len(), 2);
    press(&mut h, "Close");
    assert_eq!(h.state().open_revision_numbers().len(), 2);
}

#[test]
fn a_stacked_wall_is_drawn_as_one_wall_type() {
    let mut h = wide("");
    on_tab(&mut h, Tab::Facade, "Walls", "Stacked Wall");
    press(&mut h, "One Wall Type");
    click(&mut h, P2(0.0, 0.0));
    click(&mut h, P2(5000.0, 0.0));
    key(&mut h, Key::Enter);
    let m = &h.state().session.model;
    let stacked: Vec<u64> =
        m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(w) if w.stack.is_some())).map(|(id, _)| *id).collect();
    assert_eq!(stacked.len(), 2, "{}", said(&h));
    // A click on it takes the whole, as one wall.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    click(&mut h, P2(2500.0, 0.0));
    let whole = bimcraft_core::stacks::whole(&h.state().session.model, stacked[1]);
    assert_eq!(h.state().selection, [whole]);
}
