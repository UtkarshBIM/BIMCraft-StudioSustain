//! What a view hides and paints of linked models: a whole link, all of them, a category or one element of one.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::graphics::Look;
use crate::ids::Id;
use crate::model::Element;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A project with a wall of its own and the same file (a box of walls and a floor) linked twice: the links.
fn linked(name: &str) -> (Session, [Id; 2]) {
    let mut other = Session::new();
    run(&mut other, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    run(&mut other, "floor", json!({"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]}));
    let path = std::env::temp_dir().join(format!("bimcraft-link-view-{name}-{}.bimc", std::process::id()));
    run(&mut other, "save", json!({"path": path}));
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[-5000, 0], [-5000, 5000]]}));
    let a = run(&mut s, "link", json!({"path": path, "name": "Structure"}))["id"].as_u64().unwrap();
    let b = run(&mut s, "link", json!({"path": path, "name": "Services", "at": [20000, 0]}))["id"].as_u64().unwrap();
    let _ = std::fs::remove_file(&path);
    (s, [a, b])
}

/// How many walls and floors of `link` view `view` shows.
fn shown(s: &Session, view: Option<Id>, link: Id) -> [usize; 2] {
    let m = s.seen();
    let look = view.map_or_else(|| Look::of_3d(&m), |v| Look::of(&m, v));
    let of = |want: fn(&Element) -> bool| {
        m.origins.iter().filter(|(id, (l, _))| *l == link && look.shows(**id) && m.elements.get(**id).is_some_and(want)).count()
    };
    [of(|e| matches!(e, Element::Wall(_))), of(|e| matches!(e, Element::Floor(_)))]
}

fn level(s: &Session) -> Id {
    s.model.levels()[0].0
}

#[test]
fn a_link_is_hidden_in_one_view_and_shown_again() {
    let (mut s, [a, b]) = linked("hide");
    let plan = level(&s);
    run(&mut s, "graphics", json!({"view": plan, "hide_elements": [a]}));
    assert_eq!((shown(&s, Some(plan), a), shown(&s, Some(plan), b)), ([0, 0], [4, 1]));
    assert_eq!(shown(&s, None, a), [4, 1], "the 3D view shows it still");
    let own = s.seen().elements.iter().filter(|(id, e)| !crate::link::is_linked(**id) && matches!(e, Element::Wall(_))).count();
    assert_eq!(own, 1);
    run(&mut s, "graphics", json!({"view": plan, "show_elements": [a]}));
    assert_eq!(shown(&s, Some(plan), a), [4, 1]);
    run(&mut s, "undo", json!({}));
    assert_eq!(shown(&s, Some(plan), a), [0, 0]);
}

#[test]
fn every_link_goes_with_their_category() {
    let (mut s, [a, b]) = linked("all");
    run(&mut s, "graphics", json!({"view": "{3D}", "hide": ["links"]}));
    assert_eq!((shown(&s, None, a), shown(&s, None, b)), ([0, 0], [0, 0]));
    // A link added since is hidden with them.
    run(&mut s, "copy", json!({"ids": [a], "by": [0, 30000]}));
    let c = *s.model.rare("link").last().unwrap();
    assert_eq!(shown(&s, None, c), [0, 0]);
    run(&mut s, "graphics", json!({"view": "{3D}", "show": ["links"]}));
    assert_eq!((shown(&s, None, a), shown(&s, None, c)), ([4, 1], [4, 1]));
}

#[test]
fn a_category_or_one_element_of_one_link_is_hidden() {
    let (mut s, [a, b]) = linked("part");
    let plan = level(&s);
    run(&mut s, "graphics", json!({"view": plan, "links": {"Structure": {"hide": ["walls"]}}}));
    assert_eq!((shown(&s, Some(plan), a), shown(&s, Some(plan), b)), ([0, 1], [4, 1]));
    let (link, wall) = {
        let m = s.seen();
        m.origins.iter().find(|(id, (l, _))| *l == b && matches!(m.elements.get(**id), Some(Element::Wall(_)))).map(|(_, o)| *o).unwrap()
    };
    run(&mut s, "graphics", json!({"view": plan, "links": {link.to_string(): {"hide": [wall.to_string()]}}}));
    assert_eq!(shown(&s, Some(plan), b), [3, 1], "one of the walls of that link alone");
    let r = run(&mut s, "graphics", json!({"view": plan}));
    assert_eq!(r["links"].as_object().unwrap().len(), 2, "{r}");
    run(&mut s, "graphics", json!({"view": plan, "links": {"Structure": null, "Services": null}}));
    assert_eq!((shown(&s, Some(plan), a), shown(&s, Some(plan), b)), ([4, 1], [4, 1]));
}

#[test]
fn a_link_takes_a_colour_a_transparency_and_full_ink() {
    let (mut s, [a, b]) = linked("paint");
    run(
        &mut s,
        "graphics",
        json!({"view": "{3D}", "links": {"Structure": {"halftone": false, "transparency": 40, "projection": {"fill": "#FF0000"},
                "categories": {"floor": {"projection": {"fill": "#00FF00"}}}}}}),
    );
    let m = s.seen();
    let look = Look::of_3d(&m);
    let one = |link: Id, want: fn(&Element) -> bool| {
        *m.origins.iter().find(|(id, (l, _))| *l == link && m.elements.get(**id).is_some_and(want)).unwrap().0
    };
    let (wall, floor, other) =
        (one(a, |e| matches!(e, Element::Wall(_))), one(a, |e| matches!(e, Element::Floor(_))), one(b, |e| matches!(e, Element::Wall(_))));
    let grey = crate::render::Rgb(100, 100, 100);
    assert_eq!(look.surface(wall, grey), crate::render::Rgb(255, 0, 0));
    assert_eq!(look.surface(floor, grey), crate::render::Rgb(0, 255, 0), "its category's goes over the link's");
    assert_eq!((look.transparency(wall), look.transparency(other)), (40, 0));
    assert_eq!((look.halftone(wall), look.halftone(other)), (false, true));
}

#[test]
fn what_a_view_says_of_links_is_saved_and_goes_with_the_link() {
    let (mut s, [a, _]) = linked("save");
    let plan = level(&s);
    run(&mut s, "graphics", json!({"view": plan, "hide_elements": [a], "links": {a.to_string(): {"hide": ["floors"], "halftone": false}}}));
    let text = s.model.to_json().unwrap();
    let back = crate::model::Model::read(&text).unwrap().0;
    let (was, now) = (crate::graphics::graphics_of(&s.model, plan).unwrap(), crate::graphics::graphics_of(&back, plan).unwrap());
    assert_eq!((was.links.len(), was), (1, now));
    run(&mut s, "delete", json!({"ids": [a]}));
    let g = crate::graphics::graphics_of(&s.model, plan).unwrap();
    assert!(g.links.is_empty() && g.elements.is_empty());
}

#[test]
fn what_isnt_in_a_link_is_refused() {
    let (mut s, [a, _]) = linked("bad");
    let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
    let before = Arc::clone(&s.model);
    for (links, why) in [
        (json!({"Nope": {"hidden": true}}), "isn't a link"),
        (json!({wall.to_string(): {"hidden": true}}), "isn't a link"),
        (json!({a.to_string(): {"hide": ["nonsense"]}}), "isn't a category"),
        (json!({a.to_string(): {"hide": ["00000000-0000-4000-8000-000000000001"]}}), "has no element"),
        (json!({a.to_string(): {"hide": ["links"]}}), "isn't a category"),
        (json!({a.to_string(): {"transparency": 900}}), ""),
        (json!({a.to_string(): {"colour": 5}}), "there's no `colour`"),
        (json!({a.to_string(): 5}), "is an object"),
    ] {
        let e = s.execute("graphics", &json!({"links": links})).unwrap_err();
        assert!(e.contains(why), "{links}: {e}");
    }
    assert!(s.model.diff(&before).0.is_empty());
}
