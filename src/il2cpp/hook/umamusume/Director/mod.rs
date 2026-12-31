use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

use crate::{
    core::{
        capabilities::{self, Capability},
        game::Region,
        Hachimi,
    },
    il2cpp::{
        ext::StringExt,
        hook::{
            UnityEngine_CoreModule::Camera,
            umamusume::Director::LiveLoadSettings::{CharacterInfo, RaceInfo},
        },
        sql,
        symbols::{
            Array, IList, SingletonLike, get_assembly_image, get_class, get_field_from_name,
            get_field_from_name_opt, get_field_value, get_method_addr, get_method_addr_opt,
            set_field_value,
        },
        types::*,
    },
};

#[cfg(target_os = "android")]
use crate::il2cpp::hook::umamusume::Screen;
#[cfg(target_os = "android")]
const ScreenOrientation_LandscapeLeft: i32 = 3;

pub mod LiveLoadSettings;

static mut CLASS: *mut Il2CppClass = null_mut();
static ACTIVE_DIRECTOR: AtomicUsize = AtomicUsize::new(0);
static IS_LIVE_PAUSED: AtomicBool = AtomicBool::new(false);
static IS_LIVE_SCENE: AtomicBool = AtomicBool::new(false);
static IS_LIVE_PLAY_STATE: AtomicBool = AtomicBool::new(false);
static CURRENT_SONG_ID: AtomicI32 = AtomicI32::new(0);

// Gallop.Live.Director.State enum (verified on both Steam and Android dumps)
pub const STATE_LIVE_PLAY: i32 = 6;

static mut _STATE_FIELD: *mut FieldInfo = null_mut();
static mut _LIVECURRENTTIME_FIELD: *mut FieldInfo = null_mut();
static mut _TRAINERCAMERAFOVRATE_FIELD: *mut FieldInfo = null_mut();
static mut _TRAINERCAMERATARGETCAMERA_FIELD: *mut FieldInfo = null_mut();
static mut IS_DESTROYED_FIELD: *mut FieldInfo = null_mut();

pub fn get__liveCurrentTime(this: *mut Il2CppObject) -> f32 {
    unsafe { get_field_value(this, _LIVECURRENTTIME_FIELD) }
}
pub fn set__liveCurrentTime(this: *mut Il2CppObject, value: f32) {
    unsafe { set_field_value(this, _LIVECURRENTTIME_FIELD, &value) }
}

pub fn get__trainerCameraFovRate(this: *mut Il2CppObject) -> f32 {
    unsafe {
        if _TRAINERCAMERAFOVRATE_FIELD.is_null() {
            1.0
        } else {
            get_field_value(this, _TRAINERCAMERAFOVRATE_FIELD)
        }
    }
}
pub fn set__trainerCameraFovRate(this: *mut Il2CppObject, value: f32) {
    unsafe {
        if !_TRAINERCAMERAFOVRATE_FIELD.is_null() {
            set_field_value(this, _TRAINERCAMERAFOVRATE_FIELD, &value)
        }
    }
}

pub fn get__trainerCameraTargetCamera(this: *mut Il2CppObject) -> *mut Il2CppObject {
    unsafe {
        if _TRAINERCAMERATARGETCAMERA_FIELD.is_null() {
            null_mut()
        } else {
            get_field_value(this, _TRAINERCAMERATARGETCAMERA_FIELD)
        }
    }
}

fn get__isDestroyed(this: *mut Il2CppObject) -> bool {
    unsafe {
        if IS_DESTROYED_FIELD.is_null() {
            false
        } else {
            get_field_value(this, IS_DESTROYED_FIELD)
        }
    }
}

pub fn is_live_paused() -> bool {
    IS_LIVE_PAUSED.load(Ordering::Acquire)
}

pub fn is_live_scene() -> bool {
    IS_LIVE_SCENE.load(Ordering::Acquire)
}

pub fn is_live_play_state(this: *mut Il2CppObject) -> bool {
    if this.is_null() {
        return false;
    }
    unsafe {
        if _STATE_FIELD.is_null() {
            true
        } else {
            get_field_value::<i32>(this, _STATE_FIELD) == STATE_LIVE_PLAY
        }
    }
}

pub fn is_live_playing() -> bool {
    IS_LIVE_SCENE.load(Ordering::Acquire)
        && IS_LIVE_PLAY_STATE.load(Ordering::Acquire)
        && !instance().is_null()
}

pub fn class() -> *mut Il2CppClass {
    unsafe { CLASS }
}

pub fn instance() -> *mut Il2CppObject {
    let class = unsafe { CLASS };
    if class.is_null() {
        return null_mut();
    }
    let Some(singleton) = SingletonLike::new(class) else {
        return null_mut();
    };
    let inst = singleton.instance();
    if !inst.is_null() && !get__isDestroyed(inst) {
        inst
    } else {
        null_mut()
    }
}

pub fn clear_active() {
    ACTIVE_DIRECTOR.store(0, Ordering::Release);
    IS_LIVE_PAUSED.store(false, Ordering::Release);
    IS_LIVE_SCENE.store(false, Ordering::Release);
    IS_LIVE_PLAY_STATE.store(false, Ordering::Release);
}

#[derive(Default, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[repr(i32)]
pub enum DisplayMode {
    None = 0,
    Landscape = 1,
    #[default]
    Portrait = 2,
}

static mut GET_LIVECURRENTTIME_ADDR: usize = 0;
impl_addr_wrapper_fn!(get_LiveCurrentTime, GET_LIVECURRENTTIME_ADDR, f32, this: *mut Il2CppObject);

static mut GET_LIVETOTALTIME_ADDR: usize = 0;
impl_addr_wrapper_fn!(get_LiveTotalTime, GET_LIVETOTALTIME_ADDR, f32, this: *mut Il2CppObject);

type PauseLiveFn = extern "C" fn(this: *mut Il2CppObject, is_pause: bool);
pub extern "C" fn PauseLive(this: *mut Il2CppObject, is_pause: bool) {
    get_orig_fn!(PauseLive, PauseLiveFn)(this, is_pause);
    IS_LIVE_PAUSED.store(is_pause, Ordering::Release);
}

static mut ISPAUSELIVE_ADDR: usize = 0;
impl_addr_wrapper_fn!(IsPauseLive, ISPAUSELIVE_ADDR, bool, this: *mut Il2CppObject);

static mut GET_LOADSETTINGS_ADDR: usize = 0;
impl_addr_wrapper_fn!(get_LoadSettings, GET_LOADSETTINGS_ADDR, *mut Il2CppObject, this: *mut Il2CppObject);

static mut GET_LIVETIMECONTROLLER_ADDR: usize = 0;
impl_addr_wrapper_fn!(get_LiveTimeController, GET_LIVETIMECONTROLLER_ADDR, *mut Il2CppObject, this: *mut Il2CppObject);

static mut GET_MAIN_CAMERA_OBJECT_ADDR: usize = 0;
impl_addr_wrapper_fn!(get_MainCameraObject, GET_MAIN_CAMERA_OBJECT_ADDR, *mut Il2CppObject, this: *mut Il2CppObject);

static mut SET_DISPLAYMODE_ADDR: usize = 0;
impl_addr_wrapper_fn!(set_displayMode, SET_DISPLAYMODE_ADDR, (), this: *mut Il2CppObject, value: DisplayMode);

static mut GETPLAYSONGID_ADDR: usize = 0;
impl_addr_wrapper_fn!(GetPlaySongId, GETPLAYSONGID_ADDR, i32, this: *mut Il2CppObject);

static mut REGISTER_DOWNLOAD_EXTRA_RESOURCE_ADDR: usize = 0;
impl_addr_wrapper_fn!(RegisterDownloadExtraResource, REGISTER_DOWNLOAD_EXTRA_RESOURCE_ADDR, (), register: *mut Il2CppObject, music_id: i32);

pub fn is_trainer_live() -> bool {
    let cached = CURRENT_SONG_ID.load(Ordering::Relaxed);
    if cached != 0 {
        return cached == 1156;
    }
    let director = instance();
    if director.is_null() {
        return false;
    }
    let music_id = GetPlaySongId(director);
    CURRENT_SONG_ID.store(music_id, Ordering::Relaxed);
    music_id == 1156
}

fn is_trainer_live_director(director: *mut Il2CppObject) -> bool {
    if director.is_null() {
        return false;
    }
    GetPlaySongId(director) == 1156
}

fn patch_champions_live(this: *mut Il2CppObject) {
    let config = Hachimi::instance().config.load();
    let load_settings = get_LoadSettings(this);
    if load_settings.is_null() {
        return;
    }
    if GetPlaySongId(this) != 1054 {
        return;
    }
    let race_info = LiveLoadSettings::get_raceInfo(load_settings);
    if race_info.is_null() || RaceInfo::get_ChampionsMeetingResourceId(race_info) != 0 {
        return;
    }
    RaceInfo::set_ChampionsMeetingResourceId(race_info, config.champions_live_resource_id);
    RaceInfo::set_DateYear(race_info, config.champions_live_year);

    let Ok(mscorlib) = get_assembly_image(c"mscorlib.dll") else {
        return;
    };
    let Ok(string_class) = get_class(mscorlib, c"System", c"String") else {
        return;
    };
    let chara_name_array = Array::<*mut Il2CppString>::new(string_class, 9);
    let trainer_name_array = Array::<*mut Il2CppString>::new(string_class, 9);
    if chara_name_array.this.is_null() || trainer_name_array.this.is_null() {
        return;
    }

    let chara_info_list = LiveLoadSettings::get_CharacterInfoList(load_settings);
    if let Some(ilist) = IList::<*mut Il2CppObject>::new(chara_info_list) {
        for i in 0..9 {
            let mut chara_name = "".to_il2cpp_string();
            let trainer_name = "".to_il2cpp_string();
            if let Some(info) = ilist.get(i as i32) {
                let chara_id = CharacterInfo::get_CharaId(info);
                let mob_id = CharacterInfo::get_MobId(info);
                let name_str = if chara_id == 1 {
                    sql::get_master_text(59, mob_id).unwrap_or_else(|| "???".to_string())
                } else {
                    Hachimi::instance().chara_data.load().get_name(chara_id)
                };
                chara_name = name_str.to_il2cpp_string();
            }
            unsafe {
                chara_name_array.as_slice()[i as usize] = chara_name;
                trainer_name_array.as_slice()[i as usize] = trainer_name;
            }
        }
    }

    RaceInfo::set_CharacterNameArray(race_info, chara_name_array.this);
    RaceInfo::set_TrainerNameArray(race_info, trainer_name_array.this);
    RaceInfo::set_CharacterNameArrayForChampionsText(race_info, null_mut());
    RaceInfo::set_TrainerNameArrayForChampionsText(race_info, null_mut());
}

type AwakeFn = extern "C" fn(this: *mut Il2CppObject);
extern "C" fn Awake(this: *mut Il2CppObject) {
    get_orig_fn!(Awake, AwakeFn)(this);
    let music_id = GetPlaySongId(this);
    CURRENT_SONG_ID.store(music_id, Ordering::Release);
    IS_LIVE_SCENE.store(true, Ordering::Release);
    IS_LIVE_PLAY_STATE.store(is_live_play_state(this), Ordering::Release);
    IS_LIVE_PAUSED.store(IsPauseLive(this), Ordering::Release);

    if is_trainer_live_director(this) && Hachimi::instance().config.load().trainer_live_landscape {
        set_displayMode(this, DisplayMode::Landscape);
    }

    if Hachimi::instance().config.load().champions_live_show_text {
        patch_champions_live(this);
    }
}

type ApplyTrainerCameraFovFn = extern "C" fn(this: *mut Il2CppObject);
extern "C" fn ApplyTrainerCameraFov(this: *mut Il2CppObject) {
    get_orig_fn!(ApplyTrainerCameraFov, ApplyTrainerCameraFovFn)(this);

    let config = Hachimi::instance().config.load();
    #[cfg(target_os = "android")]
    let force_landscape = (!Screen::get_IsVertical() && config.trainer_live_landscape)
        || config.android.force_orientation_mode == ScreenOrientation_LandscapeLeft;

    #[cfg(target_os = "windows")]
    let force_landscape = config.trainer_live_landscape;

    if force_landscape {
        let trainer_camera = get__trainerCameraTargetCamera(this);
        if trainer_camera.is_null() {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            let full_rect = Rect_t { x: 0.0, y: 0.0, width: 1.0, height: 1.0 };
            Camera::set_rect_Injected(trainer_camera, &full_rect);
            Camera::ResetAspect(trainer_camera);
        }
        let base_fov = 150.0;
        let fov_rate = get__trainerCameraFovRate(this);
        let fov_rate: f32 = if fov_rate == 0.0 { 1.0 } else { fov_rate.clamp(0.1, 1.0) };
        set__trainerCameraFovRate(this, fov_rate);
        Camera::set_fieldOfView(trainer_camera, base_fov * fov_rate);
    }
}

fn alter_update_common(this: *mut Il2CppObject) {
    ACTIVE_DIRECTOR.store(this as usize, Ordering::Release);
    IS_LIVE_PLAY_STATE.store(is_live_play_state(this), Ordering::Release);
    if is_trainer_live_director(this) && Hachimi::instance().config.load().trainer_live_landscape {
        let camera = get_MainCameraObject(this);
        if !camera.is_null() {
            Camera::set_fieldOfView(camera, 60.0);
        }
    }
    if Hachimi::instance().config.load().live_playback_loop {
        let current = get_LiveCurrentTime(this);
        let total = get_LiveTotalTime(this);
        if total > 0.0 && current >= total - 0.1
            && crate::core::live_utils::should_loop_restart(current, total)
        {
            crate::core::live_utils::begin_live_drag();
            crate::core::live_utils::move_live_playback(0.0);
            crate::core::live_utils::end_live_drag();
        }
    }
}

type AlterUpdateFn = extern "C" fn(this: *mut Il2CppObject, delta_time: f32, is_update_delta_time: bool);
extern "C" fn AlterUpdate(this: *mut Il2CppObject, delta_time: f32, is_update_delta_time: bool) {
    get_orig_fn!(AlterUpdate, AlterUpdateFn)(this, delta_time, is_update_delta_time);
    alter_update_common(this);
}

type AlterUpdateNoArgsFn = extern "C" fn(this: *mut Il2CppObject);
extern "C" fn AlterUpdateNoArgs(this: *mut Il2CppObject) {
    get_orig_fn!(AlterUpdateNoArgs, AlterUpdateNoArgsFn)(this);
    alter_update_common(this);
}

#[cfg(target_os = "windows")]
type SetupOrientationFn = extern "C" fn(this: *mut Il2CppObject, display_mode: DisplayMode);
#[cfg(target_os = "windows")]
extern "C" fn SetupOrientation(this: *mut Il2CppObject, display_mode: DisplayMode) {
    let config = Hachimi::instance().config.load();
    let is_trainer = is_trainer_live_director(this) && config.trainer_live_landscape;
    let mut target_display_mode = display_mode;
    if is_trainer || config.windows.freeform_window {
        if let Some((width, height)) = crate::windows::wnd_hook::get_client_size() {
            target_display_mode = if width > height || is_trainer {
                DisplayMode::Landscape
            } else {
                DisplayMode::Portrait
            };
        } else if is_trainer {
            target_display_mode = DisplayMode::Landscape;
        }
    }
    get_orig_fn!(SetupOrientation, SetupOrientationFn)(this, target_display_mode);
}

type DirectorDestroyFn = extern "C" fn(this: *mut Il2CppObject);
extern "C" fn Director_Destroy(this: *mut Il2CppObject) {
    let current = ACTIVE_DIRECTOR.load(Ordering::Acquire);
    if current == this as usize {
        clear_active();
    }
    get_orig_fn!(Director_Destroy, DirectorDestroyFn)(this);
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, "Gallop.Live", Director);
    LiveLoadSettings::init(Director);

    unsafe {
        CLASS = Director;
        GET_LIVECURRENTTIME_ADDR = get_method_addr(Director, c"get_LiveCurrentTime", 0);
        GET_LIVETOTALTIME_ADDR = get_method_addr(Director, c"get_LiveTotalTime", 0);
        ISPAUSELIVE_ADDR = get_method_addr(Director, c"IsPauseLive", 0);
        GET_LOADSETTINGS_ADDR = get_method_addr(Director, c"get_LoadSettings", 0);
        GET_LIVETIMECONTROLLER_ADDR = get_method_addr(Director, c"get_LiveTimeController", 0);
        REGISTER_DOWNLOAD_EXTRA_RESOURCE_ADDR =
            get_method_addr(Director, c"RegisterDownloadExtraResource", 2);
        GET_MAIN_CAMERA_OBJECT_ADDR = get_method_addr(Director, c"get_MainCameraObject", 0);
        SET_DISPLAYMODE_ADDR = get_method_addr(Director, c"set_displayMode", 1);
        GETPLAYSONGID_ADDR = get_method_addr(Director, c"GetPlaySongId", 0);

        _STATE_FIELD = get_field_from_name_opt(Director, c"_state").unwrap_or(null_mut());
        _LIVECURRENTTIME_FIELD = get_field_from_name(Director, c"_liveCurrentTime");
        _TRAINERCAMERAFOVRATE_FIELD =
            get_field_from_name_opt(Director, c"_trainerCameraFovRate").unwrap_or(null_mut());
        _TRAINERCAMERATARGETCAMERA_FIELD =
            get_field_from_name_opt(Director, c"_trainerCameraTargetCamera").unwrap_or(null_mut());
        IS_DESTROYED_FIELD = get_field_from_name(Director, c"_isDestroyed");
    }

    let awake_addr = get_method_addr(Director, c"Awake", 0);
    new_hook!(awake_addr, Awake);

    // Hook Destroy() instead of OnDestroy(): on Android (both JP and Global),
    // OnDestroy() is a 4-byte tail-call stub (`b Destroy`) immediately before
    // Destroy(), so inline-hooking OnDestroy() overwrites Destroy()'s prologue
    // and crashes at the end of a concert.
    if let Some(destroy_addr) = get_method_addr_opt(Director, c"Destroy", 0) {
        new_hook!(destroy_addr, Director_Destroy);
    }

    if let Some(pause_live_addr) = get_method_addr_opt(Director, c"PauseLive", 1)
        .or_else(|| get_method_addr_opt(Director, c"PauseModel", 1))
    {
        new_hook!(pause_live_addr, PauseLive);
    }

    let apply_trainer_fov_addr = get_method_addr_opt(Director, c"ApplyTrainerCameraFov", 0);
    if let Some(addr) = apply_trainer_fov_addr {
        new_hook!(addr, ApplyTrainerCameraFov);
    }

    if apply_trainer_fov_addr.is_some() && unsafe { !_TRAINERCAMERATARGETCAMERA_FIELD.is_null() } {
        capabilities::set(Capability::TrainerLiveFov);
    }

    #[cfg(target_os = "windows")]
    {
        let setup_orientation_addr = get_method_addr(Director, c"SetupOrientation", 1);
        new_hook!(setup_orientation_addr, SetupOrientation);
    }

    match get_method_addr_opt(Director, c"AlterUpdate", 2) {
        Some(addr) => {
            new_hook!(addr, AlterUpdate);
        }
        None => {
            if let Some(addr) = get_method_addr_opt(Director, c"AlterUpdate", 0) {
                new_hook!(addr, AlterUpdateNoArgs);
            } else {
                error!("Director::AlterUpdate not found (neither 2- nor 0-argument form)");
            }
        }
    }
    let _ = Region::Global;
}
