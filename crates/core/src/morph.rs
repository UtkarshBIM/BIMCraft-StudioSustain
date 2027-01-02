//! Morphs, as Archicad's: an element made a free shape of its own, a generic family of the triangles the 3D view drew it with,
//! one family for each morph so that editing its shape (`morph_push`, or the Family Editor) changes that one alone. Its forms
//! are meshes, one for each colour it was drawn in, each of a material of that colour. What made the element (a wall's type,
//! a floor's sketch, its parameters) is gone with it: a morph is only its shape.
//!
//! Cut Geometry's cuts live beside it ([`crate::model::Model::cuts`]); the 3D scene takes the cutter's solids out of what it
//! cuts (`view3d::solids_in_with`), so a morph, a wall, a floor or a component may cut or be cut.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::family::{Category, Family, Form, MAX_FORMS, MAX_TRIANGLES};
use crate::model::{Id, Model};
use crate::render::Rgb;
use crate::view3d::P3;

/// The type every morph's family has.
pub const TYPE: &str = "Morph";

/// The name of a family a morph's shape is kept in: `Morph 1`, `Morph 2`, … the first the project has none of.
pub fn next_name(m: &Model) -> String {
    (1..).map(|n| format!("Morph {n}")).find(|n| !m.families.contains_key(n)).unwrap_or_else(|| "Morph".to_string())
}

/// What element `ids` draw in 3D, each triangle with its colour.
pub fn triangles(m: &Model, ids: &[Id]) -> Vec<([P3; 3], Rgb)> {
    ids.iter().flat_map(|id| crate::view3d::element_triangles(m, *id)).collect()
}

/// The family of these triangles about `origin` (their box's least corner: the family stands on its base), its forms by
/// colour, named by `material` for each colour; or why there is none.
pub fn family(tris: &[([P3; 3], Rgb)], origin: P3, material: &dyn Fn(Rgb) -> String) -> Result<Family, String> {
    let mut by: BTreeMap<String, Vec<[P3; 3]>> = BTreeMap::new();
    let local = |p: P3| [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]].map(|v| (v * 1e3).round() / 1e3 + 0.0);
    for (t, color) in tris {
        if !t.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        by.entry(material(*color)).or_default().push(t.map(local));
    }
    let mut forms = Vec::new();
    for (material, mesh) in by {
        for part in mesh.chunks(MAX_TRIANGLES) {
            forms.push(Form { mesh: Arc::new(part.to_vec()), material: material.clone(), ..Form::default() });
        }
    }
    if forms.is_empty() {
        return Err("it draws nothing in 3D to make a morph of".to_string());
    }
    if forms.len() > MAX_FORMS {
        return Err(format!("its shape has more than {MAX_FORMS} parts"));
    }
    let mut f = Family { category: Category::Generic, forms, ..Family::default() };
    f.types.insert(TYPE.to_string(), BTreeMap::new());
    Ok(f)
}

/// A material for each colour `tris` are drawn in: the project's of that colour, else one to make for it (its name and colour).
#[allow(clippy::type_complexity)]
pub(crate) fn colours(m: &Model, tris: &[([P3; 3], Rgb)]) -> (BTreeMap<[u8; 3], String>, Vec<(String, [u8; 3])>) {
    let mut colours: BTreeMap<[u8; 3], String> = BTreeMap::new();
    let mut made = Vec::new();
    for (_, rgb) in tris {
        let key = [rgb.0, rgb.1, rgb.2];
        if colours.contains_key(&key) {
            continue;
        }
        let name = match m.materials.iter().find(|(_, x)| x.color == key) {
            Some((n, _)) => n.clone(),
            None => {
                let n = format!("Morph {:02X}{:02X}{:02X}", key[0], key[1], key[2]);
                made.push((n.clone(), key));
                n
            }
        };
        colours.insert(key, name);
    }
    (colours, made)
}

/// The box's least corner of these triangles.
pub fn least(tris: &[([P3; 3], Rgb)]) -> P3 {
    let mut lo = [f64::INFINITY; 3];
    for (t, _) in tris {
        for p in t {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
            }
        }
    }
    lo
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// A triangle's unit normal (by its winding), none for one with no area.
fn normal(t: &[P3; 3]) -> Option<P3> {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = dot(n, n).sqrt();
    (l > 1e-12).then(|| n.map(|v| v / l))
}

/// How far `p` is from triangle `t`, mm.
fn distance(p: P3, t: &[P3; 3]) -> f64 {
    let Some(n) = normal(t) else { return f64::INFINITY };
    let d = dot(sub(p, t[0]), n);
    let q = [p[0] - d * n[0], p[1] - d * n[1], p[2] - d * n[2]];
    // Inside each edge, the plane's distance; else the nearest edge's.
    let inside = (0..3).all(|k| {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        dot(cross(sub(b, a), sub(q, a)), n) >= -1e-9
    });
    if inside {
        return d.abs();
    }
    (0..3)
        .map(|k| {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let ab = sub(b, a);
            let s = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-18)).clamp(0.0, 1.0);
            let c = [a[0] + s * ab[0], a[1] + s * ab[1], a[2] + s * ab[2]];
            dot(sub(p, c), sub(p, c)).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}

/// The most a picked point may be from the face it picks, mm.
pub const REACH: f64 = 50.0;

/// The flat face of `forms` at `at` (in the family's axes) pushed `by` mm along its outward normal (negative: pulled in), as
/// Archicad's push/pull: every corner on that face's plane, of the triangles that lie in it joined to the one picked, moves,
/// and the triangles round it stretch to follow. The face moved, its normal and how many corners moved; or why not.
pub fn push(forms: &mut [Form], at: P3, by: f64) -> Result<(P3, usize), String> {
    if !by.is_finite() || by == 0.0 || by.abs() > crate::model::MAX_COORD {
        return Err(format!("`by` is how far to push the face, mm, not 0 and up to {}, not {by}", crate::model::MAX_COORD));
    }
    move_face(forms, at, |n| n.map(|v| v * by))
}

/// Archicad's offset of a morph's face in any direction: the face at `at` (as [`push`] finds it) moved by `by`, in the
/// family's own axes, and the faces round it stretched to follow. A column's top moved across makes it slanted.
pub fn shift(forms: &mut [Form], at: P3, by: P3) -> Result<(P3, usize), String> {
    let most = crate::model::MAX_COORD;
    if by.iter().any(|v| !v.is_finite() || v.abs() > most) || by.iter().all(|v| *v == 0.0) {
        return Err(format!("`move` is how far to move the face, [x, y, z] in mm, not all 0 and each up to {most}"));
    }
    move_face(forms, at, |_| by)
}

/// The face nearest `at` moved by what `shift` makes of its normal.
fn move_face(forms: &mut [Form], at: P3, shift: impl Fn(P3) -> P3) -> Result<(P3, usize), String> {
    // The triangle nearest the point picked.
    let mut best: Option<(f64, usize, usize)> = None;
    for (f, form) in forms.iter().enumerate() {
        for (k, t) in form.mesh.iter().enumerate() {
            let d = distance(at, t);
            if d <= REACH && best.is_none_or(|(b, _, _)| d < b) {
                best = Some((d, f, k));
            }
        }
    }
    let Some((_, f, k)) = best else { return Err(format!("no face of it lies within {REACH} mm of the point picked")) };
    let picked = forms.get(f).and_then(|x| x.mesh.get(k)).copied().ok_or("the face picked is gone")?;
    let n = normal(&picked).ok_or("the face picked has no area")?;
    let plane = dot(picked[0], n);
    let key = |p: P3| p.map(|v| (v * 100.0).round() as i64);
    let on = |p: P3| (dot(p, n) - plane).abs() < 0.01;
    // The face: triangles in the plane, facing the same way, joined corner to corner to the one picked.
    let mut face: std::collections::HashSet<[i64; 3]> = picked.iter().map(|p| key(*p)).collect();
    let coplanar: Vec<[P3; 3]> = forms
        .iter()
        .flat_map(|x| x.mesh.iter())
        .filter(|t| t.iter().all(|p| on(*p)) && normal(t).is_some_and(|m| dot(m, n) > 0.999))
        .copied()
        .collect();
    loop {
        let before = face.len();
        for t in &coplanar {
            if t.iter().any(|p| face.contains(&key(*p))) {
                face.extend(t.iter().map(|p| key(*p)));
            }
        }
        if face.len() == before {
            break;
        }
    }
    let shift = shift(n);
    let mut moved = 0;
    for form in forms.iter_mut() {
        let mesh: Vec<[P3; 3]> = form
            .mesh
            .iter()
            .map(|t| {
                t.map(|p| {
                    if on(p) && face.contains(&key(p)) {
                        moved += 1;
                        [p[0] + shift[0], p[1] + shift[1], p[2] + shift[2]].map(|v| (v * 1e3).round() / 1e3 + 0.0)
                    } else {
                        p
                    }
                })
            })
            .collect();
        form.mesh = Arc::new(mesh);
    }
    // Pulled through itself, a face leaves triangles with no area: they go.
    for form in forms.iter_mut() {
        if form.mesh.iter().any(|t| normal(t).is_none()) {
            form.mesh = Arc::new(form.mesh.iter().filter(|t| normal(t).is_some()).copied().collect());
        }
    }
    Ok((n, moved))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_boxs_top_moved_across_slants_it_and_its_foot_stays() {
        let mut forms = vec![Form { mesh: Arc::new(cube()), ..Form::default() }];
        let (n, moved) = shift(&mut forms, [500.0, 500.0, 1000.0], [400.0, 0.0, 0.0]).unwrap();
        assert_eq!(n, [0.0, 0.0, 1.0]);
        assert!(moved > 0);
        let corners: Vec<P3> = forms[0].mesh.iter().flatten().copied().collect();
        let top = |x: f64| corners.iter().any(|p| p[2] == 1000.0 && p[0] == x);
        assert!(top(400.0) && top(1400.0) && !top(0.0), "the top moved 400 across");
        assert!(corners.iter().any(|p| p[2] == 0.0 && p[0] == 0.0), "the foot stayed");
        assert_eq!(forms[0].mesh.len(), 12, "the sides lean: no triangle lost");
        assert!(shift(&mut forms, [500.0, 500.0, 1000.0], [0.0; 3]).is_err());
        assert!(shift(&mut forms, [500.0, 500.0, 1000.0], [f64::NAN, 0.0, 0.0]).is_err());
    }

    /// A box 1000 by 1000 by 1000 of twelve triangles, wound outward.
    fn cube() -> Vec<[P3; 3]> {
        let c = |x: f64, y: f64, z: f64| [x * 1000.0, y * 1000.0, z * 1000.0];
        let quad = |a: P3, b: P3, c2: P3, d: P3| [[a, b, c2], [a, c2, d]];
        [
            quad(c(0., 0., 0.), c(0., 1., 0.), c(1., 1., 0.), c(1., 0., 0.)),
            quad(c(0., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(0., 1., 1.)),
            quad(c(0., 0., 0.), c(1., 0., 0.), c(1., 0., 1.), c(0., 0., 1.)),
            quad(c(1., 1., 0.), c(0., 1., 0.), c(0., 1., 1.), c(1., 1., 1.)),
            quad(c(0., 1., 0.), c(0., 0., 0.), c(0., 0., 1.), c(0., 1., 1.)),
            quad(c(1., 0., 0.), c(1., 1., 0.), c(1., 1., 1.), c(1., 0., 1.)),
        ]
        .concat()
    }

    #[test]
    fn pushing_a_box_s_top_up_makes_it_taller_and_its_sides_follow() {
        let mut forms = vec![Form { mesh: Arc::new(cube()), ..Form::default() }];
        let (n, moved) = push(&mut forms, [500.0, 400.0, 1000.0], 500.0).unwrap();
        assert_eq!(n, [0.0, 0.0, 1.0]);
        assert!(moved > 6, "the top's corners, and the sides' corners there");
        let top = forms[0].mesh.iter().flatten().map(|p| p[2]).fold(f64::MIN, f64::max);
        let bottom = forms[0].mesh.iter().flatten().map(|p| p[2]).fold(f64::MAX, f64::min);
        assert_eq!((bottom, top), (0.0, 1500.0));
        // Pulled back in past where it was, it is lower than it started.
        push(&mut forms, [500.0, 500.0, 1500.0], -1200.0).unwrap();
        let top = forms[0].mesh.iter().flatten().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert_eq!(top, 300.0);
        // A side pushed out widens it; a point far from it, or a push of nothing, is refused.
        push(&mut forms, [1000.0, 500.0, 100.0], 250.0).unwrap();
        assert_eq!(forms[0].mesh.iter().flatten().map(|p| p[0]).fold(f64::MIN, f64::max), 1250.0);
        assert!(push(&mut forms, [5000.0, 5000.0, 5000.0], 100.0).is_err());
        assert!(push(&mut forms, [500.0, 500.0, 0.0], 0.0).is_err());
        assert!(push(&mut forms, [500.0, 500.0, 0.0], f64::NAN).is_err());
    }

    #[test]
    fn a_family_of_triangles_stands_on_its_least_corner_one_form_a_colour() {
        let tris: Vec<([P3; 3], Rgb)> = cube()
            .into_iter()
            .enumerate()
            .map(|(k, t)| (t.map(|p| [p[0] + 5000.0, p[1] + 2000.0, p[2] + 3000.0]), if k < 2 { Rgb(255, 0, 0) } else { Rgb(9, 9, 9) }))
            .collect();
        let origin = least(&tris);
        assert_eq!(origin, [5000.0, 2000.0, 3000.0]);
        let f = family(&tris, origin, &|c| if c == Rgb(255, 0, 0) { "Red".into() } else { String::new() }).unwrap();
        assert_eq!(f.forms.len(), 2);
        assert_eq!(f.forms.iter().map(|x| x.mesh.len()).sum::<usize>(), 12);
        assert!(f.forms.iter().flat_map(|x| x.mesh.iter()).flatten().all(|p| p.iter().all(|v| (0.0..=1000.0).contains(v))));
        f.check(&|_| true).unwrap();
        assert!(family(&[], [0.0; 3], &|_| String::new()).is_err());
    }
}
