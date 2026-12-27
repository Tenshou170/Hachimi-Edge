use std::{path::Path, ptr::null_mut};

use widestring::Utf16Str;

use crate::{core::{ext::Utf16StringExt, Hachimi}, il2cpp::{
    api::{il2cpp_object_new, il2cpp_resolve_icall},
    hook::{
        mscorlib,
        UnityEngine_AssetBundleModule::AssetBundle::ASSET_PATH_PREFIX,
        UnityEngine_ImageConversionModule::ImageConversion
    },
    symbols::{get_method_addr, get_method_overload_addr, Array},
    types::*, utils
}};

use super::{Graphics, RenderTexture, Texture, TextureFormat_RGBA32};

static mut CLASS: *mut Il2CppClass = null_mut();
pub fn class() -> *mut Il2CppClass {
    unsafe { CLASS }
}

static mut CTOR_ADDR: usize = 0;
impl_addr_wrapper_fn!(_ctor, CTOR_ADDR, (),
    this: *mut Il2CppObject, width: i32, height: i32, texture_format: i32, mip_chain: bool, linear: bool
);

pub fn new(width: i32, height: i32, texture_format: i32, mip_chain: bool, linear: bool) -> *mut Il2CppObject {
    let class = class();
    if class.is_null() || unsafe { CTOR_ADDR } == 0 {
        return null_mut();
    }
    let this = il2cpp_object_new(class);
    if this.is_null() {
        return null_mut();
    }
    _ctor(this, width, height, texture_format, mip_chain, linear);
    this
}

pub fn from_image_file<P: AsRef<Path>>(path: P, mip_chain: bool, mark_non_readable: bool) -> Option<*mut Il2CppObject> {
    let path_ref = path.as_ref();

    // Read bytes using safe Rust std::fs::read to avoid throwing C# exceptions if permission denied
    let bytes = std::fs::read(path_ref).ok()?;
    let path_str = path_ref.to_str()?;
    let array = Array::<u8>::new(mscorlib::Byte::class(), bytes.len() as il2cpp_array_size_t);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), array.data_ptr(), bytes.len());
    }

    let texture = new(2, 2, TextureFormat_RGBA32, mip_chain, false);
    if ImageConversion::LoadImage(texture, array.this, mark_non_readable) {
        Some(texture)
    }
    else {
        warn!("Failed to load texture: {}", path_str);
        None
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn load_image_file<P: AsRef<Path>>(this: *mut Il2CppObject, path: P, mark_non_readable: bool) -> bool {
    // we've done everything we can, can't catch C# exceptions, yolo :)
    unsafe { load_image_file_unsafe(this, path, mark_non_readable) }
}

pub unsafe fn load_image_file_unsafe<P: AsRef<Path>>(this: *mut Il2CppObject, path: P, mark_non_readable: bool) -> bool {
    if let Ok(bytes) = std::fs::read(&path) {
        let array = Array::<u8>::new(mscorlib::Byte::class(), bytes.len() as il2cpp_array_size_t);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), array.data_ptr(), bytes.len());
        if ImageConversion::LoadImage(this, array.this, mark_non_readable) {
            return true;
        }
        else {
            if let Some(path_str) = path.as_ref().to_str() {
                warn!("Failed to load texture: {}", path_str);
            }
        }
    }

    false
}

pub fn render_to_texture(this: *mut Il2CppObject) -> *mut Il2CppObject {
    // Create a render texture
    let width = Texture::GetDataWidth(this);
    let height = Texture::GetDataHeight(this);
    let render_texture = RenderTexture::GetTemporary(width, height);

    // Blit this texture to the render texture
    Graphics::Blit2(this, render_texture);

    // Set the active render texture, backup the previous active texture
    let prev_active = RenderTexture::GetActive();
    RenderTexture::SetActive(render_texture);

    // Create a new texture and read the data from the render texture
    let output_texture = new(width, height, TextureFormat_RGBA32, false, false);
    ReadPixels(
        output_texture,
        Rect_t { x: 0.0, y: 0.0, width: width as f32, height: height as f32 },
        0, 0
    );

    // Revert active texture, release temp render texture
    RenderTexture::SetActive(prev_active);
    RenderTexture::ReleaseTemporary(render_texture);

    output_texture
}

// hook::UnityEngine_AssetBundleModule::AssetBundle
pub fn on_LoadAsset(_bundle: *mut Il2CppObject, this: *mut Il2CppObject, name: &Utf16Str) {
    if !name.starts_with(ASSET_PATH_PREFIX) {
        debug!("non-resource texture: {}", name);
        return;
    }

    let orig_path = &name[ASSET_PATH_PREFIX.len()..];
    let rel_replace_path = Path::new("textures").join(orig_path.to_string());
    let localized_data = Hachimi::instance().localized_data.load();
    let Some(replace_path) = localized_data.get_assets_path(&rel_replace_path) else {
        return;
    };

    // Common diff handling
    // ...chara/chrXXXX/petit/petit_chr_XXXX_YYYYYY_ZZZZ.png
    if orig_path.len() == 50 && orig_path.starts_with("chara/chr") && orig_path[13..30] == "/petit/petit_chr_" {
        let petit_type = &orig_path[42..46];
        if petit_type == "0070" || petit_type == "0071" {
            // Let texture's own diff take precedence
            // Don't allow direct loading fallback here, otherwise the common diff would be skipped
            // after the initial patch (when the texture has already been created)
            if utils::replace_texture_with_diff_ex(
                this, &replace_path, utils::get_texture_diff_path(&replace_path), true, false
            ) {
                return;
            }

            // Try to load common diff for "Train" buttons
            let rel_common_diff_path = Path::new("textures")
                .join(format!("chara/_chr/petit/petit_chr_{}.diff.png", petit_type));

            let Some(common_diff_path) = localized_data.get_assets_path(&rel_common_diff_path) else {
                return;
            };

            utils::replace_texture_with_diff_ex(this, &replace_path, &common_diff_path, true, true);
            return;
        }
    }

    // Normal replacement procedure
    utils::replace_texture_with_diff(this, &replace_path, true);
}

static mut GETPIXELS32_ADDR: usize = 0;
impl_addr_wrapper_fn!(GetPixels32, GETPIXELS32_ADDR, Array<Color32_t>, this: *mut Il2CppObject, mip_level: i32);

static mut READPIXELS_ADDR: usize = 0;
impl_addr_wrapper_fn!(ReadPixels, READPIXELS_ADDR, (), this: *mut Il2CppObject, source: Rect_t, dest_x: i32, dest_y: i32);

static mut APPLY_ADDR: usize = 0;
impl_addr_wrapper_fn!(Apply, APPLY_ADDR, (), this: *mut Il2CppObject);

pub fn init(UnityEngine_CoreModule: *const Il2CppImage) {
    get_class_or_return!(UnityEngine_CoreModule, UnityEngine, Texture2D);

    unsafe {
        CLASS = Texture2D;
        // Texture2D has two 5-arg constructors:
        //   .ctor(int, int, TextureFormat, bool mipChain, bool linear)
        //   .ctor(int, int, TextureFormat, int mipCount, bool linear)
        // Resolving by arity alone can pick the int mipCount overload, causing
        // garbage upper bytes from the bool argument to be passed as mipCount.
        CTOR_ADDR = get_method_overload_addr(
            Texture2D,
            ".ctor",
            &[
                Il2CppTypeEnum_IL2CPP_TYPE_I4,
                Il2CppTypeEnum_IL2CPP_TYPE_I4,
                Il2CppTypeEnum_IL2CPP_TYPE_VALUETYPE,
                Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN,
                Il2CppTypeEnum_IL2CPP_TYPE_BOOLEAN,
            ],
        );
        GETPIXELS32_ADDR = il2cpp_resolve_icall(c"UnityEngine.Texture2D::GetPixels32(System.Int32)".as_ptr());
        READPIXELS_ADDR = get_method_addr(Texture2D, c"ReadPixels", 3);
        APPLY_ADDR = get_method_addr(Texture2D, c"Apply", 0);
    }
}