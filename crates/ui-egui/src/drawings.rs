//! Area plans, colour plans and revisions: a window for each, over the core's `area_plan`, `colour_plan` and `revision`
//! commands. Every change is made as it is given, so the plan behind shows it.

use std::collections::BTreeMap;

use bimcraft_core::areas::{AreaScheme, Measure, STARTERS};
use bimcraft_core::colours::{self, Colouring};
use bimcraft_core::model::{Id, Model};
use bimcraft_core::{revisions, schedule};
use bimcraft_i18n::msg;
use egui::{Align, ComboBox, Context, Layout, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::t;
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Sheet};

/// The windows, each while it is open.
#[derive(Default)]
pub(crate) struct Drawings {
    area_plan: Option<AreaPlan>,
    schemes: Option<Schemes>,
    colours: Option<Colours>,
    revisions: Option<Revisions>,
}

/// Area Plan: what the new view shows.
struct AreaPlan {
    level: Id,
    scheme: String,
    name: String,
    /// What areas it starts with: `none`, `rooms` or `one`.
    areas: &'static str,
    coloured: bool,
    error: Option<String>,
}

/// Area Schemes: the project's ways of measuring.
#[derive(Default)]
struct Schemes {
    /// A name typed in a row and not taken yet, by the scheme's.
    typed: BTreeMap<String, String>,
    error: Option<String>,
}

/// What `k` measures to, in words.
fn measured(k: Measure) -> &'static str {
    match k {
        Measure::Finish => msg!("Finish faces of walls"),
        Measure::Centre => msg!("Centre lines of walls"),
        Measure::Outer => msg!("Outer faces, centre of shared walls"),
        Measure::Building => msg!("Whole building, to its outer faces"),
    }
}

/// Colour Plan, of one plan.
struct Colours {
    view: Id,
    /// The bands as they are typed.
    bands: String,
    error: Option<String>,
}

#[derive(Default)]
struct Revisions {
    /// What is typed in a row and not taken yet: by number and field.
    typed: BTreeMap<(String, &'static str), String>,
    error: Option<String>,
}

/// The name a scheme or a field is shown by: ours, in the interface's language.
fn shown(name: &str) -> String {
    t(name).to_string()
}

impl BimApp {
    /// The plan open now, if one is: what an area plan is of, and what a colour plan colours.
    fn plan_open(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Plan(id) => Some(id),
            _ => None,
        }
    }

    /// Architecture's Area Plan and Colour Plan.
    pub(crate) fn area_buttons(&mut self, ui: &mut Ui) {
        let tip = msg!("Area Plan: a view of a level that shows its carpet, built-up or gross areas, or those of a scheme of your own");
        if crate::big_button(ui, Icon::AreaPlan, msg!("Area Plan"), self.drawings.area_plan.is_some(), tip).clicked() {
            self.open_area_plan();
        }
        let tip = msg!("Colour Plan: this plan's rooms, or the areas it shows, coloured by what they are, with a legend");
        if crate::big_button(ui, Icon::ColourPlan, msg!("Colour Plan"), self.drawings.colours.is_some(), tip).clicked() {
            self.open_colour_plan();
        }
    }

    /// View's Revisions.
    pub(crate) fn revisions_button(&mut self, ui: &mut Ui) {
        let tip = msg!("Revisions: the project's revisions, which clouds and title blocks name");
        if crate::big_button(ui, Icon::Revisions, msg!("Revisions"), self.drawings.revisions.is_some(), tip).clicked() {
            self.open_revisions();
        }
    }

    pub(crate) fn open_area_plan(&mut self) {
        let m = &self.session.model;
        let level = self.plan_open().and_then(|v| m.plan_level(v)).or_else(|| m.levels().first().map(|(id, _)| *id));
        let Some(level) = level else { return };
        let scheme = STARTERS[0].0.to_string();
        self.drawings.area_plan = Some(AreaPlan { level, scheme, name: String::new(), areas: "rooms", coloured: true, error: None });
    }

    pub(crate) fn open_colour_plan(&mut self) {
        let Some(view) = self.plan_open() else {
            self.status =
                crate::Status { text: t("Open a floor plan first: it is the plan whose rooms or areas are coloured.").into(), error: true };
            return;
        };
        if Colouring::of(&self.session.model, view).is_none() {
            self.run("colour_plan", json!({"view": view, "by": "Name"}));
        }
        let bands = bands_text(&self.session.model, view);
        self.drawings.colours = Some(Colours { view, bands, error: None });
    }

    pub(crate) fn open_revisions(&mut self) {
        self.drawings.revisions = Some(Revisions::default());
    }

    /// The project's revisions a new cloud may take, by number: those not issued yet, the latest first.
    pub(crate) fn open_revision_numbers(&self) -> Vec<String> {
        revisions::list(&self.session.model).into_iter().rev().filter(|(_, r)| !r.issued).map(|(n, _)| n.to_string()).collect()
    }

    pub(crate) fn drawings_windows(&mut self, ctx: &Context) {
        self.area_plan_window(ctx);
        self.area_schemes_window(ctx);
        self.colour_plan_window(ctx);
        self.revisions_window(ctx);
    }

    fn area_plan_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.drawings.area_plan.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let (mut make, mut close, mut schemes) = (false, false, false);
        let r = Modal::new(egui::Id::new("area-plan"), t("Area Plan")).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                egui::Grid::new("area-plan-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    let l = ui.label(t("Level"));
                    let levels = model.levels();
                    let named = |id: Id| levels.iter().find(|(l, _)| *l == id).map_or_else(String::new, |(_, l)| l.name.clone());
                    let r = ComboBox::from_id_salt("area-plan-level").width(240.0).selected_text(named(d.level)).show_ui(ui, |ui| {
                        for (id, l) in &levels {
                            ui.selectable_value(&mut d.level, *id, l.name.as_str());
                        }
                    });
                    r.response.labelled_by(l.id);
                    ui.end_row();
                    let l = ui.label(t("Area Scheme"));
                    let mut names: Vec<&str> = model.area_schemes.keys().map(String::as_str).collect();
                    names.extend(STARTERS.iter().map(|(n, ..)| *n).filter(|n| !model.area_schemes.contains_key(*n)));
                    let r = ComboBox::from_id_salt("area-plan-scheme").width(240.0).selected_text(shown(&d.scheme)).show_ui(ui, |ui| {
                        for n in names {
                            ui.selectable_value(&mut d.scheme, n.to_string(), shown(n));
                        }
                    });
                    r.response.labelled_by(l.id);
                    ui.end_row();
                    ui.label("");
                    schemes = ui.button(t("Edit Schemes")).clicked();
                    ui.end_row();
                    let l = ui.label(t("Name"));
                    let hint = format!("{} {}", named(d.level), d.scheme);
                    ui.add(TextEdit::singleline(&mut d.name).hint_text(hint).desired_width(240.0)).labelled_by(l.id);
                    ui.end_row();
                    ui.label(t("Areas"));
                    ui.vertical(|ui| {
                        ui.radio_value(&mut d.areas, "rooms", t("One for each room"));
                        ui.radio_value(&mut d.areas, "one", t("One of all the rooms together"));
                        ui.radio_value(&mut d.areas, "none", t("None: I'll place them with Area"));
                    });
                    ui.end_row();
                    ui.label("");
                    ui.checkbox(&mut d.coloured, t("Colour the areas by name"));
                    ui.end_row();
                });
                error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    make = ui.button(t("Create")).clicked();
                });
            });
        });
        if schemes {
            self.drawings.schemes = Some(Schemes::default());
        }
        if make {
            let mut p = json!({"level": d.level, "scheme": d.scheme, "areas": d.areas, "colours": d.coloured});
            if !d.name.trim().is_empty() {
                p["name"] = json!(d.name.trim());
            }
            match self.exec("area_plan", &p) {
                Ok(v) => {
                    if let Some(id) = v["id"].as_u64() {
                        self.open_sheet(Sheet::Plan(id));
                    }
                    return;
                }
                Err(e) => d.error = Some(e),
            }
        }
        if !(close || r.should_close()) {
            self.drawings.area_plan = Some(d);
        }
    }

    fn area_schemes_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.drawings.schemes.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        // The project's, and the starters it hasn't made yet, which a change to one makes.
        let mut list: Vec<(String, AreaScheme, bool)> = model.area_schemes.iter().map(|(n, s)| (n.clone(), s.clone(), true)).collect();
        for (n, measure, partitions) in STARTERS.iter().filter(|(n, ..)| !model.area_schemes.contains_key(*n)) {
            list.push((n.to_string(), AreaScheme { measure: *measure, partitions: *partitions, description: String::new() }, false));
        }
        let mut run: Option<Value> = None;
        let mut close = false;
        let r = Modal::new(egui::Id::new("area-schemes"), t("Area Schemes")).width(720.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(t("Each scheme is a way of measuring. Change these, or add your own, to match the rules you work to."));
                ui.add_space(6.0);
                ScrollArea::both().max_height(320.0).show(ui, |ui| {
                    egui::Grid::new("area-schemes-grid").num_columns(4).spacing([10.0, 6.0]).striped(true).show(ui, |ui| {
                        for head in [t("Name"), t("Measured to"), t("Walls between its own rooms"), ""] {
                            ui.label(RichText::new(head).strong());
                        }
                        ui.end_row();
                        for (name, scheme, made) in &list {
                            let mut text = d.typed.get(name).cloned().unwrap_or_else(|| name.clone());
                            let edit = TextEdit::singleline(&mut text).id_salt(("scheme", name)).desired_width(180.0);
                            let e = ui.add_enabled(*made, edit);
                            if e.changed() {
                                d.typed.insert(name.clone(), text.clone());
                            }
                            if e.lost_focus() {
                                d.typed.remove(name);
                                if text.trim() != name {
                                    run = Some(json!({"name": name, "rename": text.trim()}));
                                }
                            }
                            ComboBox::from_id_salt(("scheme-measure", name))
                                .width(230.0)
                                .selected_text(t(measured(scheme.measure)))
                                .show_ui(ui, |ui| {
                                    for k in Measure::ALL {
                                        if ui.selectable_label(k == scheme.measure, t(measured(k))).clicked() && k != scheme.measure {
                                            run = Some(json!({"name": name, "measure": k.name()}));
                                        }
                                    }
                                });
                            let mut counted = scheme.partitions;
                            let finish = scheme.measure == Measure::Finish;
                            if ui.add_enabled(finish, egui::Checkbox::new(&mut counted, t("Counted"))).changed() {
                                run = Some(json!({"name": name, "partitions": counted}));
                            }
                            if ui.add_enabled(*made, egui::Button::new(t("Delete"))).clicked() {
                                run = Some(json!({"name": name, "delete": true}));
                            }
                            ui.end_row();
                        }
                    });
                });
                error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if ui.button(t("Add")).clicked() {
                        let named = |k: usize| format!("{} {k}", t("Area Scheme"));
                        let free = (1..).map(named).find(|n| list.iter().all(|(x, ..)| x != n));
                        run = free.map(|n| json!({"name": n, "measure": "finish"}));
                    }
                });
            });
        });
        if let Some(p) = run {
            d.error = self.exec("area_scheme", &p).err();
            // The window behind keeps to what is there.
            if let Some(a) = &mut self.drawings.area_plan
                && p["name"] == json!(a.scheme)
                && d.error.is_none()
            {
                if let Some(to) = p["rename"].as_str() {
                    a.scheme = to.to_string();
                } else if p["delete"] == json!(true) {
                    a.scheme = STARTERS[0].0.to_string();
                }
            }
        }
        if !(close || r.should_close()) {
            self.drawings.schemes = Some(d);
        }
    }

    fn colour_plan_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.drawings.colours.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let Some(held) = Colouring::of(&model, d.view) else { return };
        let scheme = held.scheme();
        let fields = schedule::fields(&model, held.category());
        let mut change: Option<Value> = None;
        let (mut close, mut legend, mut off) = (false, false, false);
        let r = Modal::new(egui::Id::new("colour-plan"), t("Colour Plan")).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    let l = ui.label(if held.category() == "room" { t("Colour the rooms by") } else { t("Colour the areas by") });
                    let r = ComboBox::from_id_salt("colour-plan-by").width(200.0).selected_text(shown(&scheme.by)).show_ui(ui, |ui| {
                        for (name, _) in &fields {
                            if ui.selectable_label(*name == scheme.by, shown(name)).clicked() {
                                change = Some(json!({"by": name}));
                                d.bands.clear();
                            }
                        }
                    });
                    r.response.labelled_by(l.id);
                });
                let number = fields
                    .iter()
                    .find(|(n, _)| *n == scheme.by)
                    .is_some_and(|(_, k)| !matches!(k, schedule::Kind::Text | schedule::Kind::YesNo));
                if number {
                    ui.horizontal(|ui| {
                        let l = ui.label(t("Bands"));
                        let hint = t("10, 20, 50: where one ends and the next starts");
                        let r = ui.add(TextEdit::singleline(&mut d.bands).hint_text(hint).desired_width(280.0)).labelled_by(l.id);
                        if r.lost_focus() && d.bands != bands_text(&model, d.view) {
                            let read: Result<Vec<f64>, _> =
                                d.bands.split([',', ';', ' ']).filter(|s| !s.is_empty()).map(str::parse).collect();
                            match read {
                                Ok(b) => change = Some(json!({"bands": b})),
                                Err(_) => d.error = Some(t("The bands are numbers with commas between them.").to_string()),
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                let values = colours::legend(&model, model.guid(d.view));
                if values.is_empty() {
                    ui.label(RichText::new(t("This plan has nothing to colour yet.")).color(pal().muted));
                }
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (value, mut colour) in values {
                        ui.horizontal(|ui| {
                            if crate::colour::srgb(ui, &mut colour).changed() {
                                change = Some(json!({"colours": {value.clone(): colour}}));
                            }
                            ui.label(if value.trim().is_empty() { t("(none)") } else { value.as_str() });
                            if scheme.colours.contains_key(&value) && ui.small_button(t("Automatic")).clicked() {
                                change = Some(json!({"colours": {value.clone(): null}}));
                            }
                        });
                    }
                });
                error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    legend = ui.button(t("Place Legend")).clicked();
                    off = ui.button(t("Remove Colours")).clicked();
                });
            });
        });
        if let Some(mut p) = change {
            p["view"] = json!(d.view);
            d.error = self.exec("colour_plan", &p).err();
        }
        if off {
            self.run("colour_plan", json!({"view": d.view, "off": true}));
            return;
        }
        if legend {
            self.place_colour_legend(d.view);
            return;
        }
        if !(close || r.should_close()) {
            self.drawings.colours = Some(d);
        }
    }

    /// A legend of plan `view`'s colours in the plan, to the right of what it shows; dragged from there.
    fn place_colour_legend(&mut self, view: Id) {
        let at = match self.session.model.plan_box(view) {
            Some((lo, hi)) => [hi[0] + (hi[0] - lo[0]) * 0.1 + 1000.0, hi[1]],
            None => [0.0, 0.0],
        };
        if let Some(id) = self.run("colour_legend", json!({"view": view, "at": at})).and_then(|v| v["id"].as_u64()) {
            self.selection = vec![id];
        }
    }

    fn revisions_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.drawings.revisions.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let list = revisions::list(&model);
        let mut run: Option<Value> = None;
        let mut close = false;
        let r = Modal::new(egui::Id::new("revisions"), t("Revisions")).width(820.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if list.is_empty() {
                    ui.label(t("The project has no revisions yet. Add one, then draw a Revision Cloud round what changed."));
                }
                ScrollArea::both().max_height(360.0).show(ui, |ui| {
                    egui::Grid::new("revisions-grid").num_columns(9).spacing([8.0, 6.0]).striped(true).show(ui, |ui| {
                        if !list.is_empty() {
                            for head in
                                [t("No."), t("Date"), t("Description"), t("Issued to"), t("Issued by"), t("Issued"), t("Clouds"), "", ""]
                            {
                                ui.label(RichText::new(head).strong());
                            }
                            ui.end_row();
                        }
                        for (i, (number, r)) in list.iter().enumerate() {
                            let fields: [(&'static str, &str, f32); 5] = [
                                ("rename", number, 50.0),
                                ("date", &r.date, 90.0),
                                ("description", &r.description, 220.0),
                                ("issued_to", &r.issued_to, 90.0),
                                ("issued_by", &r.issued_by, 90.0),
                            ];
                            for (key, now, width) in fields {
                                let k = ((*number).to_string(), key);
                                let mut text = d.typed.get(&k).cloned().unwrap_or_else(|| now.to_string());
                                let edit = TextEdit::singleline(&mut text).id_salt(("revision", *number, key)).desired_width(width);
                                let e = ui.add_enabled(!r.issued, edit);
                                if e.changed() {
                                    d.typed.insert(k.clone(), text.clone());
                                }
                                if e.lost_focus() {
                                    d.typed.remove(&k);
                                    if text.trim() != now {
                                        run = Some(json!({"number": number, key: text.trim()}));
                                    }
                                }
                            }
                            let mut issued = r.issued;
                            let tip = t("An issued revision stays as it is and takes no more clouds");
                            if ui.checkbox(&mut issued, "").on_hover_text(tip).changed() {
                                run = Some(json!({"number": number, "issued": issued}));
                            }
                            let clouds = revisions::clouds(&model).filter(|(_, l)| l.revision.as_deref() == Some(number)).count();
                            ui.label(clouds.to_string());
                            let before = i.checked_sub(1).and_then(|k| list.get(k));
                            if ui.add_enabled(before.is_some(), egui::Button::new(t("Move Up"))).clicked()
                                && let Some((other, _)) = before
                            {
                                run = Some(json!({"number": number, "before": other}));
                            }
                            if ui.add_enabled(!r.issued && clouds == 0, egui::Button::new(t("Delete"))).clicked() {
                                run = Some(json!({"number": number, "delete": true}));
                            }
                            ui.end_row();
                        }
                    });
                });
                error(ui, d.error.as_deref());
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if ui.button(t("Add")).clicked() {
                        run = Some(json!({"add": true}));
                    }
                });
            });
        });
        if let Some(p) = run {
            d.error = self.exec("revision", &p).err();
        }
        if !(close || r.should_close()) {
            self.drawings.revisions = Some(d);
        }
    }
}

fn bands_text(m: &Model, view: Id) -> String {
    Colouring::of(m, view).map_or_else(String::new, |c| c.scheme().bands.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "))
}

fn error(ui: &mut Ui, e: Option<&str>) {
    if let Some(e) = e {
        ui.label(RichText::new(e).color(pal().error));
    }
}
