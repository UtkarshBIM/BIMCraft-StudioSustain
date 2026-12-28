//! Collaborate > Copy/Monitor, as Revit's, for levels: the levels of a linked model, each to copy into the project or to match
//! with one of its own, and those watched already with what became of them in the link (Revit's Coordination Review): moved,
//! renamed or gone. What it lists is the core's `monitor`; what its buttons do, `copy_monitor`.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Element, Id};
use bimcraft_core::monitor::{self, Watched};
use egui::{Align, Button, ComboBox, Context, Id as UiId, Layout, RichText, TextEdit};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Status};

/// The window: the link picked, what each of its levels not watched yet is to be (a copy, a level of the project, or nothing),
/// and the copies' offset, prefix and suffix as typed.
#[derive(Default)]
pub(crate) struct CopyMonitor {
    pub(crate) link: Option<Id>,
    pub(crate) picks: BTreeMap<Guid, Pick>,
    offset: String,
    pub(crate) prefix: String,
    suffix: String,
    error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Copy,
    Match(Id),
    Leave,
}

/// What a status is called in the window.
fn status_label(w: &Watched) -> String {
    match w.status() {
        "same" => t("Same as the link").to_string(),
        "gone" => t("Deleted in the link").to_string(),
        "not loaded" => t("Link not loaded").to_string(),
        _ => match (&w.theirs, w.expected) {
            (_, Some(at)) if (at - w.elevation).abs() > 0.01 => t("Moved in the link").to_string(),
            (Some(name), _) => tf("Renamed in the link: {}", &[name]),
            _ => t("Moved in the link").to_string(),
        },
    }
}

impl BimApp {
    pub(crate) fn open_copy_monitor(&mut self) {
        let m = &self.session.model;
        // The link whose levels changed, else the first.
        let changed = monitor::review(m).into_iter().find(Watched::changed).map(|w| w.link);
        let link = changed.or_else(|| m.rare("link").into_iter().next());
        self.copy_monitor = Some(CopyMonitor { link, ..CopyMonitor::default() });
    }

    /// What Copy/Monitor asks for the levels picked, one command each kind: all or nothing.
    fn copy_monitor_picked(&mut self, d: &CopyMonitor, open: &[monitor::Theirs]) -> Result<(), String> {
        let units = self.session.model.units;
        let offset = match d.offset.trim() {
            "" => 0.0,
            typed => units.parse(typed).ok_or_else(|| tf("`{}` is not a length", &[typed]))?,
        };
        let pick = |l: &monitor::Theirs| d.picks.get(&l.guid).copied().unwrap_or(Pick::Copy);
        let copies: Vec<Value> = open.iter().filter(|l| pick(l) == Pick::Copy).map(|l| json!(l.guid)).collect();
        // Those matched first, so that a copy isn't matched with the same level by its height.
        for l in open {
            if let Pick::Match(to) = pick(l) {
                self.exec("copy_monitor", &json!({"link": d.link, "levels": [l.guid], "to": to}))?;
            }
        }
        if !copies.is_empty() {
            let p = json!({"link": d.link, "levels": copies, "offset": offset, "prefix": d.prefix, "suffix": d.suffix});
            self.exec("copy_monitor", &p)?;
        }
        Ok(())
    }

    pub(crate) fn copy_monitor_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.copy_monitor.take() else { return };
        let model = Arc::clone(&self.session.model);
        let units = model.units;
        let links: Vec<(Id, String)> = model
            .rare("link")
            .into_iter()
            .filter_map(|id| match model.elements.get(id) {
                Some(Element::Link(l)) => Some((id, l.name.clone())),
                _ => None,
            })
            .collect();
        d.link = d.link.filter(|id| links.iter().any(|(l, _)| l == id));
        let theirs = d.link.map(|id| monitor::levels_of(&model, id));
        let watched: Vec<Watched> = monitor::review(&model).into_iter().filter(|w| Some(w.link) == d.link).collect();
        let open: Vec<monitor::Theirs> = match &theirs {
            Some(Ok(l)) => l.iter().filter(|l| l.watched_by.is_none()).cloned().collect(),
            _ => Vec::new(),
        };
        // A level of the project one of the link's stands at is matched with it, unless told otherwise; one is matched once.
        let free: Vec<(Id, String, f64)> =
            model.levels().into_iter().filter(|(_, l)| l.monitors.is_none()).map(|(id, l)| (id, l.name.clone(), l.elevation)).collect();
        for l in &open {
            let same = free.iter().find(|f| (f.2 - l.elevation).abs() < 1.0).map_or(Pick::Copy, |f| Pick::Match(f.0));
            d.picks.entry(l.guid).or_insert(same);
        }
        let (mut close, mut go) = (false, false);
        let mut run: Option<Value> = None;
        let r = Modal::new(UiId::new("copy-monitor"), t("Copy/Monitor")).width(680.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                if links.is_empty() {
                    ui.label(t("Link the model whose levels you want first: Insert > Link Model takes a BIMCraft project or an IFC file."));
                    return;
                }
                ui.horizontal(|ui| {
                    let l = ui.label(t("Linked model:"));
                    let now = links.iter().find(|(id, _)| Some(*id) == d.link).map(|(_, n)| n.clone()).unwrap_or_default();
                    let c = ComboBox::from_id_salt("copy-monitor-link").selected_text(now).width(260.0).show_ui(ui, |ui| {
                        for (id, name) in &links {
                            if ui.selectable_label(Some(*id) == d.link, name).clicked() {
                                d.link = Some(*id);
                                d.error = None;
                            }
                        }
                    });
                    c.response.labelled_by(l.id);
                });
                if let Some(Err(e)) = &theirs {
                    ui.label(RichText::new(e).color(pal().error));
                }
                if !watched.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Monitored levels")).strong());
                    egui::Grid::new("copy-monitor-watched").striped(true).num_columns(5).spacing([14.0, 6.0]).show(ui, |ui| {
                        for head in ["Level", "Elevation", "In the link", "Status", ""] {
                            ui.label(RichText::new(t(head)).strong());
                        }
                        ui.end_row();
                        for w in &watched {
                            ui.label(&w.name);
                            ui.label(units.length(w.elevation));
                            let name = w.theirs.as_ref().unwrap_or(&w.was);
                            ui.label(w.expected.map_or_else(|| name.clone(), |at| format!("{name}, {}", units.length(at))));
                            let colour = if w.changed() { pal().error } else { pal().muted };
                            ui.label(RichText::new(status_label(w)).color(colour));
                            ui.horizontal(|ui| {
                                if w.status() == "changed" {
                                    let tip = t("Moves the level to where the link has it, with what stands on it");
                                    if ui.button(t("Update Level")).on_hover_text(tip).clicked() {
                                        run = Some(json!({"update": [w.id]}));
                                    }
                                    let tip = t("Leaves the level where it is, the difference kept as its offset");
                                    if ui.button(t("Keep Difference")).on_hover_text(tip).clicked() {
                                        run = Some(json!({"accept": [w.id]}));
                                    }
                                }
                                if ui.button(t("Stop Monitoring")).clicked() {
                                    run = Some(json!({"stop": [w.id]}));
                                }
                            });
                            ui.end_row();
                        }
                    });
                }
                if !open.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Levels to copy or match")).strong());
                    egui::Grid::new("copy-monitor-levels").striped(true).num_columns(3).spacing([14.0, 6.0]).show(ui, |ui| {
                        for head in ["In the link", "Elevation", "In this project"] {
                            ui.label(RichText::new(t(head)).strong());
                        }
                        ui.end_row();
                        for (i, l) in open.iter().enumerate() {
                            let caption = ui.label(&l.name);
                            ui.label(units.length(l.elevation));
                            let mut now = d.picks.get(&l.guid).copied().unwrap_or(Pick::Copy);
                            let called = |p: Pick| match p {
                                Pick::Copy => t("Copy as a new level").to_string(),
                                Pick::Leave => t("Don't copy").to_string(),
                                Pick::Match(id) => free.iter().find(|f| f.0 == id).map(|f| tf("Monitor {}", &[&f.1])).unwrap_or_default(),
                            };
                            let c = ComboBox::from_id_salt(("copy-monitor-pick", i)).selected_text(called(now)).width(220.0);
                            let c = c.show_ui(ui, |ui| {
                                let all = [Pick::Copy, Pick::Leave].into_iter().chain(free.iter().map(|f| Pick::Match(f.0)));
                                for p in all {
                                    ui.selectable_value(&mut now, p, called(p));
                                }
                            });
                            c.response.labelled_by(caption.id);
                            d.picks.insert(l.guid, now);
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        for (label, value, hint) in [
                            (t("Offset of the copies:"), &mut d.offset, units.length(0.0)),
                            (t("Prefix:"), &mut d.prefix, String::new()),
                            (t("Suffix:"), &mut d.suffix, String::new()),
                        ] {
                            let l = ui.label(label);
                            ui.add(TextEdit::singleline(value).desired_width(80.0).hint_text(hint)).labelled_by(l.id);
                        }
                    });
                }
                if let Some(e) = &d.error {
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    let any = open.iter().any(|l| d.picks.get(&l.guid) != Some(&Pick::Leave));
                    go = ui.add_enabled(any, Button::new(t("Copy and Monitor"))).clicked();
                });
            });
        });
        if go {
            match self.copy_monitor_picked(&d, &open) {
                Ok(()) => {
                    d.error = None;
                    self.status = Status { text: t("The levels are monitored: reload the link to see what changed.").into(), error: false };
                }
                Err(e) => d.error = Some(e),
            }
            d.picks.clear();
        }
        if let Some(p) = run {
            d.error = self.exec("copy_monitor", &p).err();
            d.picks.clear();
        }
        if !(close || r.should_close()) {
            self.copy_monitor = Some(d);
        }
    }
}
