mod api;

use std::ffi::{c_char, c_void};
use std::sync::Mutex;

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

use api::{GetApiFn, InitResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FreeCamConfig {
    pub enabled: bool,
    pub move_speed: f32,
    pub fov: f32,
    pub mouse_sensitivity: f32,
}

impl Default for FreeCamConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            move_speed: 1.0,
            fov: 60.0,
            mouse_sensitivity: 1.0,
        }
    }
}

static CONFIG: Lazy<Mutex<FreeCamConfig>> = Lazy::new(|| Mutex::new(FreeCamConfig::default()));

fn config_path() -> Option<std::path::PathBuf> {
    api::data_dir().map(|d| d.join("hachimi_freecam.json"))
}

fn load_config() {
    let Some(path) = config_path() else {
        return;
    };
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(cfg) = serde_json::from_str::<FreeCamConfig>(&text) {
            if let Ok(mut guard) = CONFIG.lock() {
                *guard = cfg;
            }
        }
    }
}

fn save_config(cfg: &FreeCamConfig) {
    let Some(path) = config_path() else {
        return;
    };
    if let Ok(text) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(path, text);
    }
}

unsafe extern "C" fn on_game_initialized(_userdata: *mut c_void) {
    load_config();
    api::log_info("hachimi-freecam initialized");
}

unsafe extern "C" fn on_input_event(
    _event_type: i32,
    _event_ptr: *mut c_void,
    _userdata: *mut c_void,
) -> bool {
    false
}

extern "C" fn draw_menu_section(ui: *mut c_void, _userdata: *mut c_void) {
    let Some(api) = api::get() else {
        return;
    };
    unsafe {
        (api.gui_ui_heading)(ui, c"Free Camera".as_ptr() as *const c_char);
        if let Ok(mut cfg) = CONFIG.lock() {
            let mut changed = false;
            changed |= (api.gui_ui_checkbox)(
                ui,
                c"Enable Free Camera".as_ptr() as *const c_char,
                &mut cfg.enabled,
            );
            if let Some(slider_f32) = api.gui_ui_slider_f32 {
                (api.gui_ui_label)(ui, c"Move Speed".as_ptr() as *const c_char);
                changed |= slider_f32(ui, &mut cfg.move_speed, 0.1, 10.0, 0.1, 1);
                (api.gui_ui_label)(ui, c"FOV".as_ptr() as *const c_char);
                changed |= slider_f32(ui, &mut cfg.fov, 10.0, 140.0, 1.0, 0);
                (api.gui_ui_label)(ui, c"Mouse Sensitivity".as_ptr() as *const c_char);
                changed |= slider_f32(ui, &mut cfg.mouse_sensitivity, 0.1, 5.0, 0.1, 1);
            }
            if changed {
                save_config(&cfg);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn hachimi_init_v3(get_api: GetApiFn, version: i32) -> InitResult {
    if version < 4 {
        return InitResult::Error;
    }
    let Some(api) = api::init(get_api) else {
        return InitResult::Error;
    };
    unsafe {
        (api.hachimi_register_on_game_initialized)(Some(on_game_initialized), std::ptr::null_mut());
        if let Some(reg_input) = api.hachimi_register_input_callback {
            reg_input(Some(on_input_event), std::ptr::null_mut());
        }
        (api.gui_register_menu_section)(Some(draw_menu_section), std::ptr::null_mut());
    }
    api::log_info("hachimi-freecam plugin loaded");
    InitResult::Ok
}
