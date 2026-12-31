use crate::{
    core::Hachimi,
    il2cpp::{
        hook::UnityEngine_CoreModule::SystemInfo,
        symbols::{get_class_opt, get_method_addr_opt},
        types::*,
    },
};

type GetRenderTextureSizeFn = extern "C" fn(this: *mut Il2CppObject) -> Vector2Int_t;
extern "C" fn GetRenderTextureSize(this: *mut Il2CppObject) -> Vector2Int_t {
    let mut size = get_orig_fn!(GetRenderTextureSize, GetRenderTextureSizeFn)(this);
    let scale = Hachimi::instance().config.load().mirror_res_scale;
    if (scale - 1.0).abs() > f32::EPSILON && size.x > 0 && size.y > 0 {
        let max_tex = SystemInfo::max_texture_size();
        let cap = if max_tex > 0 { max_tex.min(8192) } else { 8192 };
        size.x = ((size.x as f32) * scale).round().clamp(64.0, cap as f32) as i32;
        size.y = ((size.y as f32) * scale).round().clamp(64.0, cap as f32) as i32;
    }
    size
}

pub fn init(umamusume: *const Il2CppImage) {
    let Some(mirror_class) = get_class_opt(umamusume, c"Gallop", c"MirrorReflection") else {
        return;
    };

    if let Some(addr) = get_method_addr_opt(mirror_class, c"GetRenderTextureSize", 0) {
        new_hook!(addr, GetRenderTextureSize);
    }
}
