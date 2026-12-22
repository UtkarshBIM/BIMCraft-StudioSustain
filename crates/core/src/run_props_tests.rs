//! A pipe's, a duct's and a cable tray's Revit rows (size, elevations, slope) edited through `modify`; equipment's connectors
//! a run starts on; the starter fittings; a fitting placed on a run; and the fittings that follow their runs.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Category;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(v: &Value, key: &str) -> Vec<Id> {
    v[key].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

fn json_of(s: &Session, id: Id) -> Value {
    crate::element_json(&s.model, id)
}

fn close(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|a| (a - b).abs() < 0.05)
}

fn one(s: &mut Session, command: &str, p: Value) -> Id {
    let v = run(s, command, p);
    ids(&v, "ids").first().copied().or_else(|| v["id"].as_u64()).unwrap_or_else(|| panic!("{command} made {v}"))
}

#[test]
fn a_duct_says_its_size_and_its_top_middle_and_bottom_elevations_and_takes_each() {
    let mut s = Session::new();
    let d = one(&mut s, "duct", json!({"points": [[0, 0], [5000, 0]], "type": "Rectangular 600 x 400", "offset": 3000}));
    let e = json_of(&s, d);
    assert_eq!(e["size"], json!("600 x 400"), "{e}");
    assert!(close(&e["width"], 600.0) && close(&e["height"], 400.0), "{e}");
    assert!(close(&e["middle_elevation"], 3000.0) && close(&e["top_elevation"], 3200.0) && close(&e["bottom_elevation"], 2800.0), "{e}");
    // Level, it has no slope to show; it says one only of what slopes.
    assert!(e["slope"].is_null() || close(&e["slope"], 0.0), "{e}");
    // Its bottom put at 2500: all of it goes down, its middle 2700.
    run(&mut s, "modify", json!({"ids": [d], "bottom_elevation": 2500}));
    let e = json_of(&s, d);
    assert!(close(&e["middle_elevation"], 2700.0) && close(&e["top_elevation"], 2900.0), "{e}");
    run(&mut s, "modify", json!({"ids": [d], "top_elevation": 3500}));
    assert!(close(&json_of(&s, d)["middle_elevation"], 3300.0));
    // A size typed: a type of that size, made when there's none, and its other ducts keep theirs.
    let other = one(&mut s, "duct", json!({"points": [[0, 3000], [5000, 3000]], "type": "Rectangular 600 x 400", "offset": 3000}));
    run(&mut s, "modify", json!({"ids": [d], "width": 800, "height": 500}));
    let e = json_of(&s, d);
    assert!(close(&e["width"], 800.0) && close(&e["height"], 500.0), "{e}");
    assert_eq!(e["size"], json!("800 x 500"), "{e}");
    assert!(close(&json_of(&s, other)["width"], 600.0));
    // Its middle stays where it was as it grows.
    assert!(close(&e["middle_elevation"], 3300.0), "{e}");
    // A size it has already: the type it is.
    let before = s.model.types.runs["duct"].len();
    run(&mut s, "modify", json!({"ids": [other], "width": 800, "height": 500}));
    assert_eq!(s.model.types.runs["duct"].len(), before, "the 800 x 500 made for the first is the second's too");
    // Undone, it is as it was.
    run(&mut s, "undo", json!({}));
    assert!(close(&json_of(&s, other)["width"], 600.0));
    // Nonsense is refused, and leaves it.
    assert!(s.execute("modify", &json!({"ids": [d], "width": -5})).is_err());
    assert!(s.execute("modify", &json!({"ids": [d], "width": 1e12})).is_err());
    assert!(close(&json_of(&s, d)["width"], 800.0));
}

#[test]
fn a_pipe_takes_a_diameter_and_a_slope_after_it_is_drawn() {
    let mut s = Session::new();
    let p = one(&mut s, "pipe", json!({"points": [[0, 0], [10000, 0]], "diameter": 100, "offset": 1000}));
    run(&mut s, "modify", json!({"ids": [p], "diameter": 150}));
    let e = json_of(&s, p);
    assert!(close(&e["diameter"], 150.0) && e["size"].as_str().is_some_and(|t| t.contains("150")), "{e}");
    // A slope of 2 %: its end 200 mm under its start over its 10 m, its start where it was.
    run(&mut s, "modify", json!({"ids": [p], "slope": -2}));
    let e = json_of(&s, p);
    assert!(close(&e["slope"], -2.0), "{e}");
    assert!(close(&e["start_middle_elevation"], 1000.0) && close(&e["end_middle_elevation"], 800.0), "{e}");
    // Its end's height typed: the slope follows.
    run(&mut s, "modify", json!({"ids": [p], "end_middle_elevation": 1100}));
    assert!(close(&json_of(&s, p)["slope"], 1.0));
    // Level again.
    run(&mut s, "modify", json!({"ids": [p], "slope": 0}));
    let e = json_of(&s, p);
    assert!(close(&e["end_middle_elevation"], 1000.0), "{e}");
    assert!(s.execute("modify", &json!({"ids": [p], "slope": 1e9})).is_err());
    // A round pipe's width is its diameter.
    run(&mut s, "modify", json!({"ids": [p], "width": 125}));
    assert!(close(&json_of(&s, p)["diameter"], 125.0));
}

#[test]
fn the_starter_equipment_and_terminals_have_connectors_of_their_kind() {
    let lib = crate::family::library(crate::language::Language::English);
    let kinds = |name: &str| -> Vec<crate::family::ConnectorKind> {
        let f = lib.get(name).unwrap_or_else(|| panic!("{name} is in the library"));
        f.connectors.iter().map(|k| k.kind).collect()
    };
    use crate::family::ConnectorKind::{Duct, Pipe};
    for name in ["Air Handling Unit", "Fan Coil Unit"] {
        let k = kinds(name);
        assert_eq!(k.iter().filter(|k| **k == Duct).count(), 2, "{name}: its supply and its return air");
        assert_eq!(k.iter().filter(|k| **k == Pipe).count(), 3, "{name}: its chilled water and its condensate");
    }
    assert!(kinds("Wall Split Unit").contains(&Pipe));
    assert_eq!(kinds("Inline Duct Fan"), [Duct, Duct]);
}

#[test]
fn the_starter_library_has_duct_pipe_and_cable_tray_fittings_each_with_its_connectors() {
    let lib = crate::family::library(crate::language::Language::English);
    let want: &[(&str, Category, usize)] = &[
        ("Rectangular Elbow 90", Category::DuctFitting, 2),
        ("Rectangular Elbow 45", Category::DuctFitting, 2),
        ("Rectangular Tee", Category::DuctFitting, 3),
        ("Rectangular Cross", Category::DuctFitting, 4),
        ("Rectangular Transition", Category::DuctFitting, 2),
        ("Rectangular End Cap", Category::DuctFitting, 1),
        ("Round Elbow 90", Category::DuctFitting, 2),
        ("Round Tee", Category::DuctFitting, 3),
        ("Round Reducer", Category::DuctFitting, 2),
        ("Cross", Category::PipeFitting, 4),
        ("Reducer", Category::PipeFitting, 2),
        ("Coupling", Category::PipeFitting, 2),
        ("Cap", Category::PipeFitting, 1),
        ("Cable Tray Horizontal Elbow 90", Category::CableTrayFitting, 2),
        ("Cable Tray Tee", Category::CableTrayFitting, 3),
        ("Cable Tray Cross", Category::CableTrayFitting, 4),
    ];
    for (name, category, n) in want {
        let f = lib.get(*name).unwrap_or_else(|| panic!("{name} is in the library"));
        assert_eq!((f.category, f.connectors.len()), (*category, *n), "{name}");
        // Each of its types builds, its connectors where its forms end.
        let mut s = Session::new();
        for t in f.types.keys() {
            run(&mut s, "component", json!({"family": name, "type": t, "at": [0, 0]}));
        }
    }
}

#[test]
fn a_duct_drawn_from_an_air_handlers_supply_takes_its_size_and_its_height() {
    let mut s = Session::new();
    let ahu = one(&mut s, "component", json!({"family": "Air Handling Unit", "at": [0, 0]}));
    let Some(Element::Component(c)) = s.model.elements.get(ahu).cloned() else { panic!() };
    let (k, at, _) = s
        .model
        .component_connectors(&c)
        .into_iter()
        .find(|(k, _, _)| k.kind == crate::family::ConnectorKind::Duct && k.name.contains("Supply"))
        .unwrap_or_else(|| panic!("its supply air"));
    let at = at.unwrap_or_default();
    let d = one(&mut s, "duct", json!({"points": [[at[0], at[1]], [at[0], at[1] - 4000.0]], "connect": true}));
    let e = json_of(&s, d);
    assert!(close(&e["width"], k.size.unwrap_or_default()) && close(&e["height"], k.height.unwrap_or_default()), "{e} {k:?}");
    assert!(close(&e["start_middle_elevation"], at[2]), "{e} {at:?}");
}

#[test]
fn a_fitting_clicked_on_a_duct_goes_on_it_at_its_height_and_of_its_size() {
    let mut s = Session::new();
    one(&mut s, "duct", json!({"points": [[0, 0], [0, 6000]], "type": "Rectangular 600 x 400", "offset": 2800}));
    let f = one(&mut s, "component", json!({"family": "Rectangular End Cap", "at": [120, 3000], "on_run": true}));
    let Some(Element::Component(c)) = s.model.elements.get(f).cloned() else { panic!() };
    assert!((c.at.0).abs() < 0.01 && (c.at.1 - 3000.0).abs() < 0.01, "on the duct's centre line: {:?}", c.at);
    assert!((c.offset - 2800.0).abs() < 0.01, "{}", c.offset);
    assert!((c.angle - 90.0).abs() < 0.01, "turned along it: {}", c.angle);
    let values = s.model.families[&c.family].types[&c.type_name].clone();
    assert_eq!((values.get("Width").and_then(Value::as_f64), values.get("Depth").and_then(Value::as_f64)), (Some(600.0), Some(400.0)));
    // Clicked where there's no duct, it is placed as it was asked.
    let g = one(&mut s, "component", json!({"family": "Rectangular End Cap", "at": [9000, 9000], "on_run": true}));
    let Some(Element::Component(c)) = s.model.elements.get(g) else { panic!() };
    assert!((c.at.0 - 9000.0).abs() < 0.01);
}

/// The automatic fittings in the model.
fn fittings(s: &Session) -> Vec<(Id, String)> {
    s.model
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Component(c) if crate::fittings::made_here(&c.family) => Some((*id, c.family.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn an_elbow_follows_its_ducts_resized_and_moved_and_goes_when_one_is_dragged_off_it() {
    let mut s = Session::new();
    let v = run(
        &mut s,
        "duct",
        json!({"points": [[0, 0], [5000, 0], [5000, 4000]], "type": "Rectangular 400 x 300", "offset": 3000, "fittings": true}),
    );
    let ducts = ids(&v, "ids");
    let elbow = ids(&v, "fittings")[0];
    let guid = s.model.guid(elbow);
    assert!(fittings(&s)[0].1.contains("400 x 300"), "{:?}", fittings(&s));
    // Both resized: the same elbow, made again of the new size, and the ducts cut back to it.
    run(&mut s, "modify", json!({"ids": ducts, "width": 600, "height": 400}));
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].0, elbow, "it keeps its id");
    assert_eq!(s.model.guid(elbow), guid, "and its GUID");
    assert!(f[0].1.contains("600 x 400"), "{f:?}");
    // Each duct still reaches one of the elbow's connectors.
    let Some(Element::Component(c)) = s.model.elements.get(elbow).cloned() else { panic!() };
    let ports: Vec<[f64; 3]> = s.model.component_connectors(&c).into_iter().filter_map(|(_, at, _)| at).collect();
    assert_eq!(ports.len(), 2);
    for d in &ducts {
        let Some(g) = s.model.elements.get(*d).and_then(|e| s.model.run_geom(e)) else { panic!() };
        let reaches = ports.iter().any(|p| [g.a, g.b].iter().any(|q| (0..3).all(|i| (p[i] - q[i]).abs() < 1.0)));
        assert!(reaches, "{d}: {:?} {:?} {ports:?}", g.a, g.b);
    }
    // Raised, both ducts: the elbow goes up with them.
    run(&mut s, "modify", json!({"ids": ducts, "middle_elevation": 3500}));
    let Some(Element::Component(c)) = s.model.elements.get(elbow) else { panic!("the elbow is still there") };
    assert!((c.offset - 3500.0).abs() < 0.05, "{}", c.offset);
    // Undone, it is as it was.
    run(&mut s, "undo", json!({}));
    let Some(Element::Component(c)) = s.model.elements.get(elbow) else { panic!() };
    assert!((c.offset - 3000.0).abs() < 0.05, "{}", c.offset);
    // The second duct's start dragged away from the corner: the elbow goes, and the first duct reaches the corner.
    run(&mut s, "run_end", json!({"id": ducts[1], "end": "start", "at": [7000, 2000], "z": 3000}));
    assert!(fittings(&s).is_empty(), "{:?}", fittings(&s));
    let r = s.model.elements.get(ducts[0]).and_then(Element::run).cloned().unwrap_or_else(|| panic!());
    assert!((r.end.0 - 5000.0).abs() < 0.05, "{:?}", r.end);
}

#[test]
fn a_pipe_tee_follows_its_branch_resized() {
    let mut s = Session::new();
    run(&mut s, "pipe", json!({"points": [[0, 0], [8000, 0]], "diameter": 150, "offset": 2700}));
    let v = run(&mut s, "pipe", json!({"points": [[4000, 3000], [4000, 0]], "diameter": 100, "offset": 2700, "fittings": true}));
    let branch = ids(&v, "ids")[0];
    let f = fittings(&s);
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].1.contains("Tee") && f[0].1.contains("Ø100"), "{f:?}");
    run(&mut s, "modify", json!({"ids": [branch], "diameter": 125}));
    let g = fittings(&s);
    assert_eq!(g.len(), 1, "{g:?}");
    assert_eq!(g[0].0, f[0].0);
    assert!(g[0].1.contains("Ø125"), "{g:?}");
    let n = run(&mut s, "network", json!({}));
    assert_eq!(n["groups"].as_array().map(Vec::len), Some(1), "{n}");
}
