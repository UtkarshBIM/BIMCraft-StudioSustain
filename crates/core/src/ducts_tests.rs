//! Ducts sized by the air they carry.

use serde_json::{Value, json};

use crate::ducts::{self, DuctRules, Size};
use crate::engine::Session;
use crate::ids::Id;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}
fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}

/// A main 12 m long from an open end, with terminals every 3 m beside it, `n` of them.
fn main_with(s: &mut Session, n: usize) -> (Id, Vec<Id>) {
    let duct = ids(&run(s, "duct", json!({"points": [[0, 0], [12000, 0]], "offset": 3900})))[0];
    run(s, "level", json!({"name": "Up", "elevation": 5000}));
    let made: Vec<Id> = (0..n)
        .map(|i| {
            let t = run(s, "component", json!({"family": "Square Ceiling Diffuser", "at": [1500 + 3000 * i, 2500]}));
            t["id"].as_u64().or_else(|| ids(&t).first().copied()).unwrap()
        })
        .collect();
    (duct, made)
}

#[test]
fn friction_is_darcys_and_a_size_is_the_smallest_within_both_limits() {
    // 1000 l/s in a 500 mm duct of 0.09 mm roughness: 5.09 m/s, f 0.0174 by Colebrook, 0.54 Pa/m.
    let f = ducts::friction(1000.0, 500.0, 0.09);
    assert!((f - 0.54).abs() < 0.02, "{f}");
    // Huebscher: 600 x 300 has the friction of 457 round.
    assert!((Size::Rect(600.0, 300.0).equivalent() - 457.0).abs() < 2.0);
    let s = Session::new();
    let rules = s.model.rules::<DuctRules>();
    assert_eq!(rules.round(1000.0, 0.8, 7.5), Some(Size::Round(500.0)));
    // Friction would let 500 by; the speed asks for more.
    assert_eq!(rules.round(1000.0, 0.8, 5.0), Some(Size::Round(630.0)));
    let Some(Size::Rect(w, h)) = rules.rect(1000.0, 0.8, 7.5, 250.0) else { panic!("none") };
    assert!(h <= 250.0 && w / h <= rules.max_aspect && ducts::friction(1000.0, Size::Rect(w, h).equivalent(), 0.09) <= 0.8, "{w} x {h}");
    assert_eq!(rules.round(1.0e6, 0.8, 7.5), None);
}

#[test]
fn the_ducts_of_a_branch_take_the_sizes_their_terminals_ask() {
    let mut s = Session::new();
    let (main, terminals) = main_with(&mut s, 3);
    run(&mut s, "connect_into", json!({"ids": terminals, "run": main}));
    let r = run(&mut s, "duct_size", json!({}));
    assert!(r["notes"][0].as_str().unwrap().contains("air_flow"), "{r}");
    run(&mut s, "air_flow", json!({"ids": terminals, "total": 450}));
    // Both of the main's ends are open: it can't be told which the air comes in by.
    let r = run(&mut s, "duct_size", json!({}));
    assert!(r["ducts"].as_array().unwrap().is_empty() && r["notes"][0].as_str().unwrap().contains("source"), "{r}");
    let level = s.model.elements.get(main).and_then(|e| s.model.level_of(e)).and_then(|l| s.model.elements.id(l)).unwrap();
    let unit = run(&mut s, "component", json!({"family": "Air Handling Unit", "at": [-4000, 0], "level": level}));
    let unit = unit["id"].as_u64().or_else(|| ids(&unit).first().copied()).unwrap();
    let joined = run(&mut s, "route", json!({"from": unit, "to": main}));
    let r = run(&mut s, "duct_size", json!({}));
    let of = |r: &Value, id: Id| r["ducts"].as_array().unwrap().iter().find(|d| d["id"] == json!(id)).cloned().unwrap_or(Value::Null);
    let m = of(&r, main);
    assert!((m["flow"].as_f64().unwrap() - 450.0).abs() < 0.1 && m["role"] == "main", "{joined} {r}");
    let runouts: Vec<&Value> = r["ducts"].as_array().unwrap().iter().filter(|d| d["role"] == "runout").collect();
    assert!(runouts.len() >= 3 && runouts.iter().all(|d| d["flow"] == json!(150.0)), "{r}");
    let before = s.model.clone();
    let done = run(&mut s, "duct_size", json!({"apply": true, "max_depth": 300}));
    assert!(!done["changed"].as_array().unwrap().is_empty());
    assert!(!std::sync::Arc::ptr_eq(&before, &s.model));
    // Sized, they are as they should be, and still joined.
    let again = run(&mut s, "duct_size", json!({"max_depth": 300}));
    assert_eq!(again["changed"], json!([]), "{again}");
    assert_eq!(again["ducts"].as_array().unwrap().len(), r["ducts"].as_array().unwrap().len());
    for d in again["ducts"].as_array().unwrap() {
        let most = if d["role"] == "runout" { 3.0 } else { 7.5 };
        assert!(d["now"]["speed"].as_f64().unwrap() <= most + 0.01 && d["now"]["friction"].as_f64().unwrap() <= 0.81, "{d}");
    }
    run(&mut s, "undo", json!({}));
    assert_eq!(s.model.elements, before.elements);
}

#[test]
fn one_duct_is_sized_by_its_flow_and_what_makes_no_sense_is_refused() {
    let mut s = Session::new();
    let r = run(&mut s, "duct_size", json!({"flow": 1000, "shape": "round"}));
    assert_eq!((&r["diameter"], &r["role"]), (&json!(500.0), &json!("main")), "{r}");
    assert!(r["rectangular"]["width"].as_f64().is_some());
    // The project's own rule.
    run(&mut s, "building_code", json!({"discipline": "mechanical", "rules": {"duct_sizing": {"friction": 0.3}}}));
    let less = run(&mut s, "duct_size", json!({"flow": 1000, "shape": "round"}));
    assert!(less["diameter"].as_f64() > r["diameter"].as_f64(), "{less}");
    for (p, says) in [
        (json!({"flow": -1}), "flow"),
        (json!({"flow": 1e6}), "no duct"),
        (json!({"flow": 100, "apply": true}), "apply"),
        (json!({"role": "main"}), "role"),
        (json!({"source": 7}), "7"),
        (json!({"shape": "oval"}), "shape"),
    ] {
        let e = s.execute("duct_size", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [3000, 0]]}));
    assert!(s.execute("air_flow", &json!({"ids": ids(&wall), "flow": 10})).is_err());
}
