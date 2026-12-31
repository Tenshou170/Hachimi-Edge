use serde::{Serialize, Deserialize};

use crate::{core::Hachimi, il2cpp::{api::il2cpp_resolve_icall, types::*}};

// only bilinear is used in stock game
#[allow(dead_code)]
#[repr(i32)]
enum FilterMode {
    Point,
    Bilinear,
    Trilinear
}

#[derive(Default, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[repr(i32)]
pub enum AnisoLevel {
    #[default] Default,
    _2x = 2,
    _4x = 4,
    _8x = 8,
    _16x = 16
}

static mut GETDATAWIDTH_ADDR: usize = 0;
impl_addr_wrapper_fn!(GetDataWidth, GETDATAWIDTH_ADDR, i32, this: *mut Il2CppObject);

static mut GETDATAHEIGHT_ADDR: usize = 0;
impl_addr_wrapper_fn!(GetDataHeight, GETDATAHEIGHT_ADDR, i32, this: *mut Il2CppObject);

static mut SETANISOLEVEL_ADDR: usize = 0;
impl_addr_wrapper_fn!(SetAnisoLevel, SETANISOLEVEL_ADDR, (), this: *mut Il2CppObject, anisoLevel: AnisoLevel);

static mut SETMIPMAPBIAS_HOOKED: bool = false;

#[allow(non_camel_case_types)]
type set_mipMapBiasFn = extern "C" fn(this: *mut Il2CppObject, bias: f32);
extern "C" fn set_mipMapBias(this: *mut Il2CppObject, bias: f32) {
    let override_bias = Hachimi::instance().config.load().mipmap_bias;
    let target = if override_bias != 0.0 { override_bias } else { bias };
    get_orig_fn!(set_mipMapBias, set_mipMapBiasFn)(this, target);
}

#[allow(non_camel_case_types)]
type set_filterModeFn = extern "C" fn(this: *mut Il2CppObject, filterMode: FilterMode);
extern "C" fn set_filterMode(this: *mut Il2CppObject, filterMode: FilterMode) {
    let config = Hachimi::instance().config.load();
    let level = config.aniso_level;
    if level == AnisoLevel::Default {
        get_orig_fn!(set_filterMode, set_filterModeFn)(this, filterMode);
    } else {
        // Unity sets Trilinear by default when anisotropic is enabled
        get_orig_fn!(set_filterMode, set_filterModeFn)(this, FilterMode::Trilinear);
        SetAnisoLevel(this, level);
    }

    let bias = config.mipmap_bias;
    if bias != 0.0 && unsafe { SETMIPMAPBIAS_HOOKED } {
        get_orig_fn!(set_mipMapBias, set_mipMapBiasFn)(this, bias);
    }
}

pub fn init(_UnityEngine_CoreModule: *const Il2CppImage) {
    let set_filterMode_addr = il2cpp_resolve_icall(
        c"UnityEngine.Texture::set_filterMode(UnityEngine.FilterMode)".as_ptr()
    );
    let set_mipMapBias_addr = il2cpp_resolve_icall(
        c"UnityEngine.Texture::set_mipMapBias(System.Single)".as_ptr()
    );

    unsafe {
        GETDATAWIDTH_ADDR = il2cpp_resolve_icall(c"UnityEngine.Texture::GetDataWidth()".as_ptr());
        GETDATAHEIGHT_ADDR = il2cpp_resolve_icall(c"UnityEngine.Texture::GetDataHeight()".as_ptr());
        SETANISOLEVEL_ADDR = il2cpp_resolve_icall(c"UnityEngine.Texture::set_anisoLevel(System.Int32)".as_ptr());
    }

    if set_mipMapBias_addr != 0 {
        new_hook!(set_mipMapBias_addr, set_mipMapBias);
        unsafe { SETMIPMAPBIAS_HOOKED = true; }
    }

    new_hook!(set_filterMode_addr, set_filterMode);
}