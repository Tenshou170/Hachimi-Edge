use crate::core::gui::config::ConfigEditor;

pub mod general;
pub mod graphics;
pub mod gameplay;
pub mod advanced;

pub(crate) fn collapsible_section(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: impl Into<String>,
    default_open: bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    // During search filtering, skip collapsing so matching rows are always visible.
    if ConfigEditor::is_searching() {
        add_contents(ui);
        return;
    }

    let id = ui.make_persistent_id(id_salt);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let cr = egui_material3::theme::get_global_corner_radius().unwrap_or(12.0);
    let fill = egui_material3::theme::get_global_color("surfaceContainerLow");
    let primary = egui_material3::theme::get_global_color("primary");
    let outline = egui_material3::theme::get_global_color("outlineVariant");
    let title = title.into();

    egui::Frame::NONE
        .fill(fill)
        .corner_radius(cr)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let header_h = 34.0;
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), header_h),
                egui::Sense::click(),
            );
            if resp.clicked() {
                state.toggle(ui);
            }
            if resp.hovered() {
                let hover = egui_material3::theme::get_global_color("onSurface")
                    .linear_multiply(0.06);
                ui.painter().rect_filled(rect.expand2(egui::vec2(6.0, 2.0)), (cr - 4.0).max(4.0), hover);
            }

            let galley = ui.painter().layout_no_wrap(
                title,
                egui::FontId::proportional(14.0),
                primary,
            );
            ui.painter().galley(
                egui::pos2(rect.min.x + 2.0, rect.center().y - galley.size().y * 0.5),
                galley,
                primary,
            );

            // Crisp vector chevron (avoids missing glyph issues across fonts)
            let c = egui::pos2(rect.max.x - 10.0, rect.center().y);
            let s = 4.5;
            let stroke = egui::Stroke::new(1.8_f32, primary);
            let pts = if state.is_open() {
                [
                    egui::pos2(c.x - s, c.y - s * 0.45),
                    egui::pos2(c.x, c.y + s * 0.55),
                    egui::pos2(c.x + s, c.y - s * 0.45),
                ]
            } else {
                [
                    egui::pos2(c.x - s * 0.45, c.y - s),
                    egui::pos2(c.x + s * 0.55, c.y),
                    egui::pos2(c.x - s * 0.45, c.y + s),
                ]
            };
            ui.painter().line_segment([pts[0], pts[1]], stroke);
            ui.painter().line_segment([pts[1], pts[2]], stroke);

            if state.is_open() {
                ui.add_space(2.0);
                let y = ui.cursor().top();
                ui.painter().line_segment(
                    [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                    egui::Stroke::new(1.0_f32, outline.linear_multiply(0.5)),
                );
                ui.add_space(8.0);
                add_contents(ui);
            }
        });
    state.store(ui.ctx());
    ui.add_space(8.0);
}
