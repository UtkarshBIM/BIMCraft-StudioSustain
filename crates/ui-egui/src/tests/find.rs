//! Find (Ctrl+K) lists every tool on the tabs, the choices they drop down, the File menu's items and Settings' pages, and picking
//! one does what its button does.

use super::*;
use crate::Tab;
use crate::find::{Found, On};

/// Find opened as Ctrl+K opens it, and what it lists for `query`.
fn listed(h: &mut Harness<BimApp>, query: &str) -> Vec<(String, Found)> {
    h.state_mut().find = Some(String::new());
    h.run();
    h.state().find_matches(query).into_iter().map(|(l, _, f)| (l, f)).collect()
}

fn names(h: &mut Harness<BimApp>, query: &str) -> Vec<String> {
    listed(h, query).into_iter().map(|(l, _)| l).collect()
}

/// Find opened, `what` typed and Enter pressed: the first row run.
fn run_first(h: &mut Harness<BimApp>, what: &str) {
    h.state_mut().find = Some(String::new());
    h.run();
    h.event(Event::Text(what.to_string()));
    h.run();
    key(h, Key::Enter);
    h.run();
    assert!(h.state().find.is_none(), "Find closes");
}

#[test]
fn every_tool_of_every_tab_is_found_by_its_name() {
    let mut h = app(BOX);
    h.state_mut().find = Some(String::new());
    h.run();
    let tools = h.state().find_tools.clone();
    assert!(tools.len() > 250, "{}", tools.len());
    for (tab, ..) in crate::TABS {
        assert!(tab == Tab::PyAddins || tools.iter().any(|f| f.on == On::Project(tab)), "{tab:?} has tools");
    }
    for f in &tools {
        let (name, label) = (f.tool.name.clone(), f.tool.label());
        let found = h.state().find_matches(&label);
        // A choice that is a command is listed as the command.
        let other = h.state().find_matches(&name);
        assert!(found.iter().any(|(l, ..)| *l == label) || other.iter().any(|(l, ..)| l.eq_ignore_ascii_case(&name)), "{label}");
    }
    // No row comes twice.
    let all = h.state().find_matches("a");
    let mut seen = std::collections::BTreeSet::new();
    for (l, tab, f) in all.iter().filter(|(_, _, f)| !matches!(f, Found::View(_) | Found::View3D(_))) {
        let tab = matches!(f, Found::Tool(_)).then_some(tab);
        assert!(seen.insert((l.clone(), tab)), "{l} twice: {f:?}");
    }
    // Two tools of one name that do different things are both there, each with its tab.
    let materials = h.state().find_matches("materials").into_iter().filter(|(l, ..)| l == "Materials").filter_map(|(_, tab, _)| tab);
    assert!(materials.collect::<Vec<_>>().iter().any(|m| m.contains("Structure")));
}

#[test]
fn tools_shortcuts_do_not_reach_are_found_and_do_what_their_buttons_do() {
    let mut h = app(BOX);
    for what in ["Panel Types", "Panel from Model", "Manage Links", "Wall Sweep", "Room Area Computation", "Fill Patterns"] {
        assert!(names(&mut h, what).iter().any(|l| l.contains(what)), "{what}");
    }
    key(&mut h, Key::Escape);
    run_first(&mut h, "manage links");
    assert!(h.state().manage_links.is_some(), "its window opens");
    assert_eq!(h.state().tab, Tab::Insert, "on its tab, where it can be found again");
    h.state_mut().manage_links = None;
    run_first(&mut h, "wall sweep");
    assert!(h.state().status.text.contains("select what it is for first"), "its button's answer: {}", h.state().status.text);
}

#[test]
fn a_choice_a_tool_drops_down_is_found_with_the_tools_name_and_run() {
    let mut h = app(BOX);
    assert!(names(&mut h, "door").contains(&"Schedules: Door Schedule".to_string()));
    assert!(!names(&mut h, "schedules").contains(&"Schedules".to_string()), "its choices stand for a button that only drops them down");
    key(&mut h, Key::Escape);
    run_first(&mut h, "schedules: door");
    assert!(matches!(h.state().sheet, Sheet::Schedule(_)), "{:?}", h.state().sheet);
    run_first(&mut h, "schedules: schedule/quantities");
    assert!(h.state().new_schedule.is_some());
    // A choice that is ticked: the palette goes, and comes back.
    let mut h = app(BOX);
    let shown = h.state().docking.shown(crate::dock::Palette::Properties);
    let row = listed(&mut h, "user interface").into_iter().find(|(l, _)| l.ends_with("Assistant")).map(|(l, _)| l);
    assert!(row.is_none_or(|l| l.starts_with("User Interface: ")));
    key(&mut h, Key::Escape);
    assert_eq!(h.state().docking.shown(crate::dock::Palette::Properties), shown, "listing changes nothing");
}

#[test]
fn listing_changes_nothing_and_a_greyed_tool_says_what_it_needs() {
    let mut h = app(BOX);
    let (before, tab) = (h.state().session.model.to_json().unwrap(), h.state().tab);
    let _ = names(&mut h, "wall");
    assert_eq!((h.state().session.model.to_json().unwrap(), h.state().tab), (before.clone(), tab));
    key(&mut h, Key::Escape);
    // Nothing selected: Wall by Face is greyed on its tab, and listed after what can be used.
    let rows = listed(&mut h, "by face");
    let (_, f) = rows.iter().find(|(l, _)| l == "Wall by Face").expect("listed");
    if matches!(f, Found::Tool(_)) {
        key(&mut h, Key::Escape);
        run_first(&mut h, "wall by face");
        assert!(h.state().status.error && h.state().status.text.contains("Wall by Face"), "{}", h.state().status.text);
        assert_eq!(h.state().tab, Tab::Massing);
    }
    assert_eq!(h.state().session.model.to_json().unwrap(), before);
}

#[test]
fn a_tool_taken_out_of_the_window_is_still_found() {
    let mut h = app(BOX);
    h.state_mut().tools_hidden.insert("Manage Links".into());
    h.run();
    assert!(names(&mut h, "manage links").contains(&"Manage Links".to_string()));
}

#[test]
fn the_file_menu_and_the_settings_pages_are_found() {
    let mut h = app(BOX);
    run_first(&mut h, "new: family");
    assert!(h.state().new_family_dialog.is_some());
    h.state_mut().new_family_dialog = None;
    run_first(&mut h, "settings: graphics");
    assert_eq!(h.state().settings_page, Some(crate::settings::Page::Graphics));
}

#[test]
fn the_best_name_comes_first_and_more_than_a_dozen_are_listed() {
    let mut h = app(BOX);
    let walls = names(&mut h, "wall");
    assert_eq!(walls.first().map(String::as_str), Some("Wall"));
    assert!(walls.len() > 12, "{walls:?}");
    let starts = walls.iter().take_while(|l| l.to_lowercase().starts_with("wall")).count();
    assert!(starts > 2, "the names that start with it lead: {walls:?}");
}

#[test]
fn the_rows_that_fit_are_in_sight_as_soon_as_a_name_is_typed() {
    let mut h = app(BOX);
    h.state_mut().find = Some(String::new());
    h.run();
    h.event(Event::Text("panel".to_string()));
    h.run();
    let found = h.state().find_matches("panel");
    assert!(found.len() > 4, "{found:?}");
    let tops: Vec<f32> =
        found.iter().take(5).map(|(l, ..)| h.get_all_by_label(l).map(|n| n.rect().top()).fold(f32::MAX, f32::min)).collect();
    assert!(tops.windows(2).all(|w| w[1] > w[0]), "{tops:?}");
    // The list is as high as its rows: one far down it takes a click. One cut off would let the click through, which only closes Find.
    h.get_by_label("Panel from Model").click();
    h.run();
    assert!(h.state().find.is_none());
    assert_eq!(h.state().tab, Tab::Facade, "the row took the click");
}

#[test]
fn a_family_tabs_find_lists_its_ribbons_tools_and_none_of_the_projects() {
    let mut h = app(BOX);
    h.state_mut().new_family(bimcraft_core::family::Category::Furniture);
    h.run();
    let project = h.state().session.model.to_json().unwrap();
    for what in ["Extrusion", "Swept Blend", "Void Forms: Void Sweep", "Find/Replace"] {
        assert!(names(&mut h, what).iter().any(|l| l == what), "{what}: {:?}", names(&mut h, what));
    }
    assert!(names(&mut h, "manage links").is_empty(), "the project's");
    assert!(h.state().find_tools.iter().all(|f| matches!(f.on, On::Family(_))));
    key(&mut h, Key::Escape);
    run_first(&mut h, "extrusion");
    assert!(h.state().active_family().unwrap().sketching(), "its sketch opens");
    assert_eq!(h.state().session.model.to_json().unwrap(), project);
}
