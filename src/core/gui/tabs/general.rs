use crate::core::gui::config::ConfigEditor;
#[allow(unused_imports)]
use crate::core::gui::utils::LIST_TILE_H;
use crate::core::gui::Gui;
use crate::core::gui::dialogs::SimpleOkDialog;
use crate::core::gui::windows::theme::ThemeEditorWindow;
use crate::core::hachimi::*;
#[allow(unused_imports)]
use egui_material3::{MaterialButton, MaterialSwitch};
use rust_i18n::t;
use std::thread;


pub fn render(editor: &ConfigEditor, config: &mut crate::core::hachimi::Config, ui: &mut egui::Ui) {

    let lang_changed = ConfigEditor::list_tile_combo(
        ui, t!("config_editor.language"), "language", &mut config.language, Language::CHOICES,
    );
    if lang_changed { config.language.set_locale(); }

    if ConfigEditor::list_tile_switch(ui, t!("config_editor.disable_overlay"), &mut config.disable_gui, true)
        .clicked() && config.disable_gui
    {
        thread::spawn(|| {
            Gui::instance().unwrap().lock().unwrap_or_else(|e| e.into_inner())
                .show_window(Box::new(SimpleOkDialog::new(
                    &t!("warning"), &t!("config_editor.disable_overlay_warning"), || {},
                )));
        });
    }

    ConfigEditor::list_tile_slider(ui, t!("config_editor.gui_scale"), &mut config.gui_scale, 0.25..=2.0, 0.05, 2);

    #[cfg(target_os = "android")]
    {
        ConfigEditor::list_tile_switch(ui, t!("config_editor.gui_landscape_ratio"),
            &mut config.android.enable_gui_landscape_ratio, true);
        if config.android.enable_gui_landscape_ratio {
            ConfigEditor::list_tile_slider(ui, "", &mut config.android.gui_landscape_ratio, 0.25..=2.0, 0.05, 2);
        }
    }

    #[cfg(target_os = "windows")]
    {
        ConfigEditor::list_tile_switch(ui, t!("config_editor.gui_landscape_ratio"),
            &mut config.windows.enable_gui_landscape_ratio, true);
        if config.windows.enable_gui_landscape_ratio {
            ConfigEditor::list_tile_slider(ui, "", &mut config.windows.gui_landscape_ratio, 0.25..=2.0, 0.05, 2);
        }
    }

    // Hotkey: setting name on top, chip + "Bind" button on the row below.
    // Uses the unified Set Keybind dialog (same capture path on both platforms).
    // Hidden on touch-only Android devices: no way to press a keybind without
    // a hardware keyboard or gamepad.
    #[cfg(target_os = "android")]
    let show_keybind = crate::android::utils::has_hardware_input_device();
    #[cfg(target_os = "windows")]
    let show_keybind = true;
    if show_keybind {
        #[cfg(target_os = "windows")]
        let key_label = crate::windows::utils::vk_to_display_label(config.windows.menu_open_key);
        #[cfg(target_os = "android")]
        let key_label =
            crate::android::gui_impl::keymap::keycode_display_label(config.android.menu_open_key);

        if ConfigEditor::list_tile_keybind(ui, t!("config_editor.menu_open_key"), key_label, t!("bind_key")) {
            editor.open_keybind_window(|config, raw| {
                #[cfg(target_os = "windows")]
                { config.windows.menu_open_key = raw; }
                #[cfg(target_os = "android")]
                { config.android.menu_open_key = raw; }
            });
        }
    }

    #[cfg(target_os = "android")]
    {
        if config.android.force_orientation_mode
            == crate::il2cpp::types::ScreenOrientation_LandscapeLeft
        {
            if ConfigEditor::list_tile_button(ui, t!("config_editor.recommended_ui_scale")) {
                config.ui_scale = 0.6;
                crate::core::gui::request_notification(
                    crate::core::gui::NotificationRequest::Custom(
                        t!("notification.recommended_ui_scale_applied").to_string(),
                    ),
                );
            }
        }
    }

    if ConfigEditor::list_tile_action_button(ui, t!("theme_editor.title"), t!("open")) {
        thread::spawn(|| {
            Gui::instance().unwrap().lock().unwrap_or_else(|e| e.into_inner())
                .show_window(Box::new(ThemeEditorWindow::new()));
        });
    }
}
