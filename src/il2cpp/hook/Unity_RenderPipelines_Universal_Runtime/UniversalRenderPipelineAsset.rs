use std::ptr::null_mut;

use serde::{Deserialize, Serialize};

use crate::{
    core::Hachimi,
    il2cpp::{
        hook::umamusume::{CameraData::ShadowResolution, CascadeShadow::ShadowCascadeCount},
        symbols::{get_field_from_name, get_field_from_name_opt, get_method_addr},
        types::*
    }
};

#[derive(Default, Copy, Clone, Serialize, Deserialize, Eq, PartialEq)]
#[repr(i32)]
pub enum SoftShadowQuality {
    #[default]
    UsePipelineSettings = 0,
    Low = 1,
    Medium = 2,
    High = 3
}

static mut CLASS: *mut Il2CppClass = null_mut();
pub fn class() -> *mut Il2CppClass {
    unsafe { CLASS }
}

def_method_wrapper_fn!(get_asset, GET_ASSET_ADDR, *mut Il2CppObject,);

def_field_value_accessors!(get_ShadowDistance, set_ShadowDistance, SHADOWDISTANCE_FIELD, f32);
def_field_value_accessors!(get_ShadowDepthBias, set_ShadowDepthBias, SHADOWDEPTHBIAS_FIELD, f32);
def_field_value_accessors!(get_ShadowNormalBias, set_ShadowNormalBias, SHADOWNORMALBIAS_FIELD, f32);
def_field_value_accessors!(get_SoftShadowsSupported, set_SoftShadowsSupported, SOFTSHADOWSSUPPORTED_FIELD, bool);
def_field_value_accessors!(get_SoftShadowQuality, set_SoftShadowQuality, SOFTSHADOWQUALITY_FIELD, SoftShadowQuality);
def_field_value_accessors!(get_ShadowCascadeCount, set_ShadowCascadeCount, SHADOWCASCADECOUNT_FIELD, i32);
def_field_value_accessors!(get_Cascade2Split, set_Cascade2Split, CASCADE2SPLIT_FIELD, f32);
def_field_value_accessors!(get_Cascade4Split, set_Cascade4Split, CASCADE4SPLIT_FIELD, Vector3_t);
def_field_value_accessors!(get_AdditionalLightShadowsSupported, set_AdditionalLightShadowsSupported, ADDITIONALLIGHTSHADOWSSUPPORTED_FIELD, bool);
def_field_value_accessors!(get_AdditionalLightsShadowmapResolution, set_AdditionalLightsShadowmapResolution, ADDITIONALLIGHTSSHADOWMAPRESOLUTION_FIELD, i32);
def_field_value_accessors!(get_AdditionalLightsShadowResolutionTierLow, set_AdditionalLightsShadowResolutionTierLow, ADDITIONALLIGHTSSHADOWRES_LOW_FIELD, i32);
def_field_value_accessors!(get_AdditionalLightsShadowResolutionTierMedium, set_AdditionalLightsShadowResolutionTierMedium, ADDITIONALLIGHTSSHADOWRES_MED_FIELD, i32);
def_field_value_accessors!(get_AdditionalLightsShadowResolutionTierHigh, set_AdditionalLightsShadowResolutionTierHigh, ADDITIONALLIGHTSSHADOWRES_HIGH_FIELD, i32);
def_field_object_accessors!(get get_RendererDataList, RENDERERDATALIST_FIELD, Il2CppArray);

struct OriginalShadowSettings {
    soft_shadows_supported: bool,
    soft_shadow_quality: SoftShadowQuality,
    shadow_distance: f32,
    shadow_depth_bias: f32,
    shadow_normal_bias: f32,
    shadow_cascade_count: i32,
    cascade_2_split: f32,
    cascade_4_split: Vector3_t,
    additional_light_shadows_supported: bool,
    additional_lights_shadowmap_resolution: i32,
    additional_lights_shadow_tier_low: i32,
    additional_lights_shadow_tier_med: i32,
    additional_lights_shadow_tier_high: i32,
}
static mut ORIGINALS: Option<OriginalShadowSettings> = None;

pub fn apply_shadow_overrides() {
    let config = Hachimi::instance().config.load();
    let asset = get_asset();
    if asset.is_null() {
        return;
    }

    if unsafe { ORIGINALS.is_none() } {
        unsafe {
            ORIGINALS = Some(OriginalShadowSettings {
                soft_shadows_supported: get_SoftShadowsSupported(asset),
                soft_shadow_quality: get_SoftShadowQuality(asset),
                shadow_distance: get_ShadowDistance(asset),
                shadow_depth_bias: get_ShadowDepthBias(asset),
                shadow_normal_bias: get_ShadowNormalBias(asset),
                shadow_cascade_count: if SHADOWCASCADECOUNT_FIELD.is_null() { 1 } else { get_ShadowCascadeCount(asset) },
                cascade_2_split: if CASCADE2SPLIT_FIELD.is_null() { 0.25 } else { get_Cascade2Split(asset) },
                cascade_4_split: if CASCADE4SPLIT_FIELD.is_null() { Vector3_t { x: 0.067, y: 0.2, z: 0.467 } } else { get_Cascade4Split(asset) },
                additional_light_shadows_supported: if ADDITIONALLIGHTSHADOWSSUPPORTED_FIELD.is_null() { false } else { get_AdditionalLightShadowsSupported(asset) },
                additional_lights_shadowmap_resolution: if ADDITIONALLIGHTSSHADOWMAPRESOLUTION_FIELD.is_null() { 1024 } else { get_AdditionalLightsShadowmapResolution(asset) },
                additional_lights_shadow_tier_low: if ADDITIONALLIGHTSSHADOWRES_LOW_FIELD.is_null() { 256 } else { get_AdditionalLightsShadowResolutionTierLow(asset) },
                additional_lights_shadow_tier_med: if ADDITIONALLIGHTSSHADOWRES_MED_FIELD.is_null() { 512 } else { get_AdditionalLightsShadowResolutionTierMedium(asset) },
                additional_lights_shadow_tier_high: if ADDITIONALLIGHTSSHADOWRES_HIGH_FIELD.is_null() { 1024 } else { get_AdditionalLightsShadowResolutionTierHigh(asset) },
            });
        }
    }
    let originals: &OriginalShadowSettings = unsafe { ORIGINALS.as_ref().unwrap() };

    if config.soft_shadows {
        set_SoftShadowsSupported(asset, true);
        if config.soft_shadow_quality != SoftShadowQuality::UsePipelineSettings {
            set_SoftShadowQuality(asset, config.soft_shadow_quality);
        }
    } else {
        set_SoftShadowsSupported(asset, originals.soft_shadows_supported);
        set_SoftShadowQuality(asset, originals.soft_shadow_quality);
    }

    if config.shadow_distance > 0.0 {
        if originals.shadow_distance < config.shadow_distance {
            set_ShadowDistance(asset, config.shadow_distance);
        }
    }

    match config.shadow_depth_bias {
        Some(bias) => set_ShadowDepthBias(asset, bias),
        None => set_ShadowDepthBias(asset, originals.shadow_depth_bias)
    }
    match config.shadow_normal_bias {
        Some(bias) => set_ShadowNormalBias(asset, bias),
        None => set_ShadowNormalBias(asset, originals.shadow_normal_bias)
    }

    unsafe {
        if !SHADOWCASCADECOUNT_FIELD.is_null() {
            let count = match config.shadow_cascade_count {
                ShadowCascadeCount::Default => originals.shadow_cascade_count,
                c => c as i32,
            };
            set_ShadowCascadeCount(asset, count);
        }
        if !CASCADE2SPLIT_FIELD.is_null() {
            let split = config.shadow_cascade_split.unwrap_or(originals.cascade_2_split).clamp(0.05, 0.9);
            set_Cascade2Split(asset, split);
        }
        if !CASCADE4SPLIT_FIELD.is_null() {
            let v = match config.shadow_cascade_split {
                Some(s) => {
                    let s = s.clamp(0.05, 0.5);
                    Vector3_t {
                        x: s,
                        y: (s * 2.5).min(0.7),
                        z: (s * 4.5).min(0.9),
                    }
                }
                None => originals.cascade_4_split,
            };
            set_Cascade4Split(asset, v);
        }
        if !ADDITIONALLIGHTSHADOWSSUPPORTED_FIELD.is_null() {
            let enabled = if config.force_additional_light_shadows {
                true
            } else {
                originals.additional_light_shadows_supported
            };
            set_AdditionalLightShadowsSupported(asset, enabled);
        }

        let (atlas_res, tier_low, tier_med, tier_high) = match config.shadow_resolution {
            ShadowResolution::Default => (
                originals.additional_lights_shadowmap_resolution,
                originals.additional_lights_shadow_tier_low,
                originals.additional_lights_shadow_tier_med,
                originals.additional_lights_shadow_tier_high,
            ),
            r => {
                let res = r as i32;
                (res, (res / 4).max(256), (res / 2).max(256), res)
            }
        };
        if !ADDITIONALLIGHTSSHADOWMAPRESOLUTION_FIELD.is_null() {
            set_AdditionalLightsShadowmapResolution(asset, atlas_res);
        }
        if !ADDITIONALLIGHTSSHADOWRES_LOW_FIELD.is_null() {
            set_AdditionalLightsShadowResolutionTierLow(asset, tier_low);
        }
        if !ADDITIONALLIGHTSSHADOWRES_MED_FIELD.is_null() {
            set_AdditionalLightsShadowResolutionTierMedium(asset, tier_med);
        }
        if !ADDITIONALLIGHTSSHADOWRES_HIGH_FIELD.is_null() {
            set_AdditionalLightsShadowResolutionTierHigh(asset, tier_high);
        }
    }
}

pub fn init(Unity_RenderPipelines_Universal_Runtime: *const Il2CppImage) {
    get_class_or_return!(Unity_RenderPipelines_Universal_Runtime, "UnityEngine.Rendering.Universal", UniversalRenderPipelineAsset);
    get_class_or_return!(Unity_RenderPipelines_Universal_Runtime, "UnityEngine.Rendering.Universal", UniversalRenderPipeline);

    unsafe {
        CLASS = UniversalRenderPipelineAsset;
        GET_ASSET_ADDR = get_method_addr(UniversalRenderPipeline, c"get_asset", 0);
        SHADOWDISTANCE_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_ShadowDistance");
        SHADOWDEPTHBIAS_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_ShadowDepthBias");
        SHADOWNORMALBIAS_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_ShadowNormalBias");
        SOFTSHADOWSSUPPORTED_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_SoftShadowsSupported");
        SOFTSHADOWQUALITY_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_SoftShadowQuality");
        SHADOWCASCADECOUNT_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_ShadowCascadeCount").unwrap_or(null_mut());
        CASCADE2SPLIT_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_Cascade2Split").unwrap_or(null_mut());
        CASCADE4SPLIT_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_Cascade4Split").unwrap_or(null_mut());
        ADDITIONALLIGHTSHADOWSSUPPORTED_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_AdditionalLightShadowsSupported").unwrap_or(null_mut());
        ADDITIONALLIGHTSSHADOWMAPRESOLUTION_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_AdditionalLightsShadowmapResolution").unwrap_or(null_mut());
        ADDITIONALLIGHTSSHADOWRES_LOW_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_AdditionalLightsShadowResolutionTierLow").unwrap_or(null_mut());
        ADDITIONALLIGHTSSHADOWRES_MED_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_AdditionalLightsShadowResolutionTierMedium").unwrap_or(null_mut());
        ADDITIONALLIGHTSSHADOWRES_HIGH_FIELD = get_field_from_name_opt(UniversalRenderPipelineAsset, c"m_AdditionalLightsShadowResolutionTierHigh").unwrap_or(null_mut());
        RENDERERDATALIST_FIELD = get_field_from_name(UniversalRenderPipelineAsset, c"m_RendererDataList");
    }
}
