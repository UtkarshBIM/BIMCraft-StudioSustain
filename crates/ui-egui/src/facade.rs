//! The Facade and the Landscape tabs: each whole by itself, since the two are models of their own. What they share with
//! Architecture's tab is the same tool; what is theirs is the core's `commands/outdoor.rs`, its buttons rows of `modelling.rs`' and `mep.rs`'
//! tables.

use bimcraft_core::model::Element;
use bimcraft_i18n::msg;
use egui::{Context, Ui};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::structure::same_tool;
use crate::{BimApp, CURTAIN_TOOL, Sheet, Status, Tool, Tools, big_button, panel};

impl BimApp {
    /// The tool that places plants or site furniture (`mep::FIXTURES`), its families loaded first where the project has none.
    pub(crate) fn outdoor_tool(&mut self, key: &'static str) {
        self.outdoor_families("landscape", key);
        self.set_tool(Tool::Fixture(key));
    }

    /// Loads set `set` where the project has no family of the kinds tool `key` places.
    fn outdoor_families(&mut self, set: &str, key: &str) {
        let kinds = crate::mep::kinds(key);
        if !self.session.model.families.values().any(|f| kinds.contains(&f.category)) {
            self.run("symbol_set", json!({"set": set}));
        }
    }

    /// Levels, grids and reference planes, and the building this model is the skin or the ground of.
    fn outdoor_datum(&mut self, ui: &mut Ui) {
        let datum: Tools = &[
            (Icon::Level, "Level", msg!("Level (LL): a new level at an elevation"), Tool::Level),
            (Icon::Grid, "Grid", msg!("Grid (GR): click its two ends"), Tool::Grid(None)),
            (
                Icon::RefPlane,
                msg!("Ref Plane"),
                msg!("Reference Plane (RP): click its two ends; work plane-based components are placed on it and move with it"),
                Tool::ReferencePlane(None),
            ),
        ];
        self.tools(ui, msg!("Datum"), datum);
        crate::ribbon::yielding(ui, msg!("Layout"), |ui| self.modelling_buttons(ui, &["grid_system", "level_system"]));
        panel(ui, msg!("Reference"), |ui| {
            let tip = msg!(
                "Link Model (LK): another project, a BIMCraft file or an IFC, shown in this one as a reference that can't be edited: halftone in the plans, the sections and the 3D view, and snapped to"
            );
            if big_button(ui, Icon::Link, "Link Model", false, tip).clicked() {
                self.link_dialog = true;
            }
            let tip = msg!(
                "Link CAD: a DWG or DXF drawing shown in the plans of a level, read again from its file on Reload and when the project opens"
            );
            if big_button(ui, Icon::LinkCad, "Link CAD", self.cad_box.as_ref().is_some_and(|b| b.linked()), tip).clicked() {
                self.cad_dialog = Some(true);
            }
        });
    }

    /// The Facade tab.
    pub(crate) fn facade_tab(&mut self, ui: &mut Ui) {
        self.select_panel(ui);
        let walls: Tools = &[
            (Icon::Wall, "Wall", msg!("Wall (WA): each click builds a wall; Enter or Esc ends the chain"), Tool::Wall(Vec::new())),
            (
                Icon::CurtainGridVertical,
                CURTAIN_TOOL,
                msg!("Curtain Wall: a wall divided by its type's pattern into panels and mullions"),
                Tool::Wall(Vec::new()),
            ),
        ];
        self.tools(ui, msg!("Walls"), walls);
        panel(ui, msg!("Openings"), |ui| {
            self.buttons(
                ui,
                &[
                    (Icon::Door, "Door", msg!("Door (DR): click a wall"), Tool::Door),
                    (Icon::Window, "Window", msg!("Window (WN): click a wall"), Tool::Window),
                ],
            );
            let on =
                self.tool == Tool::Window && self.opening_families.get("window").is_some_and(|f| f == bimcraft_core::family::WALL_OPENING);
            let tip = msg!(
                "Wall Opening: click a wall where a rectangular hole goes through it, as a shaft goes through floors; its Width, Height and Sill Height are its type's"
            );
            if big_button(ui, Icon::WallOpening, msg!("Wall Opening"), on, tip).clicked() {
                self.wall_opening_tool();
            }
        });
        panel(ui, msg!("Trims"), |ui| {
            self.modelling_buttons(ui, &["stacked_wall", "coping", "wall_sweep", "wall_reveal", "fascia", "soffit"])
        });
        crate::ribbon::yielding(ui, msg!("Curtain & Mullions"), |ui| {
            self.modelling_buttons(ui, &["curtain_system", "cladding", "embed_wall", "sloped_glazing"]);
            let tip = msg!("Mullion Types: the mullions' width, depth, section and material; Duplicate makes another");
            if big_button(ui, Icon::Mullion, msg!("Mullion Types"), false, tip).clicked() {
                self.part_types("mullion");
            }
            let tip =
                msg!("Mullion Profile: a mullion type with the section the selected detail lines draw, a closed loop, its top the outside");
            if big_button(ui, Icon::MullionProfile, "Mullion Profile", false, tip).clicked() {
                self.mullion_profile();
            }
            let tip = msg!("Corner Mullion Types: the posts where two curtain walls meet: their size, section, turn and material");
            if big_button(ui, Icon::CornerMullion, msg!("Corner Mullions"), false, tip).clicked() {
                self.part_types("cornermullion");
            }
            let tip = msg!(
                "Panel Types: the curtain panels' thickness, offset, material and form: flat, perforated, folded, pyramid, louvred, or a family you modelled"
            );
            if big_button(ui, Icon::CurtainSegment, msg!("Panel Types"), false, tip).clicked() {
                self.part_types("curtainpanel");
            }
            let tip = msg!(
                "Panel from Model: a curtain panel type with the shape of what is selected: a component, a form modelled in place, a morph; it fills each cell it is given to"
            );
            if big_button(ui, Icon::PanelFromModel, "Panel from Model", false, tip).clicked() {
                self.panel_from_model();
            }
            let tip = msg!("Curtain Pattern: the grid, the panels and the mullions of the selected curtain wall's type");
            if big_button(ui, Icon::CurtainGridHorizontal, msg!("Curtain Pattern"), false, tip).clicked() {
                self.curtain_pattern();
            }
        });
        crate::ribbon::yielding(ui, msg!("Faces"), |ui| {
            self.modelling_buttons(ui, &["split_face", "wall_niche", "openings_along", "create_parts", "model_in_place", "downpipe"])
        });
        panel(ui, msg!("Shading"), |ui| self.modelling_buttons(ui, &["sunshade"]));
        panel(ui, msg!("Check"), |ui| {
            let tip = msg!("Window-to-Wall Ratio: how much of the selected walls is glass, in all and on each side of the building");
            if big_button(ui, Icon::GlassRatio, "Window-to-Wall Ratio", false, tip).clicked() {
                self.glass_ratio();
            }
        });
        self.outdoor_datum(ui);
    }

    /// Type Properties of the project's `category` types of a curtain wall's parts: that of the part picked, else the first.
    pub(crate) fn part_types(&mut self, category: &'static str) {
        let m = &self.session.model;
        let name = m.type_names(category).first().map(|n| (*n).to_string());
        match name {
            Some(n) => self.type_dialog = Some(crate::properties::TypeDialog::new(m, category, n, Vec::new(), self.show_units)),
            None => self.new_type(category),
        }
    }

    /// A mullion type of the section the detail lines selected draw, its properties then open.
    pub(crate) fn mullion_profile(&mut self) {
        let m = &self.session.model;
        let ids: Vec<_> = self.selection.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::DetailLine(_)))).collect();
        if ids.is_empty() {
            self.status =
                Status { text: t("Mullion Profile: select the detail lines that draw the section, a closed loop").into(), error: true };
            return;
        }
        match self.exec("mullion_profile", &json!({"ids": ids})) {
            Ok(r) => {
                let name = r["name"].as_str().unwrap_or_default().to_string();
                self.type_dialog =
                    Some(crate::properties::TypeDialog::new(&self.session.model, "mullion", name, Vec::new(), self.show_units));
            }
            Err(e) => self.status = Status { text: e, error: true },
        }
    }

    /// A curtain panel type of what is selected, its properties open.
    pub(crate) fn panel_from_model(&mut self) {
        if self.selection.is_empty() {
            let text = t("Panel from Model: select what the panel is modelled as, a component or any shape").into();
            self.status = Status { text, error: true };
            return;
        }
        match self.exec("panel_from_model", &json!({"ids": self.selection})) {
            Ok(r) => {
                let name = r["name"].as_str().unwrap_or_default().to_string();
                self.type_dialog =
                    Some(crate::properties::TypeDialog::new(&self.session.model, "curtainpanel", name, Vec::new(), self.show_units));
            }
            Err(e) => self.status = Status { text: e, error: true },
        }
    }

    /// The pattern of the curtain wall selected, in its editor.
    pub(crate) fn curtain_pattern(&mut self) {
        let m = &self.session.model;
        let picked = self.curtain_alone().and_then(|id| m.wall(id)).map(|w| w.type_name.clone());
        let name = picked.or_else(|| m.types.wall.iter().find(|(_, t)| t.curtain.is_some()).map(|(n, _)| n.clone()));
        match name {
            Some(n) => self.open_curtain_editor(&n),
            None => self.status = Status { text: t("Curtain Pattern: draw a curtain wall first").into(), error: true },
        }
    }

    /// Says how much of the walls selected is glass, in all and on each side.
    pub(crate) fn glass_ratio(&mut self) {
        let m = &self.session.model;
        let ids: Vec<_> = self.selection.iter().copied().filter(|id| m.wall(*id).is_some()).collect();
        if ids.is_empty() {
            self.status = Status { text: t("Window-to-Wall Ratio: select the exterior walls first").into(), error: true };
            return;
        }
        match self.exec("window_wall_ratio", &json!({"ids": ids})) {
            Ok(r) => {
                let of = |v: &Value| format!("{:.0}%", v["percent"].as_f64().unwrap_or(0.0));
                let text = tf(
                    "Glass: {} of {} walls (north {}, east {}, south {}, west {})",
                    &[&of(&r), &ids.len().to_string(), &of(&r["north"]), &of(&r["east"]), &of(&r["south"]), &of(&r["west"])],
                );
                self.status = Status { text, error: false };
            }
            Err(e) => self.status = Status { text: e, error: true },
        }
    }

    /// The Landscape tab.
    pub(crate) fn landscape_tab(&mut self, ui: &mut Ui) {
        self.select_panel(ui);
        panel(ui, msg!("Terrain"), |ui| {
            let tip = msg!(
                "Terrain from Points: the ground through a survey's points, read from a text file of eastings, northings and heights (CSV or TXT)"
            );
            if big_button(ui, Icon::PointCloud, "Terrain from Points", false, tip).clicked() {
                self.survey_dialog(ui.ctx());
            }
            self.modelling_buttons(ui, &["toposolid", "ground_region", "graded_region", "cut_and_fill"]);
            let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(crate::sketch::Of::PropertyLine(_)));
            let tip = msg!("Property Line: sketch the site's boundary; plans draw it dash-dot with its name and area");
            if big_button(ui, Icon::Line, "Property Line", on, tip).clicked() {
                match self.plan_level() {
                    Some(level) => self.start_sketch(crate::sketch::Of::PropertyLine(level), Vec::new()),
                    None => self.status = Status { text: t("Open a plan to sketch a property line in.").into(), error: true },
                }
            }
        });
        panel(ui, msg!("Hardscape"), |ui| {
            self.modelling_buttons(ui, &["path"]);
            self.buttons(
                ui,
                &[
                    (Icon::Floor, "Floor", msg!("Floor: click inside the walls to floor them"), Tool::Floor),
                    (
                        Icon::Stair,
                        "Stair",
                        msg!("Stair: click where the stair starts, then where each flight or landing ends"),
                        Tool::Stair(Vec::new()),
                    ),
                    (
                        Icon::Ramp,
                        "Ramp",
                        msg!("Ramp: click where it starts, then where its run ends; a landing turns it"),
                        Tool::Ramp(Vec::new()),
                    ),
                    (
                        Icon::Railing,
                        "Railing",
                        msg!("Railing: click a stair or a ramp for one down each side, or click a path and press Enter"),
                        Tool::Railing(Vec::new()),
                    ),
                ],
            );
        });
        panel(ui, msg!("Planting"), |ui| {
            self.outdoor_button(ui, "planting");
            self.place_along_button(ui);
            self.modelling_buttons(ui, &["drop_to_ground"]);
            let tip = msg!("Plant Schedule: every plant by its botanical name, its height, its spread and how many");
            if big_button(ui, Icon::Schedule, "Plant Schedule", false, tip).clicked() {
                self.plant_schedule();
            }
        });
        panel(ui, msg!("Site Furniture"), |ui| {
            self.outdoor_button(ui, "siteitem");
            let (icon, label, tip, tool) = Self::fixture_button("lighting");
            if big_button(ui, icon, label, same_tool(&self.tool, &tool), tip).clicked() {
                self.outdoor_families("landscape", "planting");
                self.set_tool(tool);
            }
        });
        let walls: Tools =
            &[(Icon::Wall, "Wall", msg!("Wall (WA): each click builds a wall; Enter or Esc ends the chain"), Tool::Wall(Vec::new()))];
        self.tools(ui, msg!("Walls"), walls);
        self.outdoor_datum(ui);
    }

    fn outdoor_button(&mut self, ui: &mut Ui, key: &'static str) {
        let (icon, label, tip, tool) = Self::fixture_button(key);
        if big_button(ui, icon, label, same_tool(&self.tool, &tool), tip).clicked() {
            self.outdoor_tool(key);
        }
    }

    /// Place Along, with the plants there to choose.
    fn place_along_button(&mut self, ui: &mut Ui) {
        let before = std::mem::discriminant(&self.tool);
        self.modelling_buttons(ui, &["place_along"]);
        if matches!(self.tool, Tool::Make("place_along", _)) && before != std::mem::discriminant(&self.tool) {
            self.outdoor_families("landscape", "planting");
        }
    }

    /// Opens the plant schedule, made the first time.
    pub(crate) fn plant_schedule(&mut self) {
        let name = self.session.model.language.word(msg!("Plant Schedule")).to_string();
        let m = &self.session.model;
        let there = m.elements.keys().find(|id| m.view_name(*id) == Some(name.as_str())).copied();
        let id = match there {
            Some(id) => Some(id),
            None => {
                self.outdoor_families("landscape", "planting");
                self.run("schedule", json!({"template": "plants", "name": name})).and_then(|r| r["id"].as_u64())
            }
        };
        if let Some(id) = id {
            self.open_sheet(Sheet::Table(id));
        }
    }

    fn survey_dialog(&mut self, ctx: &Context) {
        let dialog = rfd::AsyncFileDialog::new().add_filter(t("Survey points"), &["csv", "txt", "xyz", "pts", "asc"]);
        self.ask_files(ctx, dialog, |app, paths| {
            if let Some(path) = paths.into_iter().next() {
                app.survey_terrain(&path);
            }
        });
    }

    /// The ground through the points of the file at `path`, on the level of the plan open.
    pub(crate) fn survey_terrain(&mut self, path: &std::path::Path) {
        let mut p = json!({"path": path.to_string_lossy()});
        if let Some(level) = self.plan_level() {
            p["level"] = json!(level);
        }
        if let Some(made) = self.run("survey_terrain", p) {
            self.selection = made["id"].as_u64().into_iter().collect();
        }
    }
}
