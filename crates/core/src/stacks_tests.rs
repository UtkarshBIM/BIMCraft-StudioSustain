//! Stacked walls as one wall type.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Wall};
use crate::stacks;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}
fn ids(v: &Value) -> Vec<Id> {
    v["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
}
fn wall(s: &Session, id: Id) -> Wall {
    s.model.wall(id).cloned().unwrap_or_else(|| panic!("no wall {id}"))
}
fn walls(s: &Session) -> usize {
    s.model.elements.values().filter(|e| matches!(e, Element::Wall(_))).count()
}
/// The heights each part of the wall `id` is between, from the bottom.
fn spans(s: &Session, id: Id) -> Vec<(f64, f64)> {
    let m = &s.model;
    let mut v: Vec<(f64, f64)> =
        stacks::parts(m, id).iter().filter_map(|k| m.wall(*k)).map(|w| (m.own_base(w).round(), m.own_top(w).round())).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}
fn volume(s: &Session, id: Id) -> f64 {
    stacks::parts(&s.model, id)
        .iter()
        .flat_map(|k| crate::walls::prisms(&s.model, *k, true))
        .map(|p| crate::walls::prism_volume(&p))
        .sum::<f64>()
        / 1e9
}

/// A wall 5 m long and 3 m high: 900 of `Base`, 300 mm thick, 1700 of `Middle`, 200 thick, and 400 of `Top`, 100 thick.
fn stacked() -> (Session, Id) {
    let mut s = Session::new();
    for (name, t) in [("Base", 300), ("Middle", 200), ("Top", 100)] {
        run(&mut s, "type", json!({"category": "wall", "name": name, "thickness": t}));
    }
    let stack = json!([{"type": "Base", "height": 900}, {"type": "Middle"}, {"type": "Top", "height": 400}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Facade", "stack": stack}));
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]], "type": "Facade", "height": 3000}));
    (s, ids(&w)[0])
}

#[test]
fn a_wall_of_a_stacked_type_is_its_parts_one_over_another() {
    let (mut s, w) = stacked();
    assert_eq!(s.model.types.wall["Facade"].thickness, 300.0, "its thickest part's");
    assert_eq!(walls(&s), 3);
    assert_eq!(spans(&s, w), [(0.0, 900.0), (900.0, 2600.0), (2600.0, 3000.0)]);
    assert!((volume(&s, w) - 5.0 * (0.9 * 0.3 + 1.7 * 0.2 + 0.4 * 0.1)).abs() < 1e-6);
    assert_eq!((wall(&s, w).type_name.as_str(), stacks::type_of(&wall(&s, w))), ("Base", "Facade"));
    // The whole's height is the lowest's, and the middle takes what it leaves.
    run(&mut s, "modify", json!({"id": w, "height": 4000}));
    assert_eq!(spans(&s, w), [(0.0, 900.0), (900.0, 3600.0), (3600.0, 4000.0)]);
    // Too low for them all, the highest aren't there.
    run(&mut s, "modify", json!({"id": w, "height": 800}));
    assert_eq!(spans(&s, w), [(0.0, 800.0)]);
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(spans(&s, w).len(), 3);
    // The type changed changes its walls, and a part's type renamed is followed.
    let stack = json!([{"type": "Base", "height": 600}, {"type": "Middle"}]);
    run(&mut s, "type", json!({"category": "wall", "name": "Facade", "stack": stack}));
    assert_eq!(spans(&s, w), [(0.0, 600.0), (600.0, 4000.0)]);
    run(&mut s, "rename_type", json!({"category": "wall", "type": "Middle", "name": "Brick"}));
    assert_eq!(s.model.types.wall["Facade"].stack[1].type_name, "Brick");
    assert_eq!(spans(&s, w).len(), 2);
    // Saved and opened it is the same.
    let text = serde_json::to_string(&*s.model).unwrap();
    let back: crate::model::Model = serde_json::from_str(&text).unwrap();
    assert!(back.elements.values().eq(s.model.elements.values()));
}

#[test]
fn a_change_to_any_part_is_a_change_to_the_whole() {
    let (mut s, w) = stacked();
    let parts = stacks::parts(&s.model, w);
    run(&mut s, "move", json!({"ids": [parts[1]], "by": [0, 1000]}));
    assert!(stacks::parts(&s.model, w).iter().all(|k| wall(&s, *k).start == P2(0.0, 1000.0)));
    run(&mut s, "move", json!({"ids": [w], "by": [100, 0, 50]}));
    assert!(stacks::parts(&s.model, w).iter().all(|k| wall(&s, *k).start == P2(100.0, 1000.0)));
    assert_eq!(spans(&s, w)[0], (50.0, 950.0));
    // A copy is a stacked wall of its own, whichever parts were copied.
    for of in [vec![w], vec![parts[2]], parts.clone()] {
        let n = walls(&s);
        let made = ids(&run(&mut s, "copy", json!({"ids": of, "by": [0, 5000]})));
        assert_eq!(walls(&s), n + 3, "{of:?}");
        let copy = made.iter().copied().find(|k| s.model.elements.get(*k).is_some()).unwrap();
        assert_eq!(stacks::parts(&s.model, copy).len(), 3, "{of:?}");
        assert!(!stacks::parts(&s.model, copy).contains(&w));
        let all = stacks::parts(&s.model, copy);
        run(&mut s, "delete", json!({"ids": [all[1]]}));
        assert_eq!(walls(&s), n, "one part deleted takes the others");
    }
    // Another type for a part is the whole's.
    run(&mut s, "modify", json!({"ids": [parts[1]], "type": "Top"}));
    assert_eq!((walls(&s), wall(&s, w).type_name.as_str(), wall(&s, w).stack.is_none()), (1, "Top", true));
    assert_eq!(spans(&s, w), [(50.0, 3050.0)]);
    run(&mut s, "modify", json!({"ids": [w], "type": "Facade"}));
    assert_eq!(spans(&s, w).len(), 3);
    // Cut in two: two stacked walls.
    run(&mut s, "split", json!({"id": w, "at": [2600, 1000]}));
    assert_eq!(walls(&s), 6);
    for e in s.model.elements.values() {
        if let Element::Wall(w) = e {
            assert!((w.start.dist(w.end) - 2500.0).abs() < 1.0);
        }
    }
}

#[test]
fn a_door_goes_through_every_part_it_reaches() {
    let (mut s, w) = stacked();
    let whole = volume(&s, w);
    let d = run(&mut s, "door", json!({"wall": w, "offset": 1500}));
    let d = d["id"].as_u64().or_else(|| ids(&d).first().copied()).unwrap();
    let t = s.model.opening_dims(s.model.elements.get(d).unwrap()).unwrap();
    let cut = t.width * (900.0 * 300.0 + (t.height - 900.0) * 200.0) / 1e9;
    assert!((whole - volume(&s, w) - cut).abs() < 1e-6, "{} of {cut}", whole - volume(&s, w));
    // A window placed in the middle part is in the whole, where it was put.
    let middle = stacks::parts(&s.model, w)[1];
    let n = run(&mut s, "window", json!({"wall": middle, "offset": 3500, "sill": 300}));
    let n = n["id"].as_u64().or_else(|| ids(&n).first().copied()).unwrap();
    let Some(Element::Window(o)) = s.model.elements.get(n) else { panic!() };
    assert_eq!((s.model.elements.id(o.host), o.sill), (Some(w), 1200.0));
    // A plan cut over the lowest part shows both.
    let level = s.model.elements.id(wall(&s, w).level).unwrap();
    let view = crate::render::View { cx: 2500.0, cy: 0.0, scale: 0.1, width: 800, height: 400, angle: 0.0 };
    let drawing = crate::render::draw(&s.model, level, view);
    for id in [d, n] {
        assert!(drawing.owners.contains(&Some(id)), "{id} isn't drawn");
    }
    // The parts stay what they are for IFC: three walls, all opened.
    let text = crate::ifc::export(&s.model);
    assert_eq!(text.matches("IFCWALL").count() - text.matches("IFCWALLTYPE").count(), 3);
    assert_eq!(text.matches("IFCRELVOIDSELEMENT").count(), 4, "each cuts the two parts it reaches");
    // A plain wall again, its openings stay.
    run(&mut s, "modify", json!({"ids": [w], "type": "Top"}));
    assert!(s.model.elements.get(d).is_some() && s.model.elements.get(n).is_some());
}

#[test]
fn what_cannot_be_stacked_is_refused() {
    let (mut s, w) = stacked();
    for (stack, says) in [
        (json!([{"type": "Base"}]), "2 to"),
        (json!([{"type": "Base"}, {"type": "Top"}]), "every part but one"),
        (json!([{"type": "Base", "height": 10}, {"type": "Top", "height": 10}]), "every part but one"),
        (json!([{"type": "Base", "height": 1}, {"type": "Top"}]), "high"),
        (json!([{"type": "Nothing", "height": 100}, {"type": "Top"}]), "Nothing"),
        (json!([{"type": "Facade", "height": 100}, {"type": "Top"}]), "Facade"),
        (json!([{"type": "Curtain Wall", "height": 100}, {"type": "Top"}]), "Curtain Wall"),
        (json!("Base"), "stack"),
    ] {
        let e = s.execute("type", &json!({"category": "wall", "name": "New", "stack": stack})).unwrap_err();
        assert!(e.contains(says), "{stack}: {e}");
    }
    assert!(s.execute("type", &json!({"category": "wall", "name": "Facade", "thickness": 100})).is_err());
    assert!(
        s.execute("type", &json!({"category": "wall", "name": "Base", "stack": [{"type": "Middle", "height": 100}, {"type": "Top"}]}))
            .is_err()
    );
    assert!(s.execute("modify", &json!({"id": w, "slant": 5})).is_err());
    assert!(s.execute("delete_type", &json!({"category": "wall", "type": "Middle"})).is_err(), "a part's type is used");
}

#[test]
fn it_is_dragged_by_its_whole_height() {
    use crate::handles::{self, Handle};
    let (s, w) = stacked();
    let top = handles::of(&s.model, w).into_iter().find(|(h, _)| *h == Handle::Top).unwrap().1;
    assert_eq!(top[2], 3000.0);
    let (id, p) = handles::command(&s.model, w, Handle::Top, P2(0.0, 0.0), 3600.0).unwrap();
    assert_eq!((id, p["height"].as_f64()), ("modify", Some(3600.0)));
}
