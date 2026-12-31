use crate::core::gui::*;

use egui_material3::*;
use egui_material3::theme::get_global_color;
use rust_i18n::t;
use serde_json::Value;

use crate::core::*;
use std::{sync::Arc, ops::RangeInclusive, cell::RefCell};

// Active search filter for the config editor, set per-frame by `run_options`.
// Lives in a thread-local because the `list_tile_*` helpers are static methods
// (same pattern kairusds uses with `should_show_option`).
thread_local! {
    static ACTIVE_SEARCH: RefCell<Option<String>> = const { RefCell::new(None) };
    static PENDING_CATEGORY_HEADER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Returns true when `label` matches the search term (case-insensitive substring).
/// An empty/whitespace search matches everything.
pub fn should_show_option(search: &str, label: &str) -> bool {
    let search = search.trim();
    search.is_empty() || label.to_lowercase().contains(&search.to_lowercase())
}

/// Zero-size widget response used when a row is hidden by the search filter.
/// Uses `ui.interact` with a zero Rect to return a valid `egui::Response`
/// WITHOUT allocating layout space or advancing the vertical cursor.
fn hidden_response(ui: &mut egui::Ui) -> egui::Response {
    ui.interact(egui::Rect::ZERO, ui.id().with("hidden_row"), egui::Sense::hover())
}


#[derive(Eq, PartialEq, Clone, Copy)]
pub enum ConfigEditorTab {
    General,
    Graphics,
    Gameplay,
    Advanced,
}

impl ConfigEditorTab {
    pub fn display_list() -> [(ConfigEditorTab, Cow<'static, str>); 4] {
        [
            (ConfigEditorTab::General,  t!("config_editor.general_tab")),
            (ConfigEditorTab::Graphics, t!("config_editor.graphics_tab")),
            (ConfigEditorTab::Gameplay, t!("config_editor.gameplay_tab")),
            (ConfigEditorTab::Advanced, t!("config_editor.advanced_tab")),
        ]
    }

    pub fn as_index(self) -> usize {
        match self {
            ConfigEditorTab::General  => 0,
            ConfigEditorTab::Graphics => 1,
            ConfigEditorTab::Gameplay => 2,
            ConfigEditorTab::Advanced => 3,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => ConfigEditorTab::Graphics,
            2 => ConfigEditorTab::Gameplay,
            3 => ConfigEditorTab::Advanced,
            _ => ConfigEditorTab::General,
        }
    }
}

fn merge_json_diff(draft: &mut Value, old_base: &Value, new_base: Value) {
    if old_base == &new_base {
        return;
    }
    match (draft, old_base, new_base) {
        (Value::Object(draft_map), Value::Object(old_map), Value::Object(new_map)) => {
            for key in old_map.keys() {
                if !new_map.contains_key(key) {
                    draft_map.remove(key);
                }
            }
            for (key, new_val) in new_map {
                match old_map.get(&key) {
                    Some(old_val) if old_val == &new_val => {}
                    Some(old_val) => match draft_map.get_mut(&key) {
                        Some(draft_val) => merge_json_diff(draft_val, old_val, new_val),
                        None => {
                            draft_map.insert(key, new_val);
                        }
                    },
                    None => {
                        draft_map.insert(key, new_val);
                    }
                }
            }
        }
        (draft_slot, _, new_val) => {
            *draft_slot = new_val;
        }
    }
}

pub fn merge_config_diff(
    draft: &mut hachimi::Config,
    old_base: &hachimi::Config,
    new_base: &hachimi::Config,
) {
    let Ok(mut draft_val) = serde_json::to_value(&*draft) else { return };
    let Ok(old_val) = serde_json::to_value(old_base) else { return };
    let Ok(new_val) = serde_json::to_value(new_base) else { return };
    merge_json_diff(&mut draft_val, &old_val, new_val);
    if let Ok(merged) = serde_json::from_value(draft_val) {
        *draft = merged;
    }
}

pub struct ConfigEditor {
    pub base_config:        Arc<hachimi::Config>,
    pub config:             hachimi::Config,
    pub pending_keybinds:   Arc<Mutex<Vec<(fn(&mut hachimi::Config, RawKeybind), RawKeybind)>>>,
    pub id:                 egui::Id,
    pub current_tab:        ConfigEditorTab,
    pub search_term:        String,
    pub champions_resources: Vec<String>,
    pub champions_live_max_year: i32,
    pub font_color_options:  Vec<String>,
    pub outline_size_options: Vec<String>,
    pub outline_color_options: Vec<String>,
    pub localized_data_dirs: Vec<String>,
}

impl ConfigEditor {
    /// True when search is actively filtering with non-empty text.
    pub fn is_searching() -> bool {
        ACTIVE_SEARCH.with(|c| c.borrow().as_ref().map_or(false, |s| !s.trim().is_empty()))
    }

    /// True when `label` does NOT match the active search filter.
    /// Returns false when no search is active (row always visible).
    pub fn row_filtered(label: &str) -> bool {
        ACTIVE_SEARCH
            .with(|c| c.borrow().clone())
            .is_some_and(|s| !should_show_option(&s, label))
    }

    /// Centralized spacing helper that automatically suppresses layout gaps during search.
    pub fn space(ui: &mut egui::Ui, amount: f32) {
        if !Self::is_searching() {
            ui.add_space(amount);
        }
    }

    /// If a category header is pending and an option in this category matched,
    /// render the category header once directly above the first matched item.
    pub fn maybe_draw_category_header(ui: &mut egui::Ui) {
        let header = PENDING_CATEGORY_HEADER.with(|c| c.borrow_mut().take());
        if let Some(title) = header {
            let primary = egui_material3::theme::get_global_color("primary");
            ui.add_space(8.0);
            let galley = ui.painter().layout_no_wrap(
                title,
                egui::FontId::proportional(16.0),
                primary,
            );
            let (resp, painter) = ui.allocate_painter(
                egui::vec2(ui.available_width(), galley.size().y + 8.0),
                egui::Sense::hover(),
            );
            painter.galley(
                egui::pos2(resp.rect.min.x + LIST_TILE_PAD_H, resp.rect.min.y + (resp.rect.height() - galley.size().y) / 2.0),
                galley,
                primary,
            );
            ui.add_space(4.0);
        }
    }

    pub fn new() -> ConfigEditor {
        let base_config = Hachimi::instance().config.load_full();
        let config = (*base_config).clone();
        let localized_data_dirs =
            Self::load_localized_data_dirs(config.localized_data_dir.as_deref());
        ConfigEditor {
            base_config,
            config,
            pending_keybinds: Arc::new(Mutex::new(Vec::new())),
            id: random_id(),
            current_tab: ConfigEditorTab::General,
            search_term: String::new(),
            champions_resources:   crate::il2cpp::sql::get_champions_resources(),
            champions_live_max_year: crate::il2cpp::sql::get_champions_live_max_year(),
            font_color_options:    get_enum_options(c"FontColorType"),
            outline_size_options:  get_enum_options(c"OutlineSizeType"),
            outline_color_options: get_enum_options(c"OutlineColorType"),
            localized_data_dirs,
        }
    }

    pub fn open_keybind_window(&self, setter: fn(&mut hachimi::Config, RawKeybind)) {
        let pending = Arc::clone(&self.pending_keybinds);
        std::thread::spawn(move || {
            let Some(gui_mutex) = Gui::instance() else { return };
            let mut gui = match gui_mutex.lock() {
                Ok(guard) => guard,
                Err(poisoned) => {
                    warn!("[gui] Gui mutex poisoned, recovering");
                    poisoned.into_inner()
                }
            };
            gui.show_window(Box::new(crate::core::gui::windows::SetKeybindWindow::new(move |result| {
                let Some(raw) = result else { return };

                let hachimi = Hachimi::instance();
                let mut new_config = hachimi.config.load().as_ref().clone();
                setter(&mut new_config, raw);
                save_and_reload_config(new_config);

                match pending.lock() {
                    Ok(mut binds) => binds.push((setter, raw)),
                    Err(poisoned) => {
                        warn!("[gui] ConfigEditor pending_keybinds mutex poisoned, recovering");
                        poisoned.into_inner().push((setter, raw));
                    }
                }
            })));
        });
    }

    fn load_localized_data_dirs(current: Option<&str>) -> Vec<String> {
        let hachimi = Hachimi::instance();
        let data_path = hachimi.get_data_path("");
        let mut available_dirs: Vec<String> = std::fs::read_dir(&data_path)
            .map(|rd| {
                rd.filter_map(|e| {
                    let e = e.ok()?;
                    if e.file_type().ok()?.is_dir() {
                        e.file_name().into_string().ok()
                    } else {
                        None
                    }
                })
                .collect()
            })
            .unwrap_or_default();

        available_dirs.sort_unstable();
        available_dirs.dedup();

        let default_dir = "localized_data".to_string();
        if !available_dirs.iter().any(|dir| dir == &default_dir) {
            available_dirs.insert(0, default_dir);
        }
        if let Some(current) = current {
            if !current.is_empty() && !available_dirs.iter().any(|dir| dir == current) {
                available_dirs.push(current.to_owned());
            }
        }

        available_dirs
    }

    pub fn restore_defaults(&mut self) {
        let current_language = self.config.language;
        self.config = hachimi::Config::default();
        self.config.language = current_language;
    }

    // ── Single renderer — used by both portrait and landscape ──────────────────

    pub fn run_options(
        &self,
        config: &mut hachimi::Config,
        ui: &mut egui::Ui,
        tab: ConfigEditorTab,
    ) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        let on_surface_variant = get_global_color("onSurfaceVariant");
        ui.style_mut().visuals.override_text_color = Some(on_surface_variant);
        ACTIVE_SEARCH.with(|c| *c.borrow_mut() = Some(self.search_term.clone()));
        if !self.search_term.trim().is_empty() {
            // Search mode: show matching rows categorized by tab/category.
            for (t_enum, t_title) in [
                (ConfigEditorTab::General,  t!("config_editor.general_tab")),
                (ConfigEditorTab::Graphics, t!("config_editor.graphics_tab")),
                (ConfigEditorTab::Gameplay, t!("config_editor.gameplay_tab")),
                (ConfigEditorTab::Advanced, t!("config_editor.advanced_tab")),
            ] {
                PENDING_CATEGORY_HEADER.with(|c| *c.borrow_mut() = Some(t_title.to_string()));
                match t_enum {
                    ConfigEditorTab::General  => super::tabs::general::render(self, config, ui),
                    ConfigEditorTab::Graphics => super::tabs::graphics::render(self, config, ui),
                    ConfigEditorTab::Gameplay => super::tabs::gameplay::render(self, config, ui),
                    ConfigEditorTab::Advanced => super::tabs::advanced::render(self, config, ui),
                }
                PENDING_CATEGORY_HEADER.with(|c| *c.borrow_mut() = None);
            }
        } else {
            match tab {
                ConfigEditorTab::General  => super::tabs::general::render(self, config, ui),
                ConfigEditorTab::Graphics => super::tabs::graphics::render(self, config, ui),
                ConfigEditorTab::Gameplay => super::tabs::gameplay::render(self, config, ui),
                ConfigEditorTab::Advanced => super::tabs::advanced::render(self, config, ui),
            }
        }
        ACTIVE_SEARCH.with(|c| *c.borrow_mut() = None);
    }

    // ── list_tile_* helpers ────────────────────────────────────────────────────
    //
    // Each helper renders a full-width MD3 "list tile" row:
    //   • 16dp horizontal padding on both sides
    //   • minimum 48dp row height (MD3 touch target)
    //   • label on the left (wrapping), control right-aligned
    //   • 4dp vertical spacing after each row (callers can override)
    //
    // These replace the old stacked_* and option_slider grid helpers.

    // ── Private building block ────────────────────────────────────────────────

    /// Renders a clickable/hoverable `?` info badge and displays an MD3 tooltip
    /// while hovered (desktop) or toggled open by tap/click (mobile/touch).
    fn info_badge(ui: &mut egui::Ui, id_key: &str, tooltip: &str) {
        let id = ui.make_persistent_id(("info_tooltip_pin", id_key));
        let mut pinned: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
        let badge_sz = 18.0;
        let (rect, badge_resp) = ui.allocate_exact_size(
            egui::vec2(badge_sz, badge_sz),
            egui::Sense::click(),
        );
        let on_var = get_global_color("onSurfaceVariant");
        let primary = get_global_color("primary");
        let active = pinned || badge_resp.hovered();
        let color = if active { primary } else { on_var.linear_multiply(0.75) };

        if active {
            ui.painter().circle_filled(
                rect.center(),
                badge_sz * 0.5,
                primary.linear_multiply(0.14),
            );
        }
        ui.painter().circle_stroke(
            rect.center(),
            badge_sz * 0.5 - 0.75,
            egui::Stroke::new(1.1_f32, color),
        );
        let galley = ui.painter().layout_no_wrap(
            "?".to_string(),
            egui::FontId::proportional(11.0),
            color,
        );
        ui.painter().galley(
            rect.center() - galley.size() * 0.5,
            galley,
            color,
        );

        if badge_resp.clicked() {
            pinned = !pinned;
            ui.ctx().data_mut(|d| d.insert_temp(id, pinned));
        } else if pinned && ui.input(|i| i.pointer.any_click()) && !badge_resp.hovered() {
            pinned = false;
            ui.ctx().data_mut(|d| d.insert_temp(id, false));
        }

        if badge_resp.hovered() || pinned {
            egui_material3::MaterialTooltip::new(tooltip)
                .position(egui_material3::TooltipPosition::Auto)
                .max_width(260.0)
                .show(ui, rect);
        }
    }

    /// Renders a label with an optional inline `?` info tooltip badge.
    fn label_row(ui: &mut egui::Ui, label: egui::WidgetText, tooltip: Option<&str>) {
        if let Some(tip) = tooltip {
            let key = label.text().to_owned();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let avail = ui.available_width();
                let label_w = (avail - 24.0).max(40.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, 20.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| { ui.add(egui::Label::new(label).wrap()); },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    Self::info_badge(ui, &key, tip);
                });
            });
        } else {
            ui.add(egui::Label::new(label).wrap());
        }
    }

    /// Renders just the label + switch horizontal row.
    /// No spacing, no separator — each public switch variant adds its own suffix.
    fn switch_row(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
    ) -> egui::Response {
        Self::switch_row_with_tooltip(ui, label, value, enabled, None)
    }

    fn switch_row_with_tooltip(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
        tooltip: Option<&str>,
    ) -> egui::Response {
        let label = label.into();
        let key = label.text().to_owned();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let avail    = ui.available_width();
            let switch_w = 52.0;
            let badge_w  = if tooltip.is_some() { 24.0 } else { 0.0 };
            let label_w  = (avail - switch_w - badge_w - 8.0).max(40.0);

            ui.allocate_ui_with_layout(
                egui::vec2(label_w, LIST_TILE_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| { ui.add(egui::Label::new(label).wrap()); },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let resp = ui.add(MaterialSwitch::new(value).enabled(enabled));
                if let Some(tip) = tooltip {
                    Self::info_badge(ui, &key, tip);
                }
                resp
            }).inner
        }).inner
    }

    // ── Public list-tile helpers ──────────────────────────────────────────────

    /// Boolean toggle row: label left-aligned (wrapping), `MaterialSwitch` right.
    /// Ends with a consistent 8dp gap. Returns the Switch `Response`.
    pub fn list_tile_switch(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let resp = Self::switch_row(ui, label, value, enabled);
            ui.add_space(8.0);
            resp
        }).inner
    }

    /// Switch row with a **conditional** hint shown only when `enabled` is false.
    /// Use for capability-dependent settings (e.g. "Unavailable under Wine/Proton").
    /// Hint appears inside the tile before the trailing gap.
    pub fn list_tile_switch_with_hint(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
        hint: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let resp = Self::switch_row(ui, label, value, enabled);
            if !enabled {
                ui.add_space(2.0);
                Self::list_tile_hint(ui, hint);
            }
            ui.add_space(6.0);
            resp
        }).inner
    }

    /// Switch row with a **permanent** description always shown below it.
    /// Use for features that need a static explanatory note regardless of state.
    /// Description appears inside the tile before the trailing gap.
    pub fn list_tile_switch_described(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
        description: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let resp = Self::switch_row(ui, label, value, enabled);
            ui.add_space(2.0);
            Self::list_tile_hint(ui, description);
            ui.add_space(4.0);
            resp
        }).inner
    }

    /// Switch row with a **permanent danger description** always shown below it.
    /// Like `list_tile_switch_described` but the description is rendered in the
    /// `error` color to warn users of a risky or potentially breaking setting.
    pub fn list_tile_switch_described_danger(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
        description: impl Into<egui::WidgetText>,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let resp = Self::switch_row(ui, label, value, enabled);
            ui.add_space(2.0);
            // Render description in error color — shares list_tile_hint's size/wrapping,
            // but uses the danger palette color instead of onSurfaceVariant.
            let color = egui_material3::theme::get_global_color("error");
            let text_str = description.into().text().to_string();
            ui.scope(|ui| {
                ui.visuals_mut().override_text_color = None;
                ui.add(egui::Label::new(
                    egui::RichText::new(text_str).size(11.5).color(color)
                ).wrap());
            });
            ui.add_space(2.0);
            ui.add_space(4.0);
            resp
        }).inner
    }

    /// Boolean toggle row with a hover/tap `?` tooltip.
    pub fn list_tile_switch_tip(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut bool,
        enabled: bool,
        tooltip: &str,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let resp = Self::switch_row_with_tooltip(ui, label, value, enabled, Some(tooltip));
            ui.add_space(8.0);
            resp
        }).inner
    }

    /// Slider row: label on top, full-width `MaterialSlider` + number field below.
    /// Ends with a consistent 8dp gap.
    pub fn list_tile_slider(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        step: f64,
        decimals: usize,
    ) -> egui::Response {
        Self::list_tile_slider_inner(ui, label, value, range, step, decimals, None)
    }

    /// Slider row with a hover/tap `?` tooltip.
    pub fn list_tile_slider_tip(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        step: f64,
        decimals: usize,
        tooltip: &str,
    ) -> egui::Response {
        Self::list_tile_slider_inner(ui, label, value, range, step, decimals, Some(tooltip))
    }

    fn list_tile_slider_inner(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut f32,
        range: std::ops::RangeInclusive<f32>,
        step: f64,
        decimals: usize,
        tooltip: Option<&str>,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            Self::label_row(ui, label, tooltip);
            let r = slider_with_input(ui, value, range, step, decimals);
            ui.add_space(8.0);
            r
        }).inner
    }

    /// Dropdown row: label on top, full-width `MaterialSelect` below.
    /// Width is set to `available_width()` so it always fills the content column.
    pub fn list_tile_combo<T: PartialEq + Copy>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        id_child: impl std::hash::Hash,
        value: &mut T,
        choices: &[(T, &str)],
    ) -> bool {
        Self::list_tile_combo_inner(ui, label, id_child, value, choices, None)
    }

    /// Dropdown row with a hover/tap `?` tooltip.
    pub fn list_tile_combo_tip<T: PartialEq + Copy>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        id_child: impl std::hash::Hash,
        value: &mut T,
        choices: &[(T, &str)],
        tooltip: &str,
    ) -> bool {
        Self::list_tile_combo_inner(ui, label, id_child, value, choices, Some(tooltip))
    }

    fn list_tile_combo_inner<T: PartialEq + Copy>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        id_child: impl std::hash::Hash,
        value: &mut T,
        choices: &[(T, &str)],
        tooltip: Option<&str>,
    ) -> bool {
        let label = label.into();
        if Self::row_filtered(label.text()) { return false; }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            Self::label_row(ui, label, tooltip);
            let avail = ui.available_width();
            ui.data_mut(|d| d.insert_temp(egui::Id::new("grid_control_w"), avail));
            let changed = Gui::run_combo(ui, id_child, value, choices);
            ui.add_space(8.0);
            changed
        }).inner
    }

    /// Text-field row: label on top, full-width `MaterialTextField` below.
    pub fn list_tile_text_field(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut String,
    ) -> egui::Response {
        let label = label.into();
        if Self::row_filtered(label.text()) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            ui.add(egui::Label::new(label).wrap());
            ui.set_max_width(ui.available_width());
            let r = ui.add(MaterialTextField::filled(value));
            ui.add_space(8.0);
            r
        }).inner
    }

    /// Keybind row: label on top, MaterialChip showing key name on left, "Bind" button right.
    /// Automatically handles search filtering and category headers.
    /// Returns true if either the chip or button was clicked.
    pub fn list_tile_keybind(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        key_label: impl AsRef<str>,
        button_text: impl Into<egui::WidgetText>,
    ) -> bool {
        let label = label.into();
        if Self::row_filtered(label.text()) { return false; }
        Self::maybe_draw_category_header(ui);
        let clicked = keybind_row(ui, label, key_label, button_text);
        Self::space(ui, 4.0);
        clicked
    }

    /// Option-slider row: switch inline (enable/disable), then slider below when on.
    /// The whole tile — whether expanded or collapsed — ends with a consistent 8dp gap.
    /// `step`/`decimals` control the slider granularity and number-field precision
    /// (e.g. `(0.1, 1)` for finicky f32 values like shadow biases).
    /// Returns the Switch response so callers can detect the toggle event.
    pub fn list_tile_option_slider<Num: egui::emath::Numeric>(
        ui: &mut egui::Ui,
        label: &str,
        value: &mut Option<Num>,
        range: RangeInclusive<Num>,
        step: f64,
        decimals: usize,
    ) -> egui::Response {
        Self::list_tile_option_slider_inner(ui, label, value, range, step, decimals, None)
    }

    /// Option-slider row with a hover/tap `?` tooltip.
    pub fn list_tile_option_slider_tip<Num: egui::emath::Numeric>(
        ui: &mut egui::Ui,
        label: &str,
        value: &mut Option<Num>,
        range: RangeInclusive<Num>,
        step: f64,
        decimals: usize,
        tooltip: &str,
    ) -> egui::Response {
        Self::list_tile_option_slider_inner(ui, label, value, range, step, decimals, Some(tooltip))
    }

    fn list_tile_option_slider_inner<Num: egui::emath::Numeric>(
        ui: &mut egui::Ui,
        label: &str,
        value: &mut Option<Num>,
        range: RangeInclusive<Num>,
        step: f64,
        decimals: usize,
        tooltip: Option<&str>,
    ) -> egui::Response {
        if Self::row_filtered(label) { return hidden_response(ui); }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let mut checked = value.is_some();
            // Use switch_row (no trailing gap) — the gap belongs at the end of the whole tile.
            let sw_resp = Self::switch_row_with_tooltip(ui, label, &mut checked, true, tooltip);

            if checked && value.is_none() {
                *value = Some(*range.start());
            } else if !checked && value.is_some() {
                *value = None;
            }

            if let Some(num) = value.as_mut() {
                let mut val_f  = num.to_f64() as f32;
                let range_f    = (range.start().to_f64() as f32)..=(range.end().to_f64() as f32);
                if slider_with_input(ui, &mut val_f, range_f, step, decimals).changed() {
                    *num = Num::from_f64(val_f as f64);
                }
            }

            ui.add_space(8.0);
            sw_resp
        }).inner
    }

    /// Button row: single full-width filled tonal button.
    /// Returns `true` if the button was clicked.
    pub fn list_tile_button(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
    ) -> bool {
        let label = label.into();
        if Self::row_filtered(label.text()) { return false; }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let clicked = ui.add(
                MaterialButton::filled_tonal(label)
                    .min_size(egui::vec2(ui.available_width(), LIST_TILE_H))
            ).clicked();

            ui.add_space(2.0);
            clicked
        }).inner
    }

    /// Split action button row: label left-aligned (wrapping), filled tonal button right.
    /// Returns `true` if the button was clicked.
    pub fn list_tile_action_button(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        btn_label: impl Into<egui::WidgetText>,
    ) -> bool {
        let label = label.into();
        if Self::row_filtered(label.text()) { return false; }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let clicked = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let avail   = ui.available_width();
                let btn_w   = 80.0_f32;
                let label_w = (avail - btn_w - 8.0).max(40.0);

                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, LIST_TILE_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| { ui.add(egui::Label::new(label).wrap()); },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(MaterialButton::filled_tonal(btn_label)).clicked()
                }).inner
            }).inner;

            ui.add_space(2.0);
            clicked
        }).inner
    }

    /// Danger button row: single full-width error button.
    /// Returns `true` if the button was clicked.
    pub fn list_tile_button_danger(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
    ) -> bool {
        let label = label.into();
        if Self::row_filtered(label.text()) { return false; }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let clicked = ui.add(
                MaterialButton::filled(label)
                    .fill(get_global_color("error"))
                    .text_color(get_global_color("onError"))
                    .min_size(egui::vec2(ui.available_width(), LIST_TILE_H))
            ).clicked();

            ui.add_space(2.0);
            clicked
        }).inner
    }

    /// Info row: label left, value right. Ends with a consistent 8dp gap.
    pub fn list_tile_info(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: impl Into<egui::WidgetText>,
    ) {
        let label = label.into();
        if Self::row_filtered(label.text()) { return; }
        Self::maybe_draw_category_header(ui);
        ui.vertical(|ui| {
            let value: egui::WidgetText = value.into();
            // Measure value text so label column gets all remaining space.
            let val_str = value.text().to_string();
            let val_galley = ui.painter().layout_no_wrap(
                val_str,
                ui.style().text_styles[&egui::TextStyle::Body].clone(),
                egui::Color32::WHITE,
            );
            let val_w   = (val_galley.size().x + 16.0).max(40.0);
            let avail   = ui.available_width();
            let label_w = (avail - val_w - 8.0).max(40.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, LIST_TILE_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| { ui.add(egui::Label::new(label).wrap()); },
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(value).wrap());
                });
            });

            ui.add_space(8.0);
        });
    }

    /// String-select row: label on top, full-width outlined `MaterialSelect` below.
    /// Identical style to `list_tile_combo` but works with `&[String]` options
    /// instead of the generic `&[(T, &str)]`.
    pub fn list_tile_string_select(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        id_salt: impl std::hash::Hash,
        current: &mut String,
        options: &[String],
    ) {
        let label = label.into();
        if Self::row_filtered(label.text()) { return; }
        Self::maybe_draw_category_header(ui);
        ui.add(egui::Label::new(label).wrap());
        let avail = ui.available_width();
        ui.data_mut(|d| d.insert_temp(egui::Id::new("grid_control_w"), avail));
        let mut sel = options.iter().position(|o| o == current);
        let mut select = MaterialSelect::new(&mut sel)
            .variant(SelectVariant::Outlined)
            .placeholder(current.as_str())
            .width(avail)
            .small();
        for (i, o) in options.iter().enumerate() { select = select.option(i, o); }
        if ui.push_id(id_salt, |ui| ui.add(select)).inner.changed() {
            if let Some(i) = sel { *current = options[i].clone(); }
        }
        ui.add_space(8.0);
    }

    /// Number-field row: label on top, full-width `MaterialNumberField` below.
    /// `suffix` is optional (e.g. `"ms"`, `"w"`, `"h"`).
    pub fn list_tile_number<Num: egui::emath::Numeric>(
        ui: &mut egui::Ui,
        label: impl Into<egui::WidgetText>,
        value: &mut Num,
        range: std::ops::RangeInclusive<Num>,
        speed: f64,
        suffix: Option<&str>,
    ) {
        let label = label.into();
        if Self::row_filtered(label.text()) { return; }
        Self::maybe_draw_category_header(ui);
        ui.add(egui::Label::new(label).wrap());
        ui.add({
            let mut field = MaterialNumberField::filled(value)
                .range(range)
                .speed(speed);
            if Num::INTEGRAL {
                field = field.decimals(0);
            }
            if let Some(s) = suffix {
                field = field.suffix(s);
            }
            field
        });
        ui.add_space(8.0);
    }

    /// Supporting text row — rendered below a setting like the body text in
    /// an Android settings app. 11.5sp, `onSurfaceVariant` color.
    /// Used standalone or as a building block inside `list_tile_switch_with_hint`
    /// / `list_tile_switch_described`. No trailing separator — the containing
    /// tile method is responsible for the trailing gap.
    pub fn list_tile_hint(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
        let color = egui_material3::theme::get_global_color("onSurfaceVariant");
        let text_str = text.into().text().to_string();
        // Clear override_text_color so the explicit RichText color always wins
        // even when the parent tab sets override_text_color = onSurfaceVariant.
        ui.scope(|ui| {
            ui.visuals_mut().override_text_color = None;
            ui.add(egui::Label::new(
                egui::RichText::new(text_str)
                    .size(11.5)
                    .color(color)
            ).wrap());
        });
        ui.add_space(2.0);
    }

}
