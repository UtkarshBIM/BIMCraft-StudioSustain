//! The Plumbing, Electrical, Lightning Protection and Data tabs, driven the way a user drives them. Their tools share the
//! Structure tab's run and standing tools and one fixture tool, so the checks that every tab passes are in tables.

use super::*;

/// A tool from a tab: its contextual tab takes the ribbon, as in Revit.
fn from_tab(h: &mut Harness<BimApp>, tab: &str, label: &str) {
    press(h, tab);
    press(h, label);
}

fn axis(h: &Harness<BimApp>, id: Id) -> Value {
    field(h, id, "axis")
}

/// A run tab's tool: the tab, the button, the category it makes, its contextual tab, the type it starts with and how wide its
/// section is.
struct RunTool {
    tab: &'static str,
    button: &'static str,
    category: &'static str,
    /// The command that makes it.
    command: &'static str,
    context: &'static str,
    letters: &'static str,
    default_type: &'static str,
    width: f64,
    /// Another type the Type Selector lists.
    other: &'static str,
    /// Whether the default type is round (a diameter) or not (a width and a depth).
    round: bool,
}

const RUN_TOOLS: &[RunTool] = &[
    RunTool {
        tab: "Plumbing",
        button: "Pipe",
        category: "pipe",
        command: "pipe",
        context: "Modify | Place Pipe",
        letters: "PI",
        default_type: "PVC 50",
        width: 50.0,
        other: "Copper 22",
        round: true,
    },
    RunTool {
        tab: "Electrical",
        button: "Conduit",
        category: "conduit",
        command: "conduit",
        context: "Modify | Place Conduit",
        letters: "CN",
        default_type: "PVC 25",
        width: 25.0,
        other: "Steel 25",
        round: true,
    },
    RunTool {
        tab: "Electrical",
        button: "Cable Tray",
        category: "cabletray",
        command: "cable_tray",
        context: "Modify | Place Cable Tray",
        letters: "CT",
        default_type: "Perforated 100 x 50",
        width: 100.0,
        other: "Perforated 200 x 50",
        round: false,
    },
    RunTool {
        tab: "Electrical",
        button: "Wire",
        category: "wire",
        command: "wire",
        context: "Modify | Place Wire",
        letters: "EW",
        default_type: "Wire 2.5",
        width: 4.0,
        other: "Wire 4",
        round: true,
    },
    RunTool {
        tab: "Lightning Protection",
        button: "Down Conductor",
        category: "downconductor",
        command: "down_conductor",
        context: "Modify | Place Down Conductor",
        letters: "DC",
        default_type: "Steel 8",
        width: 8.0,
        other: "Copper 8",
        round: true,
    },
    RunTool {
        tab: "Lightning Protection",
        button: "Earthing Conductor",
        category: "groundconductor",
        command: "ground_conductor",
        context: "Modify | Place Earthing Conductor",
        letters: "GC",
        default_type: "Copper 9",
        width: 9.0,
        other: "Steel 8",
        round: true,
    },
    RunTool {
        tab: "Data",
        button: "Cabling",
        category: "cable",
        command: "cabling",
        context: "Modify | Place Cabling",
        letters: "CB",
        default_type: "Cat6",
        width: 6.0,
        other: "Cat6A",
        round: true,
    },
];

/// What Visibility/Graphics lists the categories of these tabs as.
const CATEGORY_NAMES: &[&str] = &["Pipes", "Conduits", "Cable Trays", "Wires", "Down Conductors", "Earthing Conductors", "Cables"];

/// A fixture tab's tool: the tab, the button, its contextual tab, the shortcut, the families it places and one it doesn't.
struct FixtureTool {
    tab: &'static str,
    button: &'static str,
    key: &'static str,
    context: &'static str,
    letters: &'static str,
    /// A "Family: Type" the Type Selector lists, and one it doesn't.
    listed: &'static str,
    not_listed: &'static str,
    /// The family placed when none is picked.
    first: &'static str,
}

const FIXTURE_TOOLS: &[FixtureTool] = &[
    FixtureTool {
        tab: "Plumbing",
        button: "Plumbing Fixture",
        key: "plumbing",
        context: "Modify | Place Plumbing Fixture",
        letters: "PX",
        listed: "WC: 400 x 650",
        not_listed: "Table: 1600 x 900",
        first: "Bathtub",
    },
    FixtureTool {
        tab: "Plumbing",
        button: "Pipe Fitting",
        key: "fitting",
        context: "Modify | Place Pipe Fitting",
        letters: "PF",
        listed: "Coupling: 50",
        not_listed: "WC: 400 x 650",
        first: "Cap",
    },
    FixtureTool {
        tab: "Plumbing",
        button: "Pipe Accessory",
        key: "accessory",
        context: "Modify | Place Pipe Accessory",
        letters: "PA",
        listed: "Gate Valve: 25",
        not_listed: "Tee: 50",
        first: "Gate Valve",
    },
    FixtureTool {
        tab: "HVAC",
        button: "Mechanical Equipment",
        key: "mechanical",
        context: "Modify | Place Mechanical Equipment",
        letters: "MU",
        listed: "Wall Split Unit: 1000 x 320",
        not_listed: "Square Ceiling Diffuser: 600 x 600",
        first: "Air Handling Unit",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Electrical Equipment",
        key: "equipment",
        context: "Modify | Place Electrical Equipment",
        letters: "EE",
        listed: "Distribution Board: 24 circuits",
        not_listed: "Outlet: Low 300",
        first: "Distribution Board",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Device",
        key: "device",
        context: "Modify | Place Device",
        letters: "DV",
        listed: "Switch: Medium 1100",
        not_listed: "Ceiling Luminaire: 300",
        first: "Outlet",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Lighting Fixture",
        key: "lighting",
        context: "Modify | Place Lighting Fixture",
        letters: "LF",
        listed: "Recessed Luminaire: 600 x 600",
        not_listed: "Switch: Medium 1100",
        first: "Ceiling Luminaire",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Air Terminal",
        key: "airterminal",
        context: "Modify | Place Air Terminal",
        letters: "AT",
        listed: "Air Terminal: 1000",
        not_listed: "Distribution Board: 24 circuits",
        first: "Air Terminal",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Earthing Electrode",
        key: "earthing",
        context: "Modify | Place Earthing Electrode",
        letters: "EG",
        listed: "Earthing Electrode: 3000",
        not_listed: "Air Terminal: 500",
        first: "Earthing Electrode",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Inspection Box",
        key: "inspection",
        context: "Modify | Place Inspection Box",
        letters: "IB",
        listed: "Inspection Box: 300",
        not_listed: "Earthing Electrode: 3000",
        first: "Inspection Box",
    },
    FixtureTool {
        tab: "Data",
        button: "Data Outlet",
        key: "dataoutlet",
        context: "Modify | Place Data Outlet",
        letters: "DT",
        listed: "Data Outlet: Medium 1100",
        not_listed: "Rack: 600 x 1000",
        first: "Data Outlet",
    },
    FixtureTool {
        tab: "Data",
        button: "Voice Outlet",
        key: "voiceoutlet",
        context: "Modify | Place Voice Outlet",
        letters: "VO",
        listed: "Voice Outlet: Medium 1100",
        not_listed: "Data Outlet: Medium 1100",
        first: "Voice Outlet",
    },
    FixtureTool {
        tab: "Data",
        button: "Rack",
        key: "rack",
        context: "Modify | Place Rack",
        letters: "RK",
        listed: "Rack: 800 x 1000",
        not_listed: "Patch Panel: 24 ports",
        first: "Rack",
    },
    FixtureTool {
        tab: "Data",
        button: "Patch Panel",
        key: "patchpanel",
        context: "Modify | Place Patch Panel",
        letters: "PB",
        listed: "Patch Panel: 48 ports",
        not_listed: "Rack: 600 x 1000",
        first: "Patch Panel",
    },
];

#[test]
fn each_discipline_tab_has_its_tools_and_none_of_the_architecture_tabs() {
    let tabs: [(&str, &[&str]); 5] = [
        ("Plumbing", &["Pipe", "Plumbing Fixture", "Pipe Fitting", "Pipe Accessory"]),
        ("HVAC", &["Duct", "Duct Fitting", "Air Terminal (HVAC)", "Mechanical Equipment"]),
        ("Electrical", &["Electrical Equipment", "Device", "Lighting Fixture", "Conduit", "Cable Tray", "Wire"]),
        ("Lightning Protection", &["Air Terminal", "Down Conductor", "Earthing Electrode", "Inspection Box", "Earthing Conductor"]),
        ("Data", &["Data Outlet", "Voice Outlet", "Rack", "Patch Panel", "Cable Tray", "Cabling"]),
    ];
    for (tab, labels) in tabs {
        let mut h = app(BOX);
        press(&mut h, tab);
        for label in labels {
            assert!(h.query_by_label(label).is_some(), "{tab}: {label}");
        }
        assert!(h.query_by_label("Door").is_none(), "{tab} has the Architecture tab's tools");
    }
}

#[test]
fn the_hvac_tab_has_no_palette_button() {
    let mut h = app(BOX);
    press(&mut h, "HVAC");
    assert!(h.query_by_label("HVAC Palette").is_none());
}

#[test]
fn runs_of_the_mep_go_between_two_clicks_centred_on_their_height_and_chain_on() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        assert!(h.query_by_label(c.context).is_some(), "{}", c.context);
        click(&mut h, P2(1000.0, 1000.0));
        click(&mut h, P2(5000.0, 1000.0));
        let made = ids(&h, c.category);
        assert_eq!(made.len(), 1, "{}", c.button);
        assert_eq!((field(&h, made[0], "type"), field(&h, made[0], "justify")), (json!(c.default_type), json!("centre")));
        assert_eq!(axis(&h, made[0]), json!([[1000.0, 1000.0, 0.0], [5000.0, 1000.0, 0.0]]));
        // Chain: the next starts where it ended; Esc drops it, then the tool.
        assert_eq!(h.state().tool, Tool::Run(c.category, Some(P2(5000.0, 1000.0))));
        click(&mut h, P2(5000.0, 4000.0));
        assert_eq!(ids(&h, c.category).len(), 2);
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        assert_eq!(h.state().tool, Tool::Modify);
        assert_eq!(h.state().session.history().last().copied(), Some(c.button));
    }
}

#[test]
fn the_options_of_a_run_tool_set_its_justification_height_and_type_and_are_its_own() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        press(&mut h, "Chain");
        h.get_by_role_and_label(Role::ComboBox, "Justification:").click();
        h.run();
        press(&mut h, "Bottom");
        type_into(&mut h, "Offset:", "2400");
        press(&mut h, "Type Selector");
        // A long list scrolls.
        h.get_by_label(c.other).scroll_to_me();
        h.run();
        h.run();
        press(&mut h, c.other);
        click(&mut h, P2(1000.0, 1000.0));
        click(&mut h, P2(5000.0, 1000.0));
        let made = ids(&h, c.category)[0];
        assert_eq!((field(&h, made, "type"), field(&h, made, "justify")), (json!(c.other), json!("bottom")));
        assert_eq!(field(&h, made, "offset"), json!(2400.0));
        // What isn't a height is said, and makes nothing.
        type_into(&mut h, "Offset:", "high");
        click(&mut h, P2(1000.0, 2000.0));
        click(&mut h, P2(5000.0, 2000.0));
        assert!(h.state().status.error && h.state().status.text.contains("high"), "{:?}", h.state().status);
        assert_eq!(ids(&h, c.category).len(), 1);
        // The options a beam was left with are not this tool's: it starts centred, at the level.
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        press(&mut h, "Structure");
        press(&mut h, "Beam");
        assert_eq!(h.state().run_justify, bimcraft_core::model::Justify::Top);
        key(&mut h, Key::Escape);
        from_tab(&mut h, c.tab, c.button);
        assert_eq!(h.state().run_justify, bimcraft_core::model::Justify::Bottom, "each tool keeps its own");
    }
}

#[test]
fn a_run_tool_shows_the_run_a_click_would_make_and_how_long_it_is() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        click(&mut h, P2(1000.0, 1000.0));
        h.hover_at(h.state().screen(P2(5000.0, 1000.0)));
        h.run();
        let outlines = tests_previewed(&h);
        let (a, b) = (h.state().screen(P2(0.0, 0.0)), h.state().screen(P2(1000.0, 0.0)));
        let width = f64::from(b.x - a.x) / 1000.0 * c.width;
        assert!(
            outlines.iter().any(|o| {
                let (lo, hi) = o.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
                ((hi - lo) as f64 - width).abs() < 1.5 && o.len() == 4
            }),
            "{}: {outlines:?}",
            c.button
        );
        assert!(painted_text(&h).contains(&"4000".to_string()), "{:?}", painted_text(&h));
        assert!(ids(&h, c.category).is_empty(), "a sketch isn't an element");
    }
}

/// The accent-coloured closed outlines the window drew, as the Structure tests find a preview.
fn tests_previewed(h: &Harness<BimApp>) -> Vec<Vec<Pos2>> {
    fn walk(s: &egui::Shape, out: &mut Vec<Vec<Pos2>>) {
        match s {
            egui::Shape::Path(p) if p.closed && p.stroke.color == egui::epaint::ColorMode::Solid(crate::style::pal().accent) => {
                out.push(p.points.clone())
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    // On the drawing: a ribbon button that is on draws its icon in the accent too.
    let view = h.state().view_rect;
    out.retain(|o| o.iter().all(|p| view.contains(*p)));
    out
}

#[test]
fn a_fixture_tool_places_a_family_of_its_kind_where_clicked_and_lists_only_those() {
    for c in FIXTURE_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        assert!(h.query_by_label(c.context).is_some(), "{}", c.context);
        assert_eq!(h.state().tool, Tool::Fixture(c.key));
        // With none picked, the first of its kind goes where clicked.
        click(&mut h, P2(2000.0, 2000.0));
        let placed = ids(&h, "component");
        assert_eq!((placed.len(), field(&h, placed[0], "family")), (1, json!(c.first)), "{}", c.button);
        // The Type Selector lists the families of its kind, and no others; the one picked is the one placed, turned by Space.
        press(&mut h, "Type Selector");
        assert!(h.query_by_label(c.listed).is_some(), "{} lists {}", c.button, c.listed);
        assert!(h.query_by_label(c.not_listed).is_none(), "{} lists {}", c.button, c.not_listed);
        press(&mut h, c.listed);
        key(&mut h, Key::Space);
        click(&mut h, P2(4000.0, 2000.0));
        let (family, ty) = c.listed.split_once(": ").unwrap_or_default();
        let second = ids(&h, "component")[1];
        assert_eq!((field(&h, second, "family"), field(&h, second, "type")), (json!(family), json!(ty)), "{}", c.button);
        assert_eq!(field(&h, second, "angle"), json!(90.0), "{}", c.button);
        key(&mut h, Key::Escape);
        assert_eq!(h.state().tool, Tool::Modify);
    }
}

#[test]
fn the_fixture_tool_shows_the_fixture_a_click_would_place() {
    let mut h = app(BOX);
    from_tab(&mut h, "Plumbing", "Plumbing Fixture");
    // Shapes in the accent over the drawing: the ribbon's button that is on has its icon in the accent too, which this must not count.
    let in_accent = |h: &Harness<BimApp>| {
        fn walk(s: &egui::Shape, view: egui::Rect, n: &mut usize) {
            let accent = egui::epaint::ColorMode::Solid(crate::style::pal().accent);
            match s {
                egui::Shape::Path(p) if p.stroke.color == accent && p.points.iter().all(|q| view.contains(*q)) => *n += 1,
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == crate::style::pal().accent && points.iter().all(|q| view.contains(*q)) =>
                {
                    *n += 1
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, view, n)),
                _ => {}
            }
        }
        let mut n = 0;
        h.output().shapes.iter().for_each(|c| walk(&c.shape, h.state().view_rect, &mut n));
        n
    };
    let before = in_accent(&h);
    h.hover_at(h.state().screen(P2(3000.0, 3000.0)));
    h.run();
    assert!(in_accent(&h) > before, "the bathtub it would place is drawn in the accent: {before} before, {} after", in_accent(&h));
    assert!(ids(&h, "component").is_empty());
}

#[test]
fn revits_shortcuts_pick_the_tools_of_the_discipline_tabs() {
    let mut h = app(BOX);
    for c in RUN_TOOLS {
        shortcut(&mut h, c.letters);
        assert_eq!(h.state().tool, Tool::Run(c.category, None), "{}", c.letters);
        key(&mut h, Key::Escape);
    }
    for c in FIXTURE_TOOLS {
        shortcut(&mut h, c.letters);
        assert_eq!(h.state().tool, Tool::Fixture(c.key), "{}", c.letters);
        key(&mut h, Key::Escape);
    }
    let listed: Vec<(&str, &str)> = crate::shortcuts();
    // Each is listed by its button's name, which the command's label (Conduit, Cable Tray, Wire…) is.
    let names = RUN_TOOLS.iter().map(|c| (c.letters, c.button)).chain(FIXTURE_TOOLS.iter().map(|c| (c.letters, c.button)));
    for (letters, name) in names {
        assert!(listed.contains(&(letters, name)), "{letters} {name}");
    }
}

/// `text` typed into Edit Type's field `label`, which the run's own Properties may have too (a pipe's Diameter): the dialog's,
/// over them.
fn in_dialog(h: &mut Harness<BimApp>, label: &str, text: &str) {
    // Properties docked at the left, the dialog in the middle of the window.
    let xs: Vec<f32> = h.query_all_by_label(label).map(|n| n.rect().min.x).collect();
    let Some(i) = (0..xs.len()).max_by(|a, b| xs[*a].total_cmp(&xs[*b])) else { panic!("{label}") };
    if let Some(n) = h.query_all_by_label(label).nth(i) {
        n.focus();
    }
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if let Some(n) = h.query_all_by_label(label).nth(i) {
        n.type_text(text);
    }
    h.run();
}

#[test]
fn a_selected_run_of_the_mep_has_its_palette_and_edit_type_changes_its_round_section_and_material() {
    for c in RUN_TOOLS {
        let mut h = app(&format!("{BOX}\n{} {{\"points\": [[1000, 1000], [5000, 1000]], \"offset\": 2400}}", c.command));
        let a = ids(&h, c.category)[0];
        click(&mut h, P2(3000.0, 1000.0));
        assert_eq!(h.state().selection, [a]);
        // A pipe, a conduit or a tray has Revit's rows: its elevations, its slope and its size; a wire its level offsets.
        let rows: &[&str] = if bimcraft_core::run_props::sectioned(c.category) {
            &[
                "Reference Level",
                "Vertical Justification",
                "Middle Elevation",
                "Top Elevation",
                "Bottom Elevation",
                "Size",
                "System Type",
                "Length",
            ]
        } else {
            &["Reference Level", "Start Level Offset", "End Level Offset", "Z Justification", "System", "Length"]
        };
        for row in rows {
            assert!(h.query_by_label(row).is_some(), "{row}");
        }
        type_into(&mut h, if rows.contains(&"System Type") { "System Type" } else { "System" }, "Esgoto");
        key(&mut h, Key::Enter);
        assert_eq!(field(&h, a, "system"), json!("Esgoto"));
        // Edit Type: a round type says its diameter, not a depth; a rectangular one its width and its depth; and its roundness and
        // material can change.
        press(&mut h, "Edit Type");
        let (size, depth) = if c.round { ("Diameter", "Depth") } else { ("Width", "Diameter") };
        assert!(h.query_all_by_label(size).count() > 0 && h.query_by_label(depth).is_none(), "{}", c.category);
        in_dialog(&mut h, size, "63");
        h.get_by_role_and_label(Role::ComboBox, "Material").click();
        h.run();
        press(&mut h, "Copper");
        press(&mut h, "OK");
        let t = h.state().session.model.types.runs[c.category][c.default_type].clone();
        let (d, round) = if c.round { (63.0, true) } else { (t.depth, false) };
        assert_eq!((t.width, t.depth, t.round, t.material.as_str()), (63.0, d, round, "Copper"), "{}", c.category);
        assert_eq!(field(&h, a, "width"), json!(63.0));
        // Made round or not, it takes the other shape; a perforated tray once it is a plain box.
        press(&mut h, "Edit Type");
        if c.category == "cabletray" {
            assert!(h.query_by_label("Round").is_none(), "a trough is never round");
            h.get_by_role_and_label(Role::ComboBox, "Tray Shape").click();
            h.run();
            press(&mut h, "Solid Box");
        }
        press(&mut h, "Round");
        if c.round {
            in_dialog(&mut h, "Depth", "40");
        } else {
            in_dialog(&mut h, "Diameter", "80");
        }
        press(&mut h, "OK");
        let t = h.state().session.model.types.runs[c.category][c.default_type].clone();
        let expected = if c.round { (63.0, 40.0, false) } else { (80.0, 80.0, true) };
        assert_eq!((t.width, t.depth, t.round), expected, "{}", c.category);
    }
}

#[test]
fn a_duplicated_run_type_can_change_its_roundness_and_material() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"offset\": 2400}");
    let a = ids(&h, "pipe")[0];
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Tray 100 x 50");
    press(&mut h, "Create");
    press(&mut h, "Round");
    type_into(&mut h, "Width", "100");
    type_into(&mut h, "Depth", "50");
    h.get_by_role_and_label(Role::ComboBox, "Material").click();
    h.run();
    press(&mut h, "Copper");
    press(&mut h, "OK");
    let made = h.state().session.model.types.runs["pipe"]["Tray 100 x 50"].clone();
    assert_eq!((made.width, made.depth, made.round, made.material.as_str()), (100.0, 50.0, false, "Copper"));
    assert_eq!(field(&h, a, "type"), json!("Tray 100 x 50"));
    // And the type it copied is as it was.
    let was = h.state().session.model.types.runs["pipe"]["PVC 50"].clone();
    assert_eq!((was.width, was.round, was.material.as_str()), (50.0, true, "PVC"));
}

#[test]
fn create_similar_and_the_view_lists_know_the_categories_of_the_discipline_tabs() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"type\": \"Copper 22\"}");
    let a = ids(&h, "pipe")[0];
    h.state_mut().selection = vec![a];
    shortcut(&mut h, "CS");
    assert_eq!(h.state().tool, Tool::Run("pipe", None));
    click(&mut h, P2(100.0, 100.0));
    click(&mut h, P2(2100.0, 100.0));
    assert_eq!(field(&h, *ids(&h, "pipe").last().unwrap(), "type"), json!("Copper 22"), "the type of what it copies");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    shortcut(&mut h, "VV");
    for name in CATEGORY_NAMES {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
}

#[test]
fn the_new_schedule_dialog_lists_the_categories_of_the_discipline_tabs_and_names_a_schedule_after_one() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"system\": \"Esgoto\"}");
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    // The list scrolls: its entry is there for a screen reader if not under the pointer.
    h.get_by_role_and_label(Role::Button, "Pipes").click_accesskit();
    h.run();
    let named = {
        use egui_kittest::kittest::NodeT;
        h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value()
    };
    assert_eq!(named.as_deref(), Some("Pipe Schedule"));
    press(&mut h, "OK");
    assert_eq!(ids(&h, "schedule").len(), 1);
}

#[test]
fn the_discipline_tabs_speak_portuguese_and_spanish_and_leave_no_english() {
    use crate::lang::Lang;
    use egui_kittest::kittest::{By, NodeT};
    let english = |h: &Harness<BimApp>, l: Lang| -> Vec<String> {
        h.query_all(By::new())
            .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
            .filter(|s| crate::lang::translated_in(l, s).is_some_and(|x| x != s))
            .collect()
    };
    let script = format!(
        "{BOX}\npipe {{\"points\": [[1000, 1000], [5000, 1000]], \"offset\": 2400}}\nconduit {{\"points\": [[1000, 2000], [5000, 2000]], \"offset\": 2400}}\n\
         cable_tray {{\"points\": [[1000, 3000], [5000, 3000]], \"offset\": 2600}}\nwire {{\"points\": [[1000, 4000], [5000, 4000]], \"offset\": 2400}}\n\
         component {{\"family\": \"WC\", \"at\": [7000, 1000]}}\ncomponent {{\"family\": \"Outlet\", \"type\": \"Low 300\", \"at\": [7000, 3000]}}\n\
         down_conductor {{\"points\": [[6000, 5000], [6000, 5000]], \"offset\": 0, \"end_offset\": 3000}}\n\
         component {{\"family\": \"Air Terminal\", \"type\": \"1000\", \"at\": [7000, 5000]}}\n\
         cabling {{\"points\": [[500, 5000], [2000, 5000]], \"offset\": 2400}}"
    );
    let mut h = app(&script);
    assert!(english(&h, Lang::Spanish).contains(&"Plumbing".to_string()), "the probe finds what it looks for");
    let expected = [
        (
            Lang::Portuguese,
            [
                ("Hidrossanitário", vec!["Tubulação", "Peça sanitária", "Conexão de tubulação", "Acessório de tubulação"]),
                ("Elétrico", vec!["Equipamento elétrico", "Dispositivo", "Luminária", "Eletroduto", "Eletrocalha", "Fio"]),
                ("SPDA", vec!["Captor", "Condutor de descida", "Haste de aterramento", "Caixa de inspeção", "Condutor de aterramento"]),
                ("Lógica, Dados e Voz", vec!["Ponto de dados", "Ponto de voz", "Rack", "Patch panel", "Eletrocalha", "Cabeamento"]),
            ],
        ),
        (
            Lang::Spanish,
            [
                ("Fontanería", vec!["Tubería", "Aparato sanitario", "Conexión de tubería", "Accesorio de tubería"]),
                ("Eléctrico", vec!["Equipo eléctrico", "Dispositivo", "Luminaria", "Tubo conduit", "Bandeja portacables", "Cable"]),
                (
                    "SPDA",
                    vec![
                        "Terminal aéreo",
                        "Conductor de bajada",
                        "Electrodo de puesta a tierra",
                        "Caja de inspección",
                        "Conductor de puesta a tierra",
                    ],
                ),
                ("Datos y Voz", vec!["Punto de datos", "Punto de voz", "Rack", "Panel de parcheo", "Bandeja portacables", "Cableado"]),
            ],
        ),
    ];
    for (l, tabs) in expected {
        h.state_mut().lang = l;
        h.run();
        let mut missed = english(&h, l);
        for (tab, labels) in tabs {
            press(&mut h, tab);
            missed.extend(english(&h, l));
            for label in labels {
                assert!(h.query_by_label(label).is_some(), "{label}");
                press(&mut h, label);
                missed.extend(english(&h, l));
                click(&mut h, P2(100.0, 100.0));
                missed.extend(english(&h, l));
                key(&mut h, Key::Escape);
                key(&mut h, Key::Escape);
            }
        }
        // What they made, selected: the palette and the contextual tab; and a pipe's type dialog.
        for point in [
            P2(3000.0, 1000.0),
            P2(3000.0, 2000.0),
            P2(3000.0, 3000.0),
            P2(3000.0, 4000.0),
            P2(7000.0, 3000.0),
            P2(7000.0, 1000.0),
            P2(6000.0, 5000.0),
            P2(7000.0, 5000.0),
            P2(1000.0, 5000.0),
        ] {
            click(&mut h, point);
            missed.extend(english(&h, l));
            key(&mut h, Key::Escape);
        }
        click(&mut h, P2(3000.0, 1000.0));
        press(&mut h, crate::lang::translated_in(l, "Edit Type").unwrap_or("Edit Type"));
        missed.extend(english(&h, l));
        press(&mut h, crate::lang::translated_in(l, "Cancel").unwrap_or("Cancel"));
        key(&mut h, Key::Escape);
        missed.sort();
        missed.dedup();
        assert!(missed.is_empty(), "{l:?}: {missed:?}");
    }
    h.state_mut().lang = Lang::English;
    h.run();
    use crate::lang::category;
    assert_eq!([category("pipe", false), category("cabletray", true)], ["Pipe", "Cable Trays"]);
    h.state_mut().lang = Lang::Portuguese;
    h.run();
    assert_eq!(
        [category("pipe", true), category("conduit", false), category("cabletray", false)],
        ["Tubulações", "Eletroduto", "Eletrocalha"]
    );
}

#[test]
fn the_electrical_tab_loads_the_arei_symbols_on_request_and_only_once() {
    let mut h = app(BOX);
    // A new project doesn't come with them.
    assert!(!h.state().session.model.families.contains_key("Switch, single-pole"));
    press(&mut h, "Electrical");
    press(&mut h, "Load AREI Symbols");
    let families = |h: &Harness<BimApp>| h.state().session.model.families.clone();
    let loaded = families(&h);
    assert!(loaded.contains_key("Switch, single-pole") && loaded.contains_key("Socket, protective contact"));
    assert!(!h.state().status.error, "{}", h.state().status.text);
    // Again changes nothing, and the Device tool lists the symbols of its kinds.
    press(&mut h, "Load AREI Symbols");
    assert_eq!(families(&h), loaded);
    press(&mut h, "Device");
    press(&mut h, "Type Selector");
    assert!(h.query_by_label("Switch, single-pole: Standard").is_some());
    assert!(h.query_by_label("Cooker: Standard").is_none(), "a cooker is not a device");
    // And one placed on the plan is a component of its family.
    h.get_by_label("Switch, single-pole: Standard").scroll_to_me();
    h.run();
    press(&mut h, "Switch, single-pole: Standard");
    click(&mut h, P2(2000.0, 2000.0));
    let placed = ids(&h, "component");
    assert_eq!(field(&h, placed[0], "family"), json!("Switch, single-pole"));
}

/// A plan with a box of walls, a ceiling luminaire, an outlet and a switch.
const FIXTURES_PLAN: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family": "Ceiling Luminaire", "at": [2000, 2000], "offset": -2000}
component {"family": "Outlet", "type": "Low 300", "at": [1000, 300]}
component {"family": "Switch", "type": "Low 300", "at": [3000, 300]}"#;

/// The component of `family`, by its id.
fn placed(h: &Harness<BimApp>, family: &str) -> Id {
    ids(h, "component").into_iter().find(|id| field(h, *id, "family") == json!(family)).unwrap()
}

/// What the plan of Level 1 draws of element `id`, as the window's own view of it shows: its primitives.
fn drawn_of(h: &Harness<BimApp>, id: Id) -> usize {
    let d = bimcraft_core::render::plan(&h.state().session.model, 100000, 1600, 1000);
    d.owners.iter().filter(|o| **o == Some(id)).count()
}

/// Hiding Lighting Fixtures in Visibility/Graphics on the plan leaves the luminaires out of it, and the outlets and switches in.
fn lighting_hidden_in_visibility_graphics(mut h: Harness<'static, BimApp>) {
    let (lamp, outlet, switch) = (placed(&h, "Ceiling Luminaire"), placed(&h, "Outlet"), placed(&h, "Switch"));
    assert!([lamp, outlet, switch].iter().all(|id| drawn_of(&h, *id) > 0), "all three are drawn to begin with");
    shortcut(&mut h, "VV");
    // Each family category is a row of its own: Lighting, Outlets, Switches… and no Components row.
    for row in ["Lighting Fixtures", "Outlets", "Switches", "Electrical Equipment", "Data Outlets"] {
        assert!(h.query_by_role_and_label(Role::CheckBox, row).is_some(), "{row}");
    }
    assert!(h.query_by_role_and_label(Role::CheckBox, "Components").is_none());
    pick(&mut h, Role::CheckBox, "Lighting Fixtures");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(g.categories["lighting"].hidden && !g.categories.contains_key("component"));
    assert_eq!(drawn_of(&h, lamp), 0, "the luminaire is gone from the plan");
    assert!(drawn_of(&h, outlet) > 0 && drawn_of(&h, switch) > 0, "the outlet and the switch stay");
    // Level 2's plan is its own view: its luminaires are not touched.
    assert!(bimcraft_core::graphics::Look::of(&h.state().session.model, 100001).shows(lamp));
}

#[test]
fn hiding_lighting_in_visibility_graphics_hides_the_luminaires_of_the_plan_in_rev() {
    lighting_hidden_in_visibility_graphics(app(FIXTURES_PLAN));
}

#[test]
fn hiding_lighting_in_visibility_graphics_hides_the_luminaires_of_the_plan_in_bimcraft() {
    lighting_hidden_in_visibility_graphics(bimcraft(FIXTURES_PLAN));
}

/// A project from before the rows were split, which hid `component` in a view, shows its rows as hidden and lets the view show
/// one of them again.
fn an_older_components_override_is_the_rows_of_the_family_categories(mut h: Harness<'static, BimApp>) {
    let (lamp, outlet) = (placed(&h, "Ceiling Luminaire"), placed(&h, "Outlet"));
    h.state_mut().run("graphics", json!({"view": 100000, "hide": ["component"]}));
    h.run();
    assert!(drawn_of(&h, lamp) == 0 && drawn_of(&h, outlet) == 0);
    shortcut(&mut h, "VV");
    // Lighting Fixtures is shown as hidden, so a click shows it, and the rest stay hidden.
    pick(&mut h, Role::CheckBox, "Lighting Fixtures");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(!g.categories.contains_key("component") && !g.hides("lighting") && g.hides("outlet"), "{g:?}");
    assert!(drawn_of(&h, lamp) > 0 && drawn_of(&h, outlet) == 0);
}

#[test]
fn an_older_components_override_is_the_rows_of_the_family_categories_in_rev() {
    an_older_components_override_is_the_rows_of_the_family_categories(app(FIXTURES_PLAN));
}

#[test]
fn an_older_components_override_is_the_rows_of_the_family_categories_in_bimcraft() {
    an_older_components_override_is_the_rows_of_the_family_categories(bimcraft(FIXTURES_PLAN));
}

/// A distribution board placed by command, and selected.
fn board_selected(h: &mut Harness<BimApp>, at: [i32; 2]) -> Id {
    let r = h.state_mut().session.execute("component", &json!({"family": "Distribution Board", "type": "12 circuits", "at": at}));
    let id = r.expect("a board")["id"].as_u64().expect("its id");
    h.state_mut().selection = vec![id];
    h.run();
    id
}

fn panel_of(h: &Harness<BimApp>, id: Id) -> Option<bimcraft_core::electrical::Panel> {
    match h.state().session.model.elements.get(id) {
        Some(Element::Component(c)) => c.panel.clone(),
        _ => None,
    }
}

#[test]
fn a_distribution_boards_electrical_data_is_set_in_its_properties_and_undone() {
    let mut h = app(BOX);
    let main = board_selected(&mut h, [1000, 1000]);
    let sub = board_selected(&mut h, [3000, 1000]);
    assert!(h.query_by_label("Distribution System").is_some(), "the group is there for a board");
    let steps = h.state().session.history().len();
    choose(&mut h, "Distribution System", "230/400 V");
    type_role(&mut h, Role::TextInput, "Mains", "63");
    type_role(&mut h, Role::TextInput, "Max #1 Pole Breakers", "24");
    let p = panel_of(&h, sub).expect("it has data now");
    assert_eq!((p.distribution.as_deref(), p.mains, p.slots), (Some("230/400 V"), Some(63.0), Some(24)));
    assert_eq!(h.state().session.history().len(), steps + 3, "a step for each edit");
    // Supply From lists the other boards, by id and type.
    choose(&mut h, "Supply From", &format!("{main} 12 circuits"));
    assert_eq!(panel_of(&h, sub).unwrap().supply_from, Some(h.state().session.model.guid(main)));
    // The one it feeds says so.
    h.state_mut().selection = vec![main];
    h.run();
    assert!(h.query_by_label(&sub.to_string()).is_some(), "Supplies lists the board it feeds");
    // Undone, a step at a time.
    h.state_mut().selection = vec![sub];
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(panel_of(&h, sub).unwrap().supply_from, None);
    // A field emptied takes the value away; one that is no number is said, and changes nothing.
    type_role(&mut h, Role::TextInput, "Mains", "");
    assert_eq!(panel_of(&h, sub).unwrap().mains, None);
    type_role(&mut h, Role::TextInput, "Mains", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(panel_of(&h, sub).unwrap().mains, None);
}

#[test]
fn only_a_distribution_board_has_the_electrical_group() {
    let mut h = app(BOX);
    let r = h.state_mut().session.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000, 1000]}));
    h.state_mut().selection = vec![r.expect("a luminaire")["id"].as_u64().expect("its id")];
    h.run();
    assert!(h.query_by_label("Distribution System").is_none());
}

/// A board on 127/220 V and `n` luminaires (127 V, 12 VA), by command; the board and the luminaires selected.
fn board_and_lamps(h: &mut Harness<BimApp>, n: i32) -> (Id, Vec<Id>) {
    let board = board_selected(h, [1000, 1000]);
    let s = &mut h.state_mut().session;
    s.execute("panel", &json!({"id": board, "distribution": "127/220 V", "mains": 63, "slots": 24})).expect("the board's system");
    let lamps: Vec<Id> = (0..n)
        .map(|i| {
            let r = s.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000 + 1000 * i, 2000]}));
            r.expect("a luminaire")["id"].as_u64().expect("its id")
        })
        .collect();
    h.state_mut().selection = std::iter::once(board).chain(lamps.iter().copied()).collect();
    h.run();
    (board, lamps)
}

fn circuit_of(h: &Harness<BimApp>, id: Id) -> Option<bimcraft_core::electrical::Circuit> {
    match h.state().session.model.elements.get(id) {
        Some(Element::Circuit(c)) => Some(c.clone()),
        _ => None,
    }
}

#[test]
fn create_circuit_puts_the_selected_devices_on_the_selected_board_and_selects_it() {
    let mut h = app(BOX);
    let (board, lamps) = board_and_lamps(&mut h, 3);
    from_tab(&mut h, "Electrical", "Create Circuit");
    let made = h.state().selection.clone();
    let [id] = made[..] else { panic!("the circuit is selected: {made:?}") };
    let c = circuit_of(&h, id).expect("a circuit");
    let m = &h.state().session.model;
    assert_eq!(c.panel, m.guid(board));
    assert_eq!(c.devices, lamps.iter().map(|l| m.guid(*l)).collect::<Vec<_>>());
    assert_eq!((c.number, c.poles), (1, 1));
    // Its palette shows what it loads, and the group is the circuit's.
    assert!(h.query_by_label("Circuit Number").is_some());
    assert!(h.query_by_label("Distribution System").is_none());
    // Undone, it is gone.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(circuit_of(&h, id).is_none());
}

#[test]
fn create_circuit_says_what_is_missing_and_makes_nothing() {
    let mut h = app(BOX);
    // The tab first: a selected board's palette has a group of the same name.
    press(&mut h, "Electrical");
    let board = board_selected(&mut h, [1000, 1000]);
    press(&mut h, "Create Circuit");
    assert!(h.state().status.error, "a board with no devices: {}", h.state().status.text);
    let r = h.state_mut().session.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000, 2000]}));
    h.state_mut().selection = vec![r.expect("a luminaire")["id"].as_u64().expect("its id")];
    h.run();
    press(&mut h, "Create Circuit");
    assert!(h.state().status.error, "devices with no board: {}", h.state().status.text);
    let n = h.state().session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Circuit(_))).count();
    assert_eq!((n, board > 0), (0, true));
}

#[test]
fn a_circuits_properties_edit_it_through_the_circuit_command_and_say_what_it_loads() {
    let mut h = app(BOX);
    let (_, lamps) = board_and_lamps(&mut h, 2);
    from_tab(&mut h, "Electrical", "Create Circuit");
    let id = h.state().selection[0];
    // Two 12 VA luminaires at 127 V.
    assert!(h.query_by_label("24 VA").is_some(), "its load is shown");
    type_role(&mut h, Role::TextInput, "Circuit Number", "7");
    type_role(&mut h, Role::TextInput, "Rating", "10");
    type_role(&mut h, Role::TextInput, "Name", "Sala");
    let c = circuit_of(&h, id).expect("a circuit");
    assert_eq!((c.number, c.rating_a, c.name.as_str()), (7, 10.0, "Sala"));
    assert_eq!(c.devices.len(), lamps.len());
    // A number it is not is said, and changes nothing.
    type_role(&mut h, Role::TextInput, "Rating", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(circuit_of(&h, id).map(|c| c.rating_a), Some(10.0));
    // A value the core refuses is said too, and the circuit stays.
    type_role(&mut h, Role::TextInput, "Number of Poles", "2");
    assert!(h.state().status.error, "two poles against one-pole luminaires: {}", h.state().status.text);
    assert_eq!(circuit_of(&h, id).map(|c| c.poles), Some(1));
}

/// A board on 127/220 V with a circuit of two luminaires, selected, and its panel schedule made by the command.
fn board_with_a_circuit(h: &mut Harness<BimApp>) -> (Id, Id, Id) {
    let (board, lamps) = board_and_lamps(h, 2);
    let s = &mut h.state_mut().session;
    let circuit = s.execute("circuit", &json!({"devices": lamps, "panel": board})).expect("a circuit")["id"].as_u64().expect("its id");
    let view =
        s.execute("panel_schedule", &json!({"panel": board, "name": "QD-1"})).expect("a panel schedule")["id"].as_u64().expect("its id");
    h.state_mut().selection = vec![board];
    h.run();
    (board, circuit, view)
}

#[test]
fn electrical_panel_schedule_makes_the_selected_boards_schedule_and_opens_it() {
    let mut h = app(BOX);
    press(&mut h, "Electrical");
    let board = board_selected(&mut h, [1000, 1000]);
    press(&mut h, "Panel Schedule");
    let [view] = ids(&h, "panelschedule")[..] else { panic!("one panel schedule: {:?}", ids(&h, "panelschedule")) };
    assert_eq!(h.state().sheet, Sheet::Table(view), "it is open");
    assert_eq!(field(&h, view, "panel_id"), json!(board));
    // Its bar and its summary are there.
    for label in ["Mark as Spare", "Mark as Space", "Load Summary by Phase", "Load Summary by Classification"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // Nothing selected that is a board is said, and makes nothing.
    h.state_mut().selection.clear();
    h.run();
    h.state_mut().sheet = Sheet::Plan(100000);
    h.run();
    press(&mut h, "Panel Schedule");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(ids(&h, "panelschedule").len(), 1);
}

#[test]
fn a_panel_schedule_is_in_the_browser_and_place_view_puts_it_on_a_sheet() {
    let mut h = app_at(BOX, 0.05);
    let (_, _, view) = board_with_a_circuit(&mut h);
    assert!(h.query_by_label("QD-1").is_some(), "the project browser lists it");
    assert!(h.query_by_label("Panel Schedules").is_some());
    press(&mut h, "View");
    press(&mut h, "Sheet");
    press(&mut h, "View");
    press(&mut h, "Place View");
    press(&mut h, "Panel Schedule: QD-1");
    let [vp] = ids(&h, "viewport")[..] else { panic!("one viewport") };
    assert_eq!(field(&h, vp, "view"), json!(view));
    // Placed, it is no longer offered; a double click on it opens it.
    press(&mut h, "View");
    press(&mut h, "Place View");
    assert!(h.query_by_label("Panel Schedule: QD-1").is_none());
    key(&mut h, Key::Escape);
    let at = field(&h, vp, "at");
    double_click(&mut h, P2(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()));
    assert_eq!(h.state().sheet, Sheet::Table(view));
}

#[test]
fn the_panel_schedule_edits_its_circuits_in_place_and_marks_slots_as_spares_and_spaces() {
    let mut h = app(BOX);
    let (board, circuit, view) = board_with_a_circuit(&mut h);
    h.state_mut().open_sheet(Sheet::Table(view));
    h.run();
    // A cell typed in changes the circuit and the totals.
    type_role(&mut h, Role::TextInput, "Description", "Iluminação");
    type_role(&mut h, Role::TextInput, "Trip", "10");
    let c = circuit_of(&h, circuit).expect("a circuit");
    assert_eq!((c.name.as_str(), c.rating_a), ("Iluminação", 10.0));
    type_role(&mut h, Role::TextInput, "Trip", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(circuit_of(&h, circuit).map(|c| c.rating_a), Some(10.0));
    // A slot picked is marked a spare, then a space again.
    press(&mut h, "5");
    press(&mut h, "Mark as Spare");
    let spare = h.state().session.model.elements.iter().find_map(|(i, e)| matches!(e, Element::Circuit(c) if c.number == 5).then_some(*i));
    let spare = spare.expect("a spare on slot 5");
    assert!(circuit_of(&h, spare).is_some_and(|c| c.devices.is_empty()));
    press(&mut h, "Mark as Space");
    assert!(circuit_of(&h, spare).is_none(), "a space has no breaker");
    // A circuit is moved to a phase by the bar: slot 3 is on B.
    h.state_mut().panel_slot = Some(1);
    h.run();
    press(&mut h, "Phase B");
    assert_eq!(circuit_of(&h, circuit).map(|c| c.number), Some(3));
    assert_eq!(h.state().session.model.panel_feeds(board).len(), 0);
    // Undone like any edit.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(circuit_of(&h, circuit).map(|c| c.number), Some(1));
}

#[test]
fn a_pipe_is_drawn_sloped_and_of_the_diameter_typed_on_the_options_bar_and_its_chain_goes_on_falling() {
    let mut h = app(BOX);
    from_tab(&mut h, "Plumbing", "Pipe");
    assert!(h.query_by_label("Diameter:").is_some() && h.query_by_label("Slope:").is_some(), "on the Options Bar");
    h.state_mut().pipe_diameter = "110".into();
    h.state_mut().pipe_slope = "2".into();
    // Its fittings are another test's: here the runs end where they were drawn.
    h.state_mut().auto_fittings = false;
    // 4 m at 2 %: it falls 80 mm; the next, 3 m on, goes on from there and falls 60 more.
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    click(&mut h, P2(5000.0, 4000.0));
    let made = ids(&h, "pipe");
    assert_eq!(made.len(), 2, "{:?}", h.state().status);
    assert_eq!(axis(&h, made[0]), json!([[1000.0, 1000.0, 0.0], [5000.0, 1000.0, -80.0]]));
    assert_eq!(axis(&h, made[1]), json!([[5000.0, 1000.0, -80.0], [5000.0, 4000.0, -140.0]]));
    // Of a round type 110 across, made for it.
    let ty = field(&h, made[0], "type");
    let m = &h.state().session.model;
    let t = &m.types.runs["pipe"][ty.as_str().unwrap()];
    assert!(t.round && t.width == 110.0, "{ty}");
    // A slope that isn't a number says so, and makes nothing.
    key(&mut h, Key::Escape);
    h.state_mut().pipe_slope = "steep".into();
    click(&mut h, P2(1000.0, 3000.0));
    click(&mut h, P2(3000.0, 3000.0));
    assert_eq!(ids(&h, "pipe").len(), 2);
    assert!(h.state().status.error && h.state().status.text.contains("slope"), "{:?}", h.state().status);
}

#[test]
fn a_pipe_drawn_round_a_corner_gets_an_elbow_of_the_diameter_typed_unless_fittings_are_off() {
    let mut h = app(BOX);
    from_tab(&mut h, "Plumbing", "Pipe");
    assert!(h.query_by_label("Fittings").is_some(), "on the Options Bar, on");
    h.state_mut().pipe_diameter = "150".into();
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(5000.0, 1000.0));
    click(&mut h, P2(5000.0, 4000.0));
    assert_eq!(ids(&h, "pipe").len(), 2, "{:?}", h.state().status);
    let m = &h.state().session.model;
    let elbows: Vec<String> = m
        .elements
        .iter()
        .map(|(_, e)| e)
        .filter_map(|e| if let Element::Component(c) = e { Some(c.family.clone()) } else { None })
        .filter(|f| m.families.get(f).is_some_and(|f| f.category == bimcraft_core::family::Category::PipeFitting))
        .collect();
    assert_eq!(elbows.len(), 1, "{elbows:?}");
    assert!(elbows[0].contains("Ø150") && elbows[0].contains("90°"), "{elbows:?}");
    // Off, nothing is placed.
    let components =
        |h: &Harness<BimApp>| h.state().session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Component(_))).count();
    let before = components(&h);
    key(&mut h, Key::Escape);
    h.state_mut().auto_fittings = false;
    click(&mut h, P2(1000.0, 6000.0));
    click(&mut h, P2(4000.0, 6000.0));
    click(&mut h, P2(4000.0, 8000.0));
    assert_eq!(ids(&h, "pipe").len(), 4, "{:?}", h.state().status);
    assert_eq!(components(&h), before);
}

#[test]
fn a_ducts_end_dragged_onto_anothers_end_gets_an_elbow() {
    let mut h = app("duct {\"points\": [[0,0],[4000,0]], \"offset\": 3000}\nduct {\"points\": [[4000,800],[4000,4000]], \"offset\": 3000}");
    let fittings = |h: &Harness<BimApp>| {
        let m = &h.state().session.model;
        m.elements
            .iter()
            .filter(|(_, e)| matches!(e, Element::Component(c) if m.families.get(&c.family).is_some_and(|f| f.category == bimcraft_core::family::Category::DuctFitting)))
            .count()
    };
    assert_eq!(fittings(&h), 0);
    click(&mut h, P2(4000.0, 2500.0));
    drag(&mut h, P2(4000.0, 800.0), P2(4000.0, 0.0));
    assert_eq!(fittings(&h), 1, "{:?}", h.state().status);
}

/// The centre line of run `id`, start then end.
fn ends_of(h: &Harness<BimApp>, id: Id) -> [[f64; 3]; 2] {
    let m = &h.state().session.model;
    let g = m.elements.get(id).and_then(|e| m.run_geom(e)).unwrap();
    [g.a, g.b]
}

/// The families of the duct fittings there are.
fn duct_fittings(h: &Harness<BimApp>) -> Vec<(Id, String)> {
    let m = &h.state().session.model;
    let of = |e: &Element| if let Element::Component(c) = e { Some(c.family.clone()) } else { None };
    m.elements.iter().filter_map(|(id, e)| Some((*id, of(e)?))).filter(|(_, f)| f.starts_with("Duct ")).collect()
}

const DUCTS: &str = "type {\"category\":\"duct\",\"name\":\"Big\",\"width\":600,\"depth\":400}
type {\"category\":\"duct\",\"name\":\"Small\",\"width\":300,\"depth\":200}
duct {\"points\":[[0,0],[6000,0]],\"type\":\"Big\",\"offset\":500,\"system\":\"Supply Air\"}";

#[test]
fn a_transitions_taper_is_picked_on_its_right_click_menu_and_a_filter_is_made_for_a_system() {
    let mut h = app(&format!("{DUCTS}\nduct {{\"points\":[[6000,0],[12000,0]],\"type\":\"Small\",\"offset\":500,\"fittings\":true}}"));
    let made = duct_fittings(&h);
    assert!(made.len() == 1 && made[0].1.contains(" Transition "), "{made:?}");
    let small = ids(&h, "duct")[1];
    h.state_mut().selection = vec![made[0].0];
    h.run();
    let menu: Vec<_> = h.state().context_items().into_iter().flatten().map(|i| i.action).collect();
    assert!(menu.contains(&crate::context::Action::Taper("left")) && !menu.contains(&crate::context::Action::JoinFitting));
    h.state_mut().act(crate::context::Action::Taper("left"));
    assert!((ends_of(&h, small)[0][1] - 150.0).abs() < 0.1, "{:?} {:?}", ends_of(&h, small), h.state().status);
    // The small duct went on in the big one's system, so both, and the transition, are the filter's.
    h.state_mut().run(
        "filter",
        json!({"name": "Supply Air", "categories": ["duct", "component"],
        "rules": [{"field": "System", "op": "equals", "value": "Supply Air"}]}),
    );
    let m = &h.state().session.model;
    assert_eq!(m.view_filters["Supply Air"].matching(m).len(), 3);
}

#[test]
fn ducts_drawn_on_the_canvas_take_the_taper_and_the_branch_of_the_options_bar() {
    let mut h = app(DUCTS);
    from_tab(&mut h, "HVAC", "Duct");
    assert!(h.query_by_label("Taper:").is_some() && h.query_by_label("Branch:").is_some() && h.query_by_label("System Type:").is_some());
    h.state_mut().run_taper = "right";
    h.state_mut().run_branch = "tee";
    let m = std::sync::Arc::clone(&h.state().session.model);
    let level = m.levels()[0].0;
    let p = h.state().run_params(&m, "duct", level, P2(0.0, 0.0), P2(1000.0, 0.0)).unwrap();
    assert_eq!((&p["taper"], &p["branch"]), (&json!("right"), &json!("tee")), "{p}");
}

#[test]
fn trim_extend_takes_ducts_two_to_a_corner_and_one_to_a_wall() {
    let mut h = app("duct {\"points\":[[1000,1000],[4000,1000]],\"offset\":500}
duct {\"points\":[[6000,2000],[6000,4000]],\"offset\":500}
wall {\"points\":[[0,6000],[8000,6000]]}");
    let d = ids(&h, "duct");
    shortcut(&mut h, "TR");
    click(&mut h, P2(2000.0, 1000.0));
    click(&mut h, P2(6000.0, 3000.0));
    assert_eq!(duct_fittings(&h).len(), 1, "{:?}", h.state().status);
    h.state_mut().set_tool(Tool::TrimTo { boundary: None, many: false });
    click(&mut h, P2(1000.0, 6000.0));
    click(&mut h, P2(6000.0, 3000.0));
    assert!((ends_of(&h, d[1])[1][1] - 6000.0).abs() < 0.1, "{:?} {:?}", ends_of(&h, d[1]), h.state().status);
}

#[test]
fn a_run_being_routed_shows_its_angle_from_the_one_before_in_the_plan() {
    for c in ["pipe", "duct", "cabletray", "beam"] {
        let mut h = app(&format!(
            "{} {{\"points\": [[1000, 1000], [4000, 1000]], \"offset\": 500}}",
            if c == "cabletray" { "cable_tray" } else { c }
        ));
        let m = std::sync::Arc::clone(&h.state().session.model);
        let level = m.levels()[0].0;
        let turn = |h: &Harness<BimApp>, to: P2| h.state().run_turn(&m, c, level, P2(4000.0, 1000.0), to);
        assert_eq!(turn(&h, P2(5000.0, 2000.0)), Some((Some(P2(1.0, 0.0)), 45.0)), "{c}");
        // Drawn with the tool on, the start clicked and the cursor off to a side.
        h.state_mut().set_tool(Tool::Run(c, Some(P2(4000.0, 1000.0))));
        let at = h.state().screen(P2(4000.0, 3000.0));
        h.hover_at(at);
        h.run();
        let shown = format!("{:?}", h.output().shapes);
        assert!(shown.contains("90°"), "{c}: the angle is on the canvas");
        // `BIMCRAFT_GUIDES_DUMP=<folder>` writes what a person would look at, at 45 degrees.
        if let Ok(folder) = std::env::var("BIMCRAFT_GUIDES_DUMP") {
            let at = h.state().screen(P2(5500.0, 2500.0));
            h.hover_at(at);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("angle-{c}.png"))).unwrap();
        }
    }
}

#[test]
fn a_run_being_routed_in_the_3d_view_shows_its_angle_from_the_one_before() {
    let mut h = app("duct {\"points\": [[0, 0], [4000, 0]], \"offset\": 2600}");
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().set_tool(Tool::Run("duct", Some(P2(4000.0, 0.0))));
    let d = ids(&h, "duct")[0];
    h.state_mut().run_from3d = Some(ends_of(&h, d)[1]);
    let r = h.state().orbit.rect;
    for at in [r.center() + egui::vec2(120.0, 90.0), r.center() + egui::vec2(160.0, -60.0)] {
        h.hover_at(at);
        h.run();
        let shown = format!("{:?}", h.output().shapes);
        assert!(shown.contains('°'), "the angle is in the view");
    }
    if let Ok(folder) = std::env::var("BIMCRAFT_GUIDES_DUMP") {
        h.render().unwrap().save(std::path::Path::new(&folder).join("angle-3d.png")).unwrap();
    }
}
