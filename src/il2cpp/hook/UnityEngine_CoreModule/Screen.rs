use crate::il2cpp::{api::il2cpp_resolve_icall, types::*};

#[cfg(target_os = "android")]
use crate::il2cpp::symbols::get_method_addr;

#[cfg(target_os = "android")]
def_method_wrapper_fn!(get_orientation, GET_ORIENTATION_ADDR, ScreenOrientation,);

#[cfg(target_os = "windows")]
use crate::{core::Hachimi, il2cpp::symbols::{get_method, get_method_addr}};
#[cfg(target_os = "windows")]
use std::ffi::CStr;

#[cfg(target_os = "windows")]
fn resolve_screen_method(class: *mut Il2CppClass, primary: &CStr, fallback: &CStr) -> usize {
    if let Ok(method) = get_method(class, primary, 0) {
        unsafe { (*method).methodPointer }
    } else if let Ok(method) = get_method(class, fallback, 0) {
        info!(
            "Using fallback method name UnityEngine.Screen::{} for {}",
            fallback.to_str().unwrap_or("<invalid>"),
            primary.to_str().unwrap_or("<invalid>")
        );
        unsafe { (*method).methodPointer }
    } else {
        warn!(
            "UnityEngine.Screen method not found: {} or {}",
            primary.to_str().unwrap_or("<invalid>"),
            fallback.to_str().unwrap_or("<invalid>")
        );
        0
    }
}

#[cfg(target_os = "windows")]
use crate::core::utils::scale_to_aspect_ratio;

#[cfg(target_os = "windows")]
static mut GET_CURRENTRESOLUTION_ADDR: usize = 0;
#[cfg(target_os = "windows")]
impl_addr_wrapper_fn!(get_currentResolution, GET_CURRENTRESOLUTION_ADDR, Resolution,);

#[cfg(target_os = "windows")]
static mut GET_WIDTH_ADDR: usize = 0;
#[cfg(target_os = "windows")]
impl_addr_wrapper_fn!(get_width, GET_WIDTH_ADDR, i32,);

#[cfg(target_os = "windows")]
static mut GET_HEIGHT_ADDR: usize = 0;
#[cfg(target_os = "windows")]
impl_addr_wrapper_fn!(get_height, GET_HEIGHT_ADDR, i32,);

#[cfg(target_os = "windows")]
static mut GET_FULLSCREEN_ADDR: usize = 0;
#[cfg(target_os = "windows")]
impl_addr_wrapper_fn!(get_fullScreen, GET_FULLSCREEN_ADDR, bool,);

#[cfg(target_os = "windows")]
pub fn apply_auto_full_screen(mut width: i32, mut height: i32) -> bool {
    let windows_config = &Hachimi::instance().config.load().windows;
    let preferred_res = &windows_config.full_screen_res;
    let (preferred_width, preferred_height) = if preferred_res.width > 0 && preferred_res.height > 0 {
        (preferred_res.width, preferred_res.height)
    }
    else {
        let res = get_currentResolution();
        (res.width, res.height)
    };

    if width > 0 && height > 0 && (width > height) == (preferred_width > preferred_height) {
        let aspect_ratio = width as f32 / height as f32;
        (width, height) = scale_to_aspect_ratio((preferred_width, preferred_height), aspect_ratio, false)
    }
    else {
        return false;
    }

    let full_screen_mode = windows_config.full_screen_mode as i32;
    let preferred_refresh_rate = RefreshRate {
        numerator: preferred_res.refresh_rate as u32,
        denominator: 1
    };
    get_orig_fn!(SetResolution_Injected, SetResolutionInjectedFn)(width, height, full_screen_mode, &preferred_refresh_rate);

    true
}

#[cfg(target_os = "windows")]
type SetResolutionInjectedFn = extern "C" fn(width: i32, height: i32, fullscreen_mode: i32, preferred_refresh_rate: *const RefreshRate);
#[cfg(target_os = "windows")]
extern "C" fn SetResolution_Injected(width: i32, height: i32, full_screen_mode: i32, preferred_refresh_rate: *const RefreshRate) {
    let windows_config = &Hachimi::instance().config.load().windows;
    crate::core::utils::size_trace::event_msg("SetResolution", &format!(
        "{}x{} fsm={} freeform={} auto_fs={}",
        width, height, full_screen_mode, windows_config.freeform_window, windows_config.auto_full_screen
    ));

    if windows_config.freeform_window {
        crate::il2cpp::hook::umamusume::StandaloneWindowResize::set_is_prevent_reshape(true);
        return;
    }

    if windows_config.auto_full_screen {
        if apply_auto_full_screen(width, height) {
            // Re-apply topmost after auto-fullscreen resolution change
            re_apply_topmost();
            return;
        }
    }

    get_orig_fn!(SetResolution_Injected, SetResolutionInjectedFn)(width, height, full_screen_mode, preferred_refresh_rate);
    crate::core::utils::size_trace::event_msg("SetResolution.orig", &format!(
        "{}x{} fsm={}", width, height, full_screen_mode
    ));

    // Re-apply topmost after any resolution/orientation change.
    // Windows resets the Z-order when the game transitions between portrait
    // and landscape (stories, lives, races), losing the "stay on top" state.
    re_apply_topmost();
}

#[cfg(target_os = "windows")]
// Directly invokes the original SetResolution_Injected icall, bypassing the
// freeform/auto-fullscreen hooks above. Used by the freeform Alt+Enter toggle.
pub fn set_resolution_direct(width: i32, height: i32, fullscreen_mode: i32, preferred_refresh_rate: *const RefreshRate) {
    get_orig_fn!(SetResolution_Injected, SetResolutionInjectedFn)(width, height, fullscreen_mode, preferred_refresh_rate);
}

#[cfg(target_os = "windows")]
type RequestOrientationFn = extern "C" fn(orientation: ScreenOrientation);
#[cfg(target_os = "windows")]
extern "C" fn RequestOrientation(orientation: ScreenOrientation) {
    crate::core::utils::size_trace::event_msg("RequestOrientation", &format!(
        "orientation={} freeform={}",
        orientation as i32, Hachimi::instance().config.load().windows.freeform_window
    ));

    if Hachimi::instance().config.load().windows.freeform_window {
        return;
    }

    get_orig_fn!(RequestOrientation, RequestOrientationFn)(orientation);
}

#[cfg(target_os = "windows")]
fn re_apply_topmost() {
    let hachimi = Hachimi::instance();
    if hachimi.window_always_on_top.load(std::sync::atomic::Ordering::Relaxed) {
        let hwnd = crate::windows::wnd_hook::get_target_hwnd();
        if !hwnd.0.is_null() {
            unsafe { _ = crate::windows::utils::set_window_topmost(hwnd, true); }
        }
    }
}

static mut SET_SLEEPTIMEOUT_ADDR: usize = 0;

#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicI32, Ordering};
#[cfg(target_os = "android")]
static LAST_GAME_SLEEPTIMEOUT: AtomicI32 = AtomicI32::new(-2); // default to SystemDefault (-2)

#[cfg(target_os = "android")]
type SetSleepTimeoutFn = extern "C" fn(value: i32);

#[cfg(target_os = "android")]
extern "C" fn set_sleepTimeout_hook(value: i32) {
    LAST_GAME_SLEEPTIMEOUT.store(value, Ordering::Relaxed);
    let keep_screen_on = crate::android::hachimi_impl::is_keep_screen_on();
    let value = if keep_screen_on { -1 } else { value };
    get_orig_fn!(set_sleepTimeout_hook, SetSleepTimeoutFn)(value);
}

pub fn set_screen_timeout_disabled(disabled: bool) {
    #[cfg(target_os = "android")]
    let value = if disabled { -1 } else { LAST_GAME_SLEEPTIMEOUT.load(Ordering::Relaxed) };
    #[cfg(not(target_os = "android"))]
    let value = if disabled { -1 } else { -2 };
    unsafe {
        if SET_SLEEPTIMEOUT_ADDR != 0 {
            let set_timeout: extern "C" fn(i32) = std::mem::transmute(SET_SLEEPTIMEOUT_ADDR);
            set_timeout(value);
            info!("[Screen] sleepTimeout set to {} (disabled={})", value, disabled);
        } else {
            warn!("[Screen] set_sleepTimeout address is not resolved, cannot update sleepTimeout");
        }
    }
}

pub static mut GET_SAFEAREA_METHOD: *const crate::il2cpp::types::MethodInfo = std::ptr::null();
pub fn get_safeArea() -> Option<Rect_t> {
    unsafe {
        if GET_SAFEAREA_METHOD.is_null() {
            return None;
        }
        // Disable GC for the duration of the invoke. get_safeArea() is called from
        // the render/GL thread (not the IL2CPP-managed thread), so a GC Stop-the-World
        // that fires concurrently will cause IL2CPP to abort() the process.
        crate::il2cpp::api::il2cpp_gc_disable();
        let mut exc: *mut crate::il2cpp::types::Il2CppException = std::ptr::null_mut();
        let result_obj = crate::il2cpp::api::il2cpp_runtime_invoke(
            GET_SAFEAREA_METHOD,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut exc,
        );
        crate::il2cpp::api::il2cpp_gc_enable();
        if !exc.is_null() || result_obj.is_null() {
            return None;
        }
        let unboxed_ptr = crate::il2cpp::api::il2cpp_object_unbox(result_obj) as *const Rect_t;
        Some(std::ptr::read(unboxed_ptr))
    }
}

#[cfg(target_os = "windows")]
type GetWidthFn = extern "C" fn() -> i32;
#[cfg(target_os = "windows")]
extern "C" fn get_Width() -> i32 {
    if let Some((width, _)) = crate::windows::utils::get_scaling_res() {
        crate::core::utils::size_trace::event_msg("Screen.get_Width", &format!("scaling_res w={}", width));
        return width;
    }

    let orig = get_orig_fn!(get_Width, GetWidthFn)();
    crate::core::utils::size_trace::event_msg("Screen.get_Width", &format!("orig w={}", orig));
    orig
}

#[cfg(target_os = "windows")]
pub fn get_Width_orig() -> i32 {
    get_orig_fn!(get_Width, GetWidthFn)()
}

#[cfg(target_os = "windows")]
type GetHeightFn = extern "C" fn() -> i32;
#[cfg(target_os = "windows")]
extern "C" fn get_Height() -> i32 {
    if let Some((_, height)) = crate::windows::utils::get_scaling_res() {
        crate::core::utils::size_trace::event_msg("Screen.get_Height", &format!("scaling_res h={}", height));
        return height;
    }
    let orig = get_orig_fn!(get_Height, GetHeightFn)();
    crate::core::utils::size_trace::event_msg("Screen.get_Height", &format!("orig h={}", orig));
    orig
}

#[cfg(target_os = "windows")]
pub fn get_Height_orig() -> i32 {
    get_orig_fn!(get_Height, GetHeightFn)()
}

pub fn init(UnityEngine_CoreModule: *const Il2CppImage) {
    get_class_or_return!(UnityEngine_CoreModule, UnityEngine, Screen);
    let _ = Screen;

    #[cfg(target_os = "windows")]
    {
        let SetResolution_Injected_addr = il2cpp_resolve_icall(
            c"UnityEngine.Screen::SetResolution_Injected(System.Int32,System.Int32,\
            UnityEngine.FullScreenMode,UnityEngine.RefreshRate)".as_ptr()
        );

        new_hook!(SetResolution_Injected_addr, SetResolution_Injected);

        let RequestOrientation_addr = il2cpp_resolve_icall(c"UnityEngine.Screen::RequestOrientation()".as_ptr());
        new_hook!(RequestOrientation_addr, RequestOrientation);

        let get_Width_addr = resolve_screen_method(Screen, c"get_Width", c"get_width");
        let get_Height_addr = resolve_screen_method(Screen, c"get_Height", c"get_height");

        new_hook!(get_Width_addr, get_Width);
        new_hook!(get_Height_addr, get_Height);
    }

    unsafe {
        #[cfg(target_os = "windows")]
        {
            GET_CURRENTRESOLUTION_ADDR = get_method_addr(Screen, c"get_currentResolution", 0);
            GET_WIDTH_ADDR = il2cpp_resolve_icall(c"UnityEngine.Screen::get_width()".as_ptr());
            GET_HEIGHT_ADDR = il2cpp_resolve_icall(c"UnityEngine.Screen::get_height()".as_ptr());
            GET_FULLSCREEN_ADDR =il2cpp_resolve_icall(c"UnityEngine.Screen::get_fullScreen()".as_ptr());
        }

        SET_SLEEPTIMEOUT_ADDR = il2cpp_resolve_icall(c"UnityEngine.Screen::set_sleepTimeout(System.Int32)".as_ptr());
        if SET_SLEEPTIMEOUT_ADDR == 0 {
            SET_SLEEPTIMEOUT_ADDR = il2cpp_resolve_icall(c"UnityEngine.Screen::set_sleepTimeout".as_ptr());
        }

        #[cfg(target_os = "android")]
        {
            GET_ORIENTATION_ADDR = get_method_addr(Screen, c"get_orientation", 0);
            if SET_SLEEPTIMEOUT_ADDR != 0 {
                new_hook!(SET_SLEEPTIMEOUT_ADDR, set_sleepTimeout_hook);
            }
        }

        if let Ok(method) = crate::il2cpp::symbols::get_method(Screen, c"get_safeArea", 0) {
            GET_SAFEAREA_METHOD = method;
            info!("UnityEngine.Screen::get_safeArea method resolved successfully");
        } else {
            warn!("Failed to resolve UnityEngine.Screen::get_safeArea");
        }
    }
}