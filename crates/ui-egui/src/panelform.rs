//! A curtain panel type's form in its Type Properties: flat, a ready-made one with its sizes, or a family of the project's. What
//! the forms are and what they draw is the core's ([`bimcraft_core::curtain::PanelForm`]).

use bimcraft_core::curtain::PanelForm;
use bimcraft_core::family::Category;
use bimcraft_core::model::Model;
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use serde_json::{Map, Value, json};

use crate::lang::{t, tf};
use crate::typeprops::Table;

/// The forms as the drop-down names them, beside what the core calls them; then the project's families.
const FORMS: [(&str, &str); 5] = [
    ("flat", msg!("Flat")),
    ("perforated", msg!("Perforated")),
    ("folded", msg!("Folded")),
    ("pyramid", msg!("Pyramid")),
    ("louvred", msg!("Louvred")),
];

/// How a size is typed.
#[derive(Clone, Copy, PartialEq)]
enum Of {
    Length,
    /// A length that may be left empty: the same as another.
    Same,
    Degrees,
    /// A share, typed as a percentage.
    Percent,
    Yes,
}

/// What a form's rows are: the core's key, the label and how it is typed.
fn rows(form: &str) -> &'static [(&'static str, &'static str, Of)] {
    match form {
        "perforated" => &[
            ("hole", msg!("Hole Width"), Of::Length),
            ("length", msg!("Hole Height"), Of::Same),
            ("spacing", msg!("Hole Spacing"), Of::Length),
            ("rise", msg!("Row Spacing"), Of::Same),
            ("margin", msg!("Edge Margin"), Of::Length),
            ("square", msg!("Square Holes"), Of::Yes),
            ("staggered", msg!("Staggered Rows"), Of::Yes),
        ],
        "folded" => &[
            ("pitch", msg!("Fold Spacing"), Of::Length),
            ("flat", msg!("Flat Part of a Fold"), Of::Percent),
            ("sheet", msg!("Sheet Thickness"), Of::Length),
            ("upright", msg!("Folds Run Up"), Of::Yes),
        ],
        "pyramid" => &[("sheet", msg!("Sheet Thickness"), Of::Length)],
        "louvred" => &[
            ("spacing", msg!("Blade Spacing"), Of::Length),
            ("sheet", msg!("Blade Thickness"), Of::Length),
            ("angle", msg!("Blade Angle"), Of::Degrees),
            ("upright", msg!("Upright Blades"), Of::Yes),
        ],
        _ => &[],
    }
}

/// A panel type's form as the dialog has it.
pub(crate) struct FormDraft {
    /// What the drop-down shows.
    picked: String,
    /// The sizes as typed, and the yes-or-no ones, in [`rows`]' order.
    typed: Vec<(String, bool)>,
    /// How thick the type was typed while it was flat, to go back to.
    flat: Option<String>,
}

impl FormDraft {
    pub(crate) fn new(m: &Model, form: Option<&PanelForm>) -> FormDraft {
        let mut d = FormDraft { picked: String::new(), typed: Vec::new(), flat: None };
        d.show(m, form);
        d
    }

    fn show(&mut self, m: &Model, form: Option<&PanelForm>) {
        let name = form.map_or("flat", PanelForm::name);
        self.picked = match form {
            Some(PanelForm::Family { family, type_name }) => format!("{family}: {type_name}"),
            _ => FORMS.iter().find(|(k, _)| *k == name).map(|(_, l)| t(l).to_string()).unwrap_or_default(),
        };
        let v = form.and_then(|f| serde_json::to_value(f).ok()).unwrap_or_default();
        self.typed = rows(name)
            .iter()
            .map(|(key, _, of)| {
                let n = v[key].as_f64();
                let text = match of {
                    Of::Length | Of::Same => n.map(|n| m.field(n)).unwrap_or_default(),
                    Of::Degrees => n.map(|n| n.to_string()).unwrap_or_default(),
                    Of::Percent => n.map(|n| ((n * 1000.0).round() / 10.0).to_string()).unwrap_or_default(),
                    Of::Yes => String::new(),
                };
                (text, v[key].as_bool().unwrap_or(false))
            })
            .collect();
    }

    /// The form picked, as the core calls it.
    fn name(&self) -> &'static str {
        FORMS.iter().find(|(_, l)| t(l) == self.picked).map_or("family", |(k, _)| *k)
    }

    /// The families' types a panel may be: those with a shape in 3D, the generic ones (what the user models) before equipment.
    pub(crate) fn families(m: &Model) -> Vec<String> {
        let solid = m.families.iter().filter(|(_, f)| !f.category.is_annotation() && f.adaptive.is_none() && !f.forms.is_empty());
        let mut solid: Vec<_> = solid.collect();
        solid.sort_by_key(|(_, f)| f.category != Category::Generic);
        solid.into_iter().flat_map(|(n, f)| f.types.keys().map(move |k| format!("{n}: {k}"))).collect()
    }

    /// The family and type picked.
    fn family(&self, m: &Model) -> Option<PanelForm> {
        m.families.iter().find_map(|(n, f)| {
            let of = self.picked.strip_prefix(n.as_str())?.strip_prefix(": ")?;
            f.types.contains_key(of).then(|| PanelForm::Family { family: n.clone(), type_name: of.to_string() })
        })
    }

    /// Its rows; `thickness`, the type's as typed, follows a form newly picked.
    pub(crate) fn table(&mut self, tb: &mut Table, m: &Model, thickness: &mut String) {
        let before = self.picked.clone();
        let was_flat = self.name() == "flat";
        let mut options: Vec<String> = FORMS.iter().map(|(_, l)| t(l).to_string()).collect();
        options.extend(Self::families(m));
        tb.pick(t(msg!("Panel Form")), &mut self.picked, &options);
        if self.picked != before {
            self.picked(m, was_flat, thickness);
        }
        for ((_, label, of), (text, on)) in rows(self.name()).iter().zip(&mut self.typed) {
            match of {
                Of::Yes => tb.check(t(label), on),
                Of::Same => tb.text(t(label), text, t(msg!("The same"))),
                Of::Degrees => tb.text(t(label), text, "°"),
                Of::Percent => tb.text(t(label), text, "%"),
                Of::Length => tb.text(t(label), text, m.units.name()),
            }
        }
    }

    /// Another form picked: its sizes as they start, and the type as thick as it is.
    fn picked(&mut self, m: &Model, was_flat: bool, thickness: &mut String) {
        let form = PanelForm::named(self.name()).or_else(|| self.family(m));
        if was_flat {
            self.flat = Some(thickness.clone());
        }
        match &form {
            Some(f) => {
                if let Some(deep) = f.depth(m) {
                    *thickness = m.field(deep);
                }
            }
            None => {
                if let Some(flat) = self.flat.take() {
                    *thickness = flat;
                }
            }
        }
        self.show(m, form.as_ref());
    }

    /// What `type` takes as its `form`, or why a size isn't one.
    pub(crate) fn params(&self, units: Units) -> Result<Value, String> {
        let name = self.name();
        if name == "flat" {
            return Ok(Value::Null);
        }
        if name == "family" {
            // A family's own name may hold a colon; its type's comes last, and the core says so if there is none.
            let (family, of) = self.picked.rsplit_once(": ").unwrap_or((&self.picked, ""));
            return Ok(json!({"form": "family", "family": family, "type": of}));
        }
        let mut out = Map::from_iter([("form".to_string(), json!(name))]);
        for ((key, label, of), (text, on)) in rows(name).iter().zip(&self.typed) {
            let typed = text.trim();
            let number = |unit: char| {
                let n = typed.trim_end_matches(unit).trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite());
                n.ok_or_else(|| tf("{}: `{}` is not a number", &[t(label), typed]))
            };
            let v = match of {
                Of::Yes => json!(on),
                Of::Same if typed.is_empty() => continue,
                Of::Length | Of::Same => {
                    json!(units.parse(typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))?)
                }
                Of::Degrees => json!(number('°')?),
                Of::Percent => json!(number('%')? / 100.0),
            };
            out.insert((*key).to_string(), v);
        }
        Ok(Value::Object(out))
    }
}
