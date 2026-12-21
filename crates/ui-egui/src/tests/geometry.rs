//! Wall Opening, Convert to Morph, Push/Pull and Cut Geometry from the ribbon, driven as a user drives them.

use super::*;

fn of(h: &Harness<BimApp>, f: impl Fn(&Element) -> bool) -> Vec<Id> {
    h.state().session.model.elements.iter().filter(|(_, e)| f(e)).map(|(id, _)| *id).collect()
}

#[test]
fn wall_opening_places_a_hole_in_the_wall_clicked() {
    let mut h = app(BOX);
    press(&mut h, "Wall Opening");
    assert_eq!(h.state().tool, Tool::Window, "it is the Window tool, placing the Wall Opening family");
    click(&mut h, P2(4000.0, 0.0));
    let made = of(&h, |e| matches!(e, Element::Window(o) if o.family.as_deref() == Some("Wall Opening")));
    assert_eq!(made.len(), 1, "a wall opening in the south wall");
    // Again: the same family and type, the tool still on.
    click(&mut h, P2(2000.0, 0.0));
    assert_eq!(of(&h, |e| matches!(e, Element::Window(_))).len(), 2);
}

#[test]
fn a_wall_selected_becomes_a_morph_and_two_selected_cut_one_another() {
    let mut h = app(BOX);
    // Convert to Morph on the south wall, clicked: a component of a family of its own, selected.
    click(&mut h, P2(4000.0, 0.0));
    let south = h.state().selection.clone();
    assert_eq!(south.len(), 1);
    topmost(&mut h, "Modify");
    // The window a test draws is narrow: the Geometry panel is folded into its list, as on a small screen.
    let geometry = |h: &mut Harness<BimApp>| {
        if h.query_by_label("Geometry ▾").is_some() {
            press(h, "Geometry ▾");
        }
    };
    geometry(&mut h);
    press(&mut h, "Convert to Morph");
    let morphs = of(&h, |e| matches!(e, Element::Component(c) if c.family.starts_with("Morph")));
    assert_eq!(morphs.len(), 1);
    assert_eq!(h.state().selection, morphs, "the morph is selected");
    assert!(h.state().session.model.elements.get(south[0]).is_none());
    // Another wall cut by the morph: the model holds the cut; Uncut takes it back.
    let walls = of(&h, |e| matches!(e, Element::Wall(_)));
    h.state_mut().selection = vec![walls[0], morphs[0]];
    h.run();
    geometry(&mut h);
    press(&mut h, "Cut Geometry");
    assert_eq!(h.state().session.model.cuts.len(), 1, "{:?}", h.state().status);
    geometry(&mut h);
    press(&mut h, "Uncut Geometry");
    assert!(h.state().session.model.cuts.is_empty(), "{:?}", h.state().status);
    // Push/Pull is a tool of the 3D view, its distance on the Options Bar.
    geometry(&mut h);
    press(&mut h, "Push/Pull");
    assert_eq!(h.state().tool, Tool::PushPull);
    assert!(!h.state().push_free);
    // Move Face: the same tool, the face moved by X, Y and Z; a column's top moved across slants it.
    // The Geometry list is still open from Push/Pull.
    if h.query_all_by_label("Move Face").next().is_none() {
        geometry(&mut h);
    }
    press(&mut h, "Move Face");
    assert!(h.state().tool == Tool::PushPull && h.state().push_free);
    let col = h.state_mut().run("column", json!({"at": [2000, 3000], "height": 3000})).unwrap()["id"].as_u64().unwrap();
    let morph = h.state_mut().run("morph", json!({"ids": [col]})).unwrap()["morphs"][0].as_u64().unwrap();
    h.state_mut().push_move = ["600".into(), "".into(), "0".into()];
    let top = h.state().session.model.elements.get(morph).map(|_| [2000.0, 3000.0, 3000.0]);
    h.state_mut().push_3d(morph, top);
    assert!(!h.state().status.error, "{:?}", h.state().status);
    // In the morph's own family: its top's corners lie 600 east of its foot's.
    let m = &h.state().session.model;
    let Some(Element::Component(c)) = m.elements.get(morph) else { panic!("the morph is a component") };
    let corners: Vec<[f64; 3]> = m.families[&c.family].forms.iter().flat_map(|f| f.mesh.iter().flatten().copied()).collect();
    let (low, high) = corners.iter().fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
    let east = |z: f64| corners.iter().filter(|p| (p[2] - z).abs() < 1.0).map(|p| p[0]).fold(f64::MIN, f64::max);
    assert!((east(high) - east(low) - 600.0).abs() < 1.0, "the top moved 600 east: {} {}", east(high), east(low));
}
