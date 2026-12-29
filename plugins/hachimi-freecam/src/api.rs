use std::ffi::{c_char, c_void, CStr, CString};
use once_cell::sync::OnceCell;

pub type GetApiFn = extern "C" fn(name: *const c_char) -> *mut c_void;
pub type GameInitializedCallback = unsafe extern "C" fn(userdata: *mut c_void);
pub type GuiMenuSectionCallback = extern "C" fn(ui: *mut c_void, userdata: *mut c_void);
pub type InputEventCallback =
    unsafe extern "C" fn(event_type: i32, event_ptr: *mut c_void, userdata: *mut c_void) -> bool;

#[repr(i32)]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum InitResult {
    Error = 0,
    Ok = 1,
}

pub struct Api {
    pub hachimi_register_on_game_initialized:
        unsafe extern "C" fn(Option<GameInitializedCallback>, *mut c_void) -> bool,
    pub hachimi_register_input_callback:
        Option<unsafe extern "C" fn(Option<InputEventCallback>, *mut c_void) -> bool>,
    pub hachimi_get_data_path: unsafe extern "C" fn() -> *const c_char,
    pub log: unsafe extern "C" fn(i32, *const c_char, *const c_char),
    pub gui_register_menu_section:
        unsafe extern "C" fn(Option<GuiMenuSectionCallback>, *mut c_void) -> bool,
    pub gui_ui_heading: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    pub gui_ui_label: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
    pub gui_ui_checkbox: unsafe extern "C" fn(*mut c_void, *const c_char, *mut bool) -> bool,
    pub gui_ui_slider_f32:
        Option<unsafe extern "C" fn(*mut c_void, *mut f32, f32, f32, f32, usize) -> bool>,
}

static API: OnceCell<Api> = OnceCell::new();

macro_rules! load_fn {
    ($get_api:expr, $name:literal, $ty:ty) => {{
        let ptr = $get_api(concat!($name, "\0").as_ptr() as *const c_char);
        if ptr.is_null() {
            return None;
        }
        unsafe { std::mem::transmute::<*mut c_void, $ty>(ptr) }
    }};
}

macro_rules! load_opt_fn {
    ($get_api:expr, $name:literal, $ty:ty) => {{
        let ptr = $get_api(concat!($name, "\0").as_ptr() as *const c_char);
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute::<*mut c_void, $ty>(ptr) })
        }
    }};
}

#[allow(clippy::missing_transmute_annotations)]
pub fn init(get_api: GetApiFn) -> Option<&'static Api> {
    let api = Api {
        hachimi_register_on_game_initialized: load_fn!(get_api, "hachimi_register_on_game_initialized", _),
        hachimi_register_input_callback: load_opt_fn!(get_api, "hachimi_register_input_callback", _),
        hachimi_get_data_path: load_fn!(get_api, "hachimi_get_data_path", _),
        log: load_fn!(get_api, "log", _),
        gui_register_menu_section: load_fn!(get_api, "gui_register_menu_section", _),
        gui_ui_heading: load_fn!(get_api, "gui_ui_heading", _),
        gui_ui_label: load_fn!(get_api, "gui_ui_label", _),
        gui_ui_checkbox: load_fn!(get_api, "gui_ui_checkbox", _),
        gui_ui_slider_f32: load_opt_fn!(get_api, "gui_ui_slider_f32", _),
    };
    let _ = API.set(api);
    API.get()
}

pub fn get() -> Option<&'static Api> {
    API.get()
}

pub fn log_info(msg: &str) {
    if let Some(api) = get() {
        if let (Ok(target), Ok(m)) = (CString::new("hachimi_freecam"), CString::new(msg)) {
            unsafe { (api.log)(3, target.as_ptr(), m.as_ptr()) };
        }
    }
}

pub fn data_dir() -> Option<std::path::PathBuf> {
    let api = get()?;
    let ptr = unsafe { (api.hachimi_get_data_path)() };
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_str().ok()?;
    Some(std::path::PathBuf::from(s))
}
