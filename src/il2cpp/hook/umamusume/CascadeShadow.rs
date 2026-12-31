use serde::{Deserialize, Serialize};

use crate::{
    core::Hachimi,
    il2cpp::{symbols::{get_class_opt, get_method_addr, get_method_addr_opt}, types::*}
};

use super::CameraData::ShadowResolution;

#[derive(Default, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[repr(i32)]
pub enum ShadowCascadeCount {
    #[default]
    Default = 0,
    _1 = 1,
    _2 = 2,
    _4 = 4,
}

pub fn shadow_resolution(orig_resolution: i32) -> i32 {
    let configured = Hachimi::instance().config.load().shadow_resolution;
    match configured {
        ShadowResolution::Default => orig_resolution,
        resolution => resolution as i32
    }
}

type CascadeShadow_GetShadowResolutionFn = extern "C" fn(this: *mut Il2CppObject, default_shadow_map_width: i32) -> i32;
extern "C" fn CascadeShadow_GetShadowResolution(this: *mut Il2CppObject, default_shadow_map_width: i32) -> i32 {
    let orig = get_orig_fn!(CascadeShadow_GetShadowResolution, CascadeShadow_GetShadowResolutionFn)(this, default_shadow_map_width);
    shadow_resolution(orig)
}

type CascadeShadow_GetCascadeCountFn = extern "C" fn(this: *mut Il2CppObject) -> i32;
extern "C" fn CascadeShadow_GetCascadeCount(this: *mut Il2CppObject) -> i32 {
    let override_count = Hachimi::instance().config.load().shadow_cascade_count;
    match override_count {
        ShadowCascadeCount::Default => {
            get_orig_fn!(CascadeShadow_GetCascadeCount, CascadeShadow_GetCascadeCountFn)(this)
        }
        count => count as i32,
    }
}

pub fn init(umamusume: *const Il2CppImage) {
    let Some(CascadeShadow) = get_class_opt(umamusume, c"Gallop.RenderPipeline", c"CascadeShadow") else {
        return;
    };

    let CascadeShadow_GetShadowResolution_addr = get_method_addr(CascadeShadow, c"GetShadowResolution", 1);
    new_hook!(CascadeShadow_GetShadowResolution_addr, CascadeShadow_GetShadowResolution);

    if let Some(addr) = get_method_addr_opt(CascadeShadow, c"get_CascadeCount", 0) {
        new_hook!(addr, CascadeShadow_GetCascadeCount);
    }
}
