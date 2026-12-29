//! A small picture of a family's type, or of a column's or a run's: what the Type Selector shows beside its name. The type
//! stands alone in a scratch project of its own, seen as the 3D view first sees one, with nothing painted where it isn't.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Family;
use crate::graphics::Look;
use crate::model::{Material, Model, Types};
use crate::shared::{Identity, Shared};
use crate::texture::Picture;
use crate::view3d;

/// The most pixels a side a preview has.
pub const MAX_SIDE: u32 = 512;

/// What previews are drawn from, apart from the project: held by the thread that draws them while the project goes on changing.
#[derive(Clone)]
pub struct Library {
    types: Shared<Types>,
    materials: Shared<BTreeMap<String, Material>>,
    families: Shared<BTreeMap<String, Family>>,
    images: BTreeMap<String, Picture>,
}

/// Which types, materials and families previews were drawn of, holding none of them.
pub struct Stamp(Identity<Types>, Identity<BTreeMap<String, Material>>, Identity<BTreeMap<String, Family>>);

impl Stamp {
    pub fn of(m: &Model) -> Stamp {
        Stamp(m.types.identity(), m.materials.identity(), m.families.identity())
    }

    /// Whether `m` still has them as they were.
    pub fn holds(&self, m: &Model) -> bool {
        self.0.is_of(&m.types) && self.1.is_of(&m.materials) && self.2.is_of(&m.families)
    }
}

/// A picture `side` pixels a side: red, green, blue and alpha, not premultiplied, clear where nothing is drawn.
pub struct Preview {
    pub side: u32,
    pub rgba: Vec<u8>,
}

/// Whether [`Library::draw`] draws the types of `category`, whatever family they are of.
pub fn has(category: &str) -> bool {
    matches!(category, "component" | "door" | "window") || stands(category, "").is_some()
}

/// The command that stands type `ty` of a category that has no family where a picture shows its section and its run.
fn stands(category: &str, ty: &str) -> Option<(&'static str, Value)> {
    let run = json!({"points": [[0, 0], [900, 0]], "type": ty});
    Some(match category {
        "column" => ("column", json!({"at": [0, 0], "type": ty, "height": 900})),
        "structuralcolumn" => ("structural_column", json!({"at": [0, 0], "type": ty, "height": 900})),
        "beam" => ("beam", run),
        "pipe" => ("pipe", run),
        "duct" => ("duct", run),
        "conduit" => ("conduit", run),
        "cabletray" => ("cable_tray", run),
        _ => return None,
    })
}

impl Library {
    pub fn of(m: &Model) -> Library {
        Library { types: m.types.clone(), materials: m.materials.clone(), families: m.families.clone(), images: m.images.clone() }
    }

    /// The commands that stand a door or a window of the project's own type `ty`: in a wall, or one of a curtain wall's glass doors in
    /// a curtain wall of one panel.
    fn opening(&self, category: &str, ty: &str) -> Option<Vec<(&'static str, Value)>> {
        let (command, t) = match category {
            "door" => ("door", self.types.door.get(ty)?),
            _ => ("window", self.types.window.get(ty)?),
        };
        let glass = command == "door" && t.operation.is_some() && !t.operation.is_some_and(crate::model::Operation::industrial);
        let (long, tall) = if glass { (t.width, t.height) } else { (t.width * 2.0 + 1000.0, t.sill.max(0.0) + t.height + 900.0) };
        let mut wall = json!({"points": [[0, 0], [long, 0]], "height": tall});
        let mut steps = Vec::new();
        if glass {
            let curtain = json!({"columns": {"segments": [t.width]}, "rows": {"segments": [t.height]}, "mullion": null});
            steps.push(("type", json!({"category": "wall", "name": "Preview Glass", "curtain": curtain})));
            wall["type"] = json!("Preview Glass");
        }
        steps.push(("wall", wall));
        steps.push((command, json!({"at": [long / 2.0, 0], "type": ty})));
        Some(steps)
    }

    /// Type `ty` of `category`, of `family` where it is one's, `side` pixels a side; none where it has no preview.
    pub fn draw(&self, category: &str, family: Option<&str>, ty: &str, side: u32) -> Option<Preview> {
        let side = side.clamp(16, MAX_SIDE);
        let mut s = match family {
            Some(name) => {
                let base = Model { materials: self.materials.clone(), images: self.images.clone(), ..Model::new("Previews") };
                let alone = self.families.get(name)?.clone();
                if alone.is_annotation() {
                    return None;
                }
                crate::commands::family_stage(&base, name, &alone, ty, crate::family::DEFAULT_WALL, false).ok()?
            }
            None => {
                let steps = match category {
                    "door" | "window" => self.opening(category, ty)?,
                    _ => vec![stands(category, ty)?],
                };
                let mut s = Session::new();
                {
                    let m = s.model_mut();
                    (m.types, m.materials, m.families, m.images) =
                        (self.types.clone(), self.materials.clone(), self.families.clone(), self.images.clone());
                }
                for (command, p) in &steps {
                    s.execute(command, p).ok()?;
                }
                s
            }
        };
        // The wall a door or a window stands in, and what isn't the model's, stay out of the picture.
        s.execute("graphics", &json!({"view": "{3D}", "hide": ["walls", "levels", "grids"]})).ok()?;
        let m = &s.model;
        let look = Look::of_3d(m);
        let scene = view3d::Scene::new(m);
        // Drawn at four times the size and brought down, so its edges are smooth however small it is shown, and a rod too thin for a
        // pixel is still seen.
        let big = side * 4;
        let camera = scene.fit_close(view3d::AZIMUTH, view3d::ELEVATION, big, &look);
        let mut image = scene.render_in(&camera, &[], &look);
        for i in (0..image.rgba.len() / 4).filter(|i| image.empty_at(*i)).collect::<Vec<_>>() {
            if let Some(alpha) = image.rgba.get_mut(i * 4 + 3) {
                *alpha = 0;
            }
        }
        Some(Preview { side, rgba: halved(&halved(&image.rgba, side as usize * 2)?, side as usize)? })
    }
}

/// A picture twice `side` a side, each four of its pixels one, their colours weighed by how much of each there is.
fn halved(rgba: &[u8], side: usize) -> Option<Vec<u8>> {
    let row = side * 2 * 4;
    if rgba.len() != row * side * 2 {
        return None;
    }
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0u32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = (y * 2 + dy) * row + (x * 2 + dx) * 4;
                let px = rgba.get(at..at + 4)?;
                let a = u32::from(px[3]);
                for (s, c) in sum.iter_mut().zip([u32::from(px[0]) * a, u32::from(px[1]) * a, u32::from(px[2]) * a, a]) {
                    *s += c;
                }
            }
            let a = sum[3];
            let colour = |c: u32| c.checked_div(a).unwrap_or(0).min(255) as u8;
            out.extend([colour(sum[0]), colour(sum[1]), colour(sum[2]), (a / 4) as u8]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(p: &Preview) -> f64 {
        p.rgba.chunks(4).filter(|c| c[3] > 0).count() as f64 / f64::from(p.side * p.side)
    }

    #[test]
    fn a_family_and_a_section_are_pictured_alone_on_nothing() {
        let s = Session::default();
        let m = &s.model;
        let library = Library::of(m);
        let (mut families, mut seen) = (0, std::collections::BTreeSet::new());
        for (name, f) in m.families.iter().filter(|(_, f)| !f.is_annotation()) {
            // One of each category is enough of what a project starts with.
            if !seen.insert(format!("{:?}", f.category)) {
                continue;
            }
            let category = match f.category {
                crate::family::Category::Door => "door",
                crate::family::Category::Window => "window",
                _ => "component",
            };
            let Some(ty) = f.types.keys().next() else { continue };
            let p = library.draw(category, Some(name), ty, 64).unwrap_or_else(|| panic!("{name}: {ty}"));
            assert_eq!(p.rgba.len(), 64 * 64 * 4);
            assert!((0.01..0.95).contains(&covered(&p)), "{name} covers {}", covered(&p));
            families += 1;
        }
        assert!(families >= 2, "a project starts with families");
        for category in ["column", "structuralcolumn", "beam", "pipe", "duct", "conduit", "cabletray"] {
            assert!(has(category));
            for ty in m.type_names(category).into_iter().take(2) {
                let p = library.draw(category, None, ty, 64).unwrap_or_else(|| panic!("{category}: {ty}"));
                assert!((0.01..0.95).contains(&covered(&p)), "{category} {ty} covers {}", covered(&p));
            }
        }
        // The project's own doors and windows, a curtain wall's glass doors among them.
        let mut s = Session::default();
        let glass =
            json!({"category": "wall", "name": "Glass", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [2400]}}});
        s.execute("type", &glass).unwrap();
        s.execute("wall", &json!({"points": [[0, 9000], [4000, 9000]], "type": "Glass", "height": 2400})).unwrap();
        s.execute("door", &json!({"at": [1000, 9000]})).unwrap();
        let library = Library::of(&s.model);
        for (category, types) in
            [("door", s.model.types.door.keys().collect::<Vec<_>>()), ("window", s.model.types.window.keys().collect())]
        {
            for ty in types {
                let p = library.draw(category, None, ty, 64).unwrap_or_else(|| panic!("{category}: {ty}"));
                assert!((0.01..0.95).contains(&covered(&p)), "{category} {ty} covers {}", covered(&p));
            }
        }
        assert!(library.draw("room", None, "", 64).is_none() && !has("room"));
        assert!(library.draw("component", Some("no such"), "x", 64).is_none());
    }

    #[test]
    fn a_stamp_holds_until_what_previews_are_drawn_of_changes() {
        let mut s = Session::default();
        let stamp = Stamp::of(&s.model);
        s.execute("wall", &json!({"points": [[0, 0], [4000, 0]]})).unwrap();
        assert!(stamp.holds(&s.model), "a wall is no type");
        s.execute("type", &json!({"category": "column", "name": "Slim", "width": 200, "depth": 200})).unwrap();
        assert!(!stamp.holds(&s.model));
    }
}
