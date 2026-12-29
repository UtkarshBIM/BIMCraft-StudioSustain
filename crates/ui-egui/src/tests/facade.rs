//! The Facade and the Landscape tabs, clicked through as a user would.

use super::modelling::{made, on_tab, said, select};
use super::*;
use crate::Tab;

#[test]
fn the_facade_tab_draws_a_curtain_wall_and_shades_and_caps_the_selected_walls() {
    let mut h = app("");
    on_tab(&mut h, Tab::Facade, "Walls", "Curtain Wall");
    assert!(matches!(h.state().tool, Tool::Wall(_)));
    let ty = h.state().types.get("wall").cloned().unwrap_or_default();
    assert!(h.state().session.model.types.wall[&ty].curtain.is_some(), "{ty} is a curtain wall's");
    h.key_press(Key::Escape);
    h.run();
    let wall = made(&mut h, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}));
    on_tab(&mut h, Tab::Facade, "Shading", "Sunshade");
    assert!(h.state().status.error, "nothing selected: {}", said(&h));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Facade, "Shading", "Sunshade");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 11, "a fin each 600 mm: {}", said(&h));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Facade, "Trims", "Coping");
    press(&mut h, "OK");
    assert_eq!(ids(&h, "component").len(), 12, "{}", said(&h));
    select(&mut h, &wall);
    on_tab(&mut h, Tab::Facade, "Check", "Window-to-Wall Ratio");
    assert!(said(&h).starts_with("Glass: 0% of 1 walls"), "{}", said(&h));
}

#[test]
fn the_landscape_tab_lays_a_path_plants_trees_and_schedules_them() {
    let mut h = app("");
    on_tab(&mut h, Tab::Landscape, "Terrain", "Toposolid");
    for p in [P2(-6000.0, -4000.0), P2(6000.0, -4000.0), P2(6000.0, 4000.0), P2(-6000.0, 4000.0)] {
        click(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(ids(&h, "toposolid").len(), 1, "{}", said(&h));
    on_tab(&mut h, Tab::Landscape, "Hardscape", "Path");
    type_into(&mut h, "Kerb Width:", "100");
    for p in [P2(-5000.0, 0.0), P2(0.0, 0.0), P2(0.0, 3000.0)] {
        click(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!((ids(&h, "floor").len(), ids(&h, "component").len()), (1, 1), "a path and its kerb: {}", said(&h));
    // The families come with the tool.
    on_tab(&mut h, Tab::Landscape, "Planting", "Plant");
    assert_eq!(h.state().tool, Tool::Fixture("planting"));
    click(&mut h, P2(3000.0, 2000.0));
    let planted = ids(&h, "component");
    assert_eq!(planted.len(), 2, "{}", said(&h));
    let family = match h.state().session.model.elements.get(planted[1]) {
        Some(Element::Component(c)) => c.family.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(h.state().session.model.families[&family].category, bimcraft_core::family::Category::Planting);
    on_tab(&mut h, Tab::Landscape, "Site Furniture", "Site Item");
    click(&mut h, P2(4000.0, -2000.0));
    assert_eq!(ids(&h, "component").len(), 3, "{}", said(&h));
    on_tab(&mut h, Tab::Landscape, "Planting", "Plant Schedule");
    let Sheet::Table(id) = h.state().sheet else { panic!("{:?}", said(&h)) };
    // Its button again, from another view (the schedule's own tab has the name too).
    let level = h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Level(_))).map(|(id, _)| *id).unwrap();
    h.state_mut().open_sheet(Sheet::Plan(level));
    h.run();
    h.state_mut().plant_schedule();
    assert!(matches!(h.state().sheet, Sheet::Table(again) if again == id), "opened again, not made again");
}

#[test]
fn a_survey_file_makes_the_ground_from_the_landscape_tab() {
    let mut h = app("");
    let dir = std::env::temp_dir().join(format!("bimcraft-survey-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("points.csv");
    std::fs::write(&path, "0,0,0\n10,0,0.5\n10,10,1\n0,10,0.2\n5,5,1.5\n").unwrap();
    h.state_mut().survey_terrain(&path);
    h.run();
    assert_eq!(ids(&h, "toposolid").len(), 1, "{}", said(&h));
    assert_eq!(h.state().selection, ids(&h, "toposolid"));
    std::fs::remove_dir_all(&dir).ok();
}

/// Every tab is in reach in a window of an ordinary laptop's width, without scrolling their row.
#[test]
fn all_the_ribbon_s_tabs_fit_a_laptop_s_window() {
    let mut h = app("");
    h.set_size(egui::vec2(1366.0, 768.0));
    h.run();
    for (_, label, _) in crate::TABS {
        let tab = h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).find(|r| r.top() < 80.0);
        let tab = tab.unwrap_or_else(|| panic!("no tab {label}"));
        assert!(tab.right() < 1366.0 - 32.0, "{label} ends at {}", tab.right());
    }
}

/// Pictures of the two tabs, for looking at: `SHOTS=folder cargo test … tabs_shots -- --ignored`.
#[test]
#[ignore = "draws pictures to look at"]
fn tabs_shots() {
    let Ok(folder) = std::env::var("SHOTS") else { return };
    for tab in [Tab::Facade, Tab::Landscape] {
        let mut h = app("");
        h.set_size(egui::vec2(1600.0, 500.0));
        h.state_mut().tab = tab;
        h.run();
        let image = h.render().unwrap();
        image.save(format!("{folder}/{tab:?}.png")).unwrap();
    }
}
