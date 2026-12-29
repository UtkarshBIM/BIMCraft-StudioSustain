//! What stands still stands still: a dialog, a palette or a drop-down left alone is the same size, in the same place, in every
//! frame, however many go by. One that measured itself last frame to size itself this one crept or flickered.

use super::*;

use egui_kittest::kittest::{NodeT, Queryable};

/// The rectangle of every layer shown (dialogs, lists, tips) and of the controls labelled, over `n` frames.
fn watch(h: &mut Harness<BimApp>, n: usize) -> Vec<Vec<(String, egui::Rect)>> {
    (0..n)
        .map(|_| {
            h.step();
            let ctx = h.ctx.clone();
            let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
            let mut all: Vec<(String, egui::Rect)> =
                layers.iter().filter_map(|l| ctx.memory(|m| m.area_rect(l.id)).map(|r| (format!("{:?}", l.id), r))).collect();
            all.extend(h.root().children_recursive().filter_map(|n| {
                let a = n.accesskit_node();
                let name = a.label().or_else(|| a.value())?;
                Some((format!("{:?} {name}", a.role()), n.rect()))
            }));
            all
        })
        .collect()
}

/// Fails where anything `watch` saw moved or changed its size once two frames had gone by.
fn steady(h: &mut Harness<BimApp>, what: &str) {
    let seen = watch(h, 14);
    for (i, w) in seen.windows(2).enumerate().skip(3) {
        for ((name, a), (_, b)) in w[0].iter().zip(&w[1]) {
            assert!(
                (a.min - b.min).length() < 0.6 && (a.max - b.max).length() < 0.6,
                "{what}: {name} went from {a:?} to {b:?} at frame {i}"
            );
        }
        assert_eq!(w[0].len(), w[1].len(), "{what}: something came or went at frame {i}");
    }
}

const GRIDS: &str = "grid {\"start\": [0, -1000], \"end\": [0, 9000]}\ngrid {\"start\": [6000, -1000], \"end\": [6000, 9000]}\n\
                     grid {\"start\": [-1000, 0], \"end\": [9000, 0]}\ngrid {\"start\": [-1000, 6000], \"end\": [9000, 6000]}";

#[test]
fn the_windows_of_columns_and_beams_on_grids_stand_still() {
    for command in ["columns_at_grids", "beams_on_grids"] {
        for (w, height) in [(1280.0, 800.0), (1000.0, 640.0)] {
            let mut h = app(GRIDS);
            h.set_size(vec2(w, height));
            h.run();
            h.state_mut().start_modelling(command);
            steady(&mut h, command);
            let combos: Vec<Pos2> = h
                .get_all_by_role(Role::ComboBox)
                .filter(|n| n.rect().center().distance(pos2(w / 2.0, height / 2.0)) < 200.0)
                .map(|n| n.rect().center())
                .collect();
            assert!(!combos.is_empty(), "{command}");
            for at in combos {
                click_at(&mut h, at);
                steady(&mut h, &format!("{command}: its list open"));
                key(&mut h, Key::Escape);
            }
        }
    }
}

#[test]
fn the_type_selectors_list_stands_still_for_a_column_and_a_beam() {
    let script = format!(
        "{GRIDS}\nstructural_column {{\"at\": [0, 0]}}\nbeam {{\"points\": [[0, 0], [6000, 0]]}}\nwall {{\"points\": [[0, 9000], [6000, 9000]]}}"
    );
    for category in ["structuralcolumn", "beam", "wall"] {
        for height in [800.0, 560.0] {
            let mut h = app(&script);
            h.set_size(vec2(1280.0, height));
            h.run();
            h.state_mut().selection = ids(&h, category);
            h.run();
            steady(&mut h, category);
            h.get_by_label("Type Selector").click();
            h.step();
            steady(&mut h, &format!("{category}: the list open"));
        }
    }
}

/// A cursor on its way across the view crosses many alignment guides: each was a line that flashed up and was gone.
#[test]
fn a_guide_the_cursor_only_crosses_is_not_drawn_and_one_it_rests_on_is() {
    let ctx = egui::Context::default();
    let since = std::cell::Cell::new(None);
    let shown = std::cell::Cell::new(0.0);
    let at = |time: f64, on: Option<u32>| {
        let mut out = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| {
            shown.set(crate::canvas::shown_after_rest(ui.ctx(), &since, on, |was| Some(*was) == on));
        });
        out.textures_delta.clear();
        shown.get()
    };
    // Crossed: three frames on it, and off again; then another.
    for (time, on) in [(1.0, Some(1)), (1.016, Some(1)), (1.033, Some(1)), (1.05, None), (1.066, Some(2)), (1.083, Some(2))] {
        assert_eq!(at(time, on), 0.0, "{time}");
    }
    // Rested on.
    assert!((0.1..0.9).contains(&at(1.2, Some(2))), "fading in: {}", shown.get());
    assert_eq!(at(1.4, Some(2)), 1.0);
    // Left, and come to again: from the start.
    at(1.5, None);
    assert_eq!(at(1.6, Some(2)), 0.0);
}
