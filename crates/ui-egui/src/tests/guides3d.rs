//! The guides of the 3D view: what is drawn, dragged and moved there lines up with what is near it along x, y and z.

use super::*;
use bimcraft_core::handles::{self, Handle};
use bimcraft_core::model::Element;

/// Two walls of their own heights and a floor, in the 3D view.
fn walls() -> (Harness<'static, BimApp>, u64, u64) {
    let mut h = wide("");
    let mut wall = |p: Value| h.state_mut().session.execute("wall", &p).unwrap()["ids"][0].as_u64().unwrap();
    let low = wall(json!({"points": [[0, 0], [3000, 0]], "height": 2400}));
    let high = wall(json!({"points": [[4000, 2000], [7000, 2000]], "height": 3400}));
    h.state_mut().session.execute("floor", &json!({"boundary": [[-1000, -3000], [9000, -3000], [9000, 4000], [-1000, 4000]]})).unwrap();
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    (h, low, high)
}

fn wall(h: &Harness<BimApp>, id: u64) -> bimcraft_core::model::Wall {
    match h.state().session.model.elements.get(id) {
        Some(Element::Wall(w)) => w.clone(),
        _ => panic!("no wall {id}"),
    }
}

/// Drags the top of `id` to about the height `z`.
fn lift(h: &mut Harness<BimApp>, id: u64, z: f64) {
    h.state_mut().selection = vec![id];
    h.run();
    let q = handles::of(&h.state().session.model, id).into_iter().find(|(x, _)| *x == Handle::Top).unwrap().1;
    let (a, b) = (h.state().screen3(q), h.state().screen3([q[0], q[1], z]));
    drag_screen(h, a, b, PointerButton::Primary);
}

#[test]
fn a_top_dragged_near_anothers_stops_level_with_it() {
    let (mut h, low, _) = walls();
    // Near the other's 3400, and on no level: level with it. Farther than the snap reaches: where it is dropped.
    lift(&mut h, low, 3385.0);
    assert_eq!(wall(&h, low).height, 3400.0, "{}", h.state().status.text);
    lift(&mut h, low, 4000.0);
    let now = wall(&h, low).height;
    assert!((now - 4000.0).abs() < 40.0, "{now}");
    // With the guides off it goes where it is dropped.
    let _ = h.state_mut().session.execute("modify", &json!({"id": low, "height": 2400}));
    h.state_mut().snaps.alignment_guides = false;
    h.run();
    lift(&mut h, low, 3385.0);
    let now = wall(&h, low).height;
    assert!(now != 3400.0 && (now - 3385.0).abs() < 20.0, "{now}");
}

#[test]
fn a_point_drawn_in_3d_lines_up_with_what_is_near() {
    let (mut h, ..) = walls();
    shortcut(&mut h, "WA");
    // Beside the high wall's start, 4000, and off every line; then along.
    for p in [[4012.0, -1700.0, 0.0], [6200.0, -1690.0, 0.0]] {
        let at = h.state().screen3(p);
        h.hover_at(at);
        h.run();
        click_at(&mut h, at);
    }
    key(&mut h, Key::Escape);
    let m = &h.state().session.model;
    let made = m.elements.iter().filter_map(|(_, e)| if let Element::Wall(w) = e { Some(w) } else { None }).next_back().unwrap();
    assert!(made.start.1 < -1000.0, "{made:?} {}", h.state().status.text);
    assert!([4000.0, 3900.0, 4100.0].iter().any(|x| (made.start.0 - x).abs() < 1e-3), "{made:?}");
}
