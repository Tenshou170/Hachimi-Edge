use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::{c_void, CStr};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};

use log::{info, warn};
use once_cell::sync::Lazy;

use crate::{
    core::hachimi::{FinalPostConfig, SmaaQuality},
    core::Hachimi,
    il2cpp::{
        api::{
            il2cpp_class_get_methods, il2cpp_class_get_nested_types, il2cpp_field_get_offset,
            il2cpp_field_get_value, il2cpp_free, il2cpp_method_get_name, il2cpp_method_get_param,
            il2cpp_method_get_param_count, il2cpp_object_new, il2cpp_resolve_icall,
            il2cpp_type_get_name,
        },
        hook::UnityEngine_CoreModule::Texture,
        symbols::{
            get_assembly_image, get_class_opt, get_field_from_name, get_method_addr_opt, GCHandle,
        },
        types::*,
    },
};

#[cfg(target_os = "android")]
use crate::il2cpp::api::{il2cpp_field_set_value, il2cpp_field_set_value_object};

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct RenderTargetIdentifier {
    m_type: i32,
    m_name_id: i32,
    m_instance_id: i32,
    _pad0: i32,
    m_buffer_ptr: usize,
    m_mip_level: i32,
    m_cube_face: i32,
    m_depth_slice: i32,
    _pad1: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct RenderTextureHandle {
    id: i32,
    width: i32,
    height: i32,
    _pad: i32,
    rt_id: RenderTargetIdentifier,
}

struct ScratchRt {
    handle: GCHandle,
    rti: RenderTargetIdentifier,
    width: i32,
    height: i32,
}

#[cfg(target_os = "windows")]
struct BloomJob {
    src_ptr: usize,
    dst_ptr: usize,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
}

#[cfg(target_os = "windows")]
struct SmaaJob {
    ptr: usize,
    quality: SmaaQuality,
    temporal: bool,
    final_post: FinalPostConfig,
}

static mut OFF_BLOOM_THRESHOLD: usize = usize::MAX;
static mut OFF_BLOOM_INTENSITY: usize = usize::MAX;
static mut OFF_BLOOM_BLUR_SIZE: usize = usize::MAX;

static mut RENDER_TEXTURE_FIELD: *mut FieldInfo = std::ptr::null_mut();
#[cfg(target_os = "android")]
static mut DELAY_RELEASE_FIELD: *mut FieldInfo = std::ptr::null_mut();
static mut IS_DEPTH_ONLY_FIELD: *mut FieldInfo = std::ptr::null_mut();
static mut OBJ_GET_NAME_ADDR: usize = 0;
static UI_CAM_PTR: AtomicU64 = AtomicU64::new(0);

static mut RT_CLASS: *mut Il2CppClass = std::ptr::null_mut();
static mut RT_CTOR_ADDR: usize = 0;
static mut RT_CREATE_ADDR: usize = 0;
static mut RT_IS_CREATED_ADDR: usize = 0;
static mut RT_RELEASE_ADDR: usize = 0;
#[cfg(target_os = "android")]
static mut RT_RELEASE_TEMP_ADDR: usize = 0;
static mut TIME_GET_FRAME_COUNT_ADDR: usize = 0;
static mut OBJ_SET_HIDE_FLAGS_ADDR: usize = 0;
static mut RTI_CTOR_TEX_ADDR: usize = 0;
static mut CMD_CLASS: *mut Il2CppClass = std::ptr::null_mut();
static mut CMD_CTOR_ADDR: usize = 0;
static mut CMD_CLEAR_ADDR: usize = 0;
static mut CMD_BLIT_RTI_RTI_ADDR: usize = 0;
static mut SRC_EXECUTE_CMD_ADDR: usize = 0;
#[cfg(target_os = "windows")]
static mut CMD_ISSUE_PLUGIN_EVENT_ADDR: usize = 0;
static mut GET_NATIVE_TEXTURE_PTR_ADDR: usize = 0;

static SRC_RTS: Lazy<Mutex<Vec<ScratchRt>>> = Lazy::new(|| Mutex::new(Vec::with_capacity(4)));
static DST_RTS: Lazy<Mutex<Vec<ScratchRt>>> = Lazy::new(|| Mutex::new(Vec::with_capacity(4)));
#[cfg(target_os = "android")]
const MAX_FULLRES_CAMERAS_PER_FRAME: u32 = 8;
#[cfg(target_os = "android")]
static SMAA_DST_RTS: Lazy<[Mutex<Vec<ScratchRt>>; 8]> = Lazy::new(|| {
    [
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
        Mutex::new(Vec::with_capacity(4)),
    ]
});
static RETIRED_RTS: Lazy<Mutex<VecDeque<GCHandle>>> =
    Lazy::new(|| Mutex::new(VecDeque::with_capacity(8)));
static SMAA_CMD_BUFFER: Lazy<Mutex<Option<GCHandle>>> = Lazy::new(|| Mutex::new(None));

#[cfg(target_os = "windows")]
static BLOOM_JOB_QUEUE: Lazy<Mutex<VecDeque<BloomJob>>> =
    Lazy::new(|| Mutex::new(VecDeque::with_capacity(8)));
#[cfg(target_os = "windows")]
static SMAA_JOB_QUEUE: Lazy<Mutex<VecDeque<SmaaJob>>> =
    Lazy::new(|| Mutex::new(VecDeque::with_capacity(8)));

static CUR_FRAME_MAX_AREA: AtomicU64 = AtomicU64::new(0);
static PREV_FRAME_MAX_AREA: AtomicU64 = AtomicU64::new(0);
static LAST_AREA_FRAME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static LAST_SMAA_FRAME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static LAST_NON_DEPTH_FRAME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static LAST_BLOOM_FRAME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static DEPTH_ONLY_DONE_FRAME: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static SMAA_FRAME_SLOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SMAA_PRIMARY_USED: AtomicBool = AtomicBool::new(false);
static WAS_SMAA_ENABLED: AtomicBool = AtomicBool::new(false);

struct FrameCtgtState {
    frame: i32,
    scene_ctgts: Vec<usize>,
    prev_scene_ctgts: Vec<usize>,
    post_done_ctgts: Vec<usize>,
}

impl FrameCtgtState {
    const fn new() -> Self {
        Self {
            frame: -1,
            scene_ctgts: Vec::new(),
            prev_scene_ctgts: Vec::new(),
            post_done_ctgts: Vec::new(),
        }
    }

    fn advance(&mut self, frame: i32) {
        if frame < 0 || self.frame == frame {
            return;
        }
        if frame == self.frame + 1 {
            std::mem::swap(&mut self.prev_scene_ctgts, &mut self.scene_ctgts);
        } else {
            self.prev_scene_ctgts.clear();
        }
        self.scene_ctgts.clear();
        self.post_done_ctgts.clear();
        self.frame = frame;
    }

    fn mark_scene(&mut self, ctgt: usize) {
        if ctgt != 0 && self.scene_ctgts.len() < 16 && !self.scene_ctgts.contains(&ctgt) {
            self.scene_ctgts.push(ctgt);
        }
    }

    fn mark_post_done(&mut self, ctgt: usize) {
        if ctgt != 0 && self.post_done_ctgts.len() < 16 && !self.post_done_ctgts.contains(&ctgt) {
            self.post_done_ctgts.push(ctgt);
        }
    }
}

static FRAME_CTGT_STATE: Lazy<Mutex<FrameCtgtState>> =
    Lazy::new(|| Mutex::new(FrameCtgtState::new()));

thread_local! {
    static IN_BLOOM_HOOK: Cell<bool> = const { Cell::new(false) };
}

#[inline]
fn is_custom_bloom_enabled() -> bool {
    let cfg = Hachimi::instance().config.load();
    #[cfg(target_os = "windows")]
    {
        cfg.windows.custom_bloom
    }
    #[cfg(target_os = "android")]
    {
        cfg.android.custom_bloom
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        false
    }
}

#[inline]
fn get_smaa_config() -> (SmaaQuality, bool, FinalPostConfig) {
    let cfg = Hachimi::instance().config.load();
    #[cfg(target_os = "windows")]
    {
        (cfg.windows.smaa, cfg.windows.smaa_temporal, cfg.final_post)
    }
    #[cfg(target_os = "android")]
    {
        (cfg.android.smaa, cfg.android.smaa_temporal, cfg.final_post)
    }
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    {
        (SmaaQuality::Off, false, FinalPostConfig::default())
    }
}

#[cfg(target_os = "windows")]
extern "C" fn on_render_event(event_id: i32) {
    if event_id == 1 {
        let item = BLOOM_JOB_QUEUE.lock().ok().and_then(|mut q| q.pop_front());
        if let Some(job) = item {
            if job.src_ptr != 0 && job.dst_ptr != 0 {
                crate::windows::gui_impl::bloom::on_create_bloom_texture(
                    job.src_ptr as *mut c_void,
                    job.dst_ptr as *mut c_void,
                    job.threshold,
                    job.intensity,
                    job.blur_size,
                );
            }
        }
    } else if event_id == 2 {
        let item = SMAA_JOB_QUEUE.lock().ok().and_then(|mut q| q.pop_front());
        if let Some(job) = item {
            if job.ptr != 0 {
                crate::windows::gui_impl::smaa::on_scene_smaa(
                    job.ptr as *mut c_void,
                    job.quality,
                    job.temporal,
                    job.final_post,
                );
            }
        }
    }
}

fn get_or_create_smaa_cmd_buffer() -> Option<*mut Il2CppObject> {
    let mut guard = SMAA_CMD_BUFFER.lock().ok()?;
    if let Some(handle) = guard.as_ref() {
        let target = handle.target();
        if !target.is_null() {
            return Some(target);
        }
    }
    unsafe {
        if CMD_CLASS.is_null() || CMD_CTOR_ADDR == 0 {
            return None;
        }
        let cmd = il2cpp_object_new(CMD_CLASS);
        if cmd.is_null() {
            return None;
        }
        let ctor: extern "C" fn(*mut Il2CppObject) = std::mem::transmute(CMD_CTOR_ADDR);
        ctor(cmd);
        *guard = Some(GCHandle::new(cmd, false));
        Some(cmd)
    }
}

#[inline]
unsafe fn read_param<T: Copy>(param: *mut u8, off: usize) -> Option<T> {
    if param.is_null() || off == usize::MAX {
        None
    } else {
        Some((param.add(off) as *const T).read_unaligned())
    }
}

fn retire_rt(handle: GCHandle) {
    if let Ok(mut retired) = RETIRED_RTS.lock() {
        retired.push_back(handle);
        while retired.len() > 8 {
            if let Some(old) = retired.pop_front() {
                let old_obj = old.target();
                if !old_obj.is_null() && unsafe { RT_RELEASE_ADDR != 0 } {
                    unsafe {
                        let release: extern "C" fn(*mut Il2CppObject) =
                            std::mem::transmute(RT_RELEASE_ADDR);
                        release(old_obj);
                    }
                }
            }
        }
    }
}

fn ensure_scratch_rt(
    pool: &Mutex<Vec<ScratchRt>>,
    width: i32,
    height: i32,
) -> Option<(RenderTargetIdentifier, usize)> {
    let (rti, ptr, _) = ensure_scratch_rt_obj(pool, width, height)?;
    Some((rti, ptr))
}

fn ensure_scratch_rt_obj(
    pool: &Mutex<Vec<ScratchRt>>,
    width: i32,
    height: i32,
) -> Option<(RenderTargetIdentifier, usize, *mut Il2CppObject)> {
    let mut guard = pool.lock().ok()?;
    let mut i = 0;
    while i < guard.len() {
        let obj = guard[i].handle.target();
        let alive = !obj.is_null()
            && if unsafe { RT_IS_CREATED_ADDR != 0 } {
                let is_created: extern "C" fn(*mut Il2CppObject) -> bool =
                    unsafe { std::mem::transmute(RT_IS_CREATED_ADDR) };
                is_created(obj)
            } else {
                true
            };
        if !alive {
            let dead = guard.remove(i);
            retire_rt(dead.handle);
            continue;
        }
        if guard[i].width == width && guard[i].height == height {
            let get_native: extern "C" fn(*mut Il2CppObject) -> usize =
                unsafe { std::mem::transmute(GET_NATIVE_TEXTURE_PTR_ADDR) };
            let ptr = get_native(obj);
            if ptr != 0 {
                return Some((guard[i].rti, ptr, obj));
            }
            let dead = guard.remove(i);
            retire_rt(dead.handle);
            continue;
        }
        i += 1;
    }

    if guard.len() >= 4 {
        let oldest = guard.remove(0);
        retire_rt(oldest.handle);
    }

    unsafe {
        if RT_CLASS.is_null()
            || RT_CTOR_ADDR == 0
            || RT_CREATE_ADDR == 0
            || RTI_CTOR_TEX_ADDR == 0
            || GET_NATIVE_TEXTURE_PTR_ADDR == 0
        {
            return None;
        }
        let rt = il2cpp_object_new(RT_CLASS);
        if rt.is_null() {
            return None;
        }
        let ctor: extern "C" fn(*mut Il2CppObject, i32, i32, i32) =
            std::mem::transmute(RT_CTOR_ADDR);
        ctor(rt, width, height, 0);

        // HideFlags.HideAndDontSave (61) prevents Resources.UnloadUnusedAssets() from destroying it
        if OBJ_SET_HIDE_FLAGS_ADDR != 0 {
            let set_flags: extern "C" fn(*mut Il2CppObject, i32) =
                std::mem::transmute(OBJ_SET_HIDE_FLAGS_ADDR);
            set_flags(rt, 61);
        }

        let create: extern "C" fn(*mut Il2CppObject) -> bool = std::mem::transmute(RT_CREATE_ADDR);
        if !create(rt) {
            return None;
        }

        let get_native: extern "C" fn(*mut Il2CppObject) -> usize =
            std::mem::transmute(GET_NATIVE_TEXTURE_PTR_ADDR);
        let native_ptr = get_native(rt);
        if native_ptr == 0 {
            return None;
        }

        let mut rti = RenderTargetIdentifier::default();
        let rti_ctor: extern "C" fn(*mut RenderTargetIdentifier, *mut Il2CppObject) =
            std::mem::transmute(RTI_CTOR_TEX_ADDR);
        rti_ctor(&mut rti, rt);

        guard.push(ScratchRt {
            handle: GCHandle::new(rt, false),
            rti,
            width,
            height,
        });
        Some((rti, native_ptr, rt))
    }
}

fn replace_bloom_texture(
    cmd: *mut Il2CppObject,
    param: *mut u8,
    src_h: RenderTextureHandle,
    res_h: &mut RenderTextureHandle,
) {
    if !is_custom_bloom_enabled() || cmd.is_null() {
        return;
    }
    #[cfg(target_os = "android")]
    let (use_vk, use_gl) = (
        crate::android::gui_impl::vulkan::has_vk_device(),
        crate::android::gui_impl::render_hook::has_gl_context(),
    );
    #[cfg(target_os = "android")]
    if !use_vk && !use_gl {
        return;
    }
    unsafe {
        if CMD_BLIT_RTI_RTI_ADDR == 0 {
            return;
        }
        #[cfg(target_os = "windows")]
        if CMD_ISSUE_PLUGIN_EVENT_ADDR == 0 {
            return;
        }
        if src_h.width < 64 || src_h.height < 64 || res_h.width < 16 || res_h.height < 16 {
            return;
        }

        let threshold = read_param::<f32>(param, OFF_BLOOM_THRESHOLD).unwrap_or(0.85);
        let intensity = read_param::<f32>(param, OFF_BLOOM_INTENSITY).unwrap_or(1.0);
        let blur_size = read_param::<f32>(param, OFF_BLOOM_BLUR_SIZE).unwrap_or(2.0);

        #[allow(unused_mut)]
        let mut src_w = src_h.width.max(256);
        #[allow(unused_mut)]
        let mut src_h_px = src_h.height.max(256);
        #[cfg(target_os = "android")]
        {
            // Cap short side to 720px on mobile to avoid excessive TBDR bandwidth
            let short_side = src_w.min(src_h_px);
            if short_side > 720 {
                let scale = 720.0 / short_side as f32;
                src_w = ((src_w as f32 * scale) as i32).max(256);
                src_h_px = ((src_h_px as f32 * scale) as i32).max(256);
            }
        }
        #[cfg(target_os = "windows")]
        let (dst_w, dst_h) = (src_w, src_h_px);
        // On Android, match mip[0] resolution (half-res of capped source) so composite &
        // Cygames's full-screen _BloomTex read don't waste 4x bandwidth upscaling low-frequency glow.
        #[cfg(target_os = "android")]
        let (dst_w, dst_h) = ((src_w / 2).max(1), (src_h_px / 2).max(1));

        let Some((src_rti, src_ptr)) = ensure_scratch_rt(&SRC_RTS, src_w, src_h_px) else {
            return;
        };
        let Some((dst_rti, dst_ptr)) = ensure_scratch_rt(&DST_RTS, dst_w, dst_h) else {
            return;
        };

        let blit: extern "C" fn(
            *mut Il2CppObject,
            *const RenderTargetIdentifier,
            *const RenderTargetIdentifier,
        ) = std::mem::transmute(CMD_BLIT_RTI_RTI_ADDR);

        // 1. Copy & resolve source RT into our non-MSAA scratch source RT
        blit(cmd, &src_h.rt_id, &src_rti);

        // 2. Run our 13-tap mip-chain bloom from src_rt -> dst_rt on the render thread
        #[cfg(target_os = "windows")]
        {
            if let Ok(mut q) = BLOOM_JOB_QUEUE.lock() {
                if q.len() >= 32 {
                    q.pop_front();
                }
                q.push_back(BloomJob {
                    src_ptr,
                    dst_ptr,
                    threshold,
                    intensity,
                    blur_size,
                });
            }
            let issue: extern "C" fn(*mut Il2CppObject, usize, i32) =
                std::mem::transmute(CMD_ISSUE_PLUGIN_EVENT_ADDR);
            issue(cmd, on_render_event as usize, 1);
        }
        #[cfg(target_os = "android")]
        {
            if use_vk {
                // Ensure src_rti transitions to SHADER_READ_ONLY_OPTIMAL before dst_rti barrier triggers Vulkan bloom
                blit(cmd, &src_rti, &dst_rti);
                crate::android::gui_impl::vulkan::enqueue_bloom_job(
                    src_ptr as u64,
                    dst_ptr as u64,
                    src_w as u32,
                    src_h_px as u32,
                    dst_w as u32,
                    dst_h as u32,
                    threshold,
                    intensity,
                    blur_size,
                );
            } else if use_gl {
                crate::android::gui_impl::bloom::enqueue_bloom_job(
                    src_ptr as u32,
                    dst_ptr as u32,
                    src_w as u32,
                    src_h_px as u32,
                    dst_w as u32,
                    dst_h as u32,
                    threshold,
                    intensity,
                    blur_size,
                );
            }
        }

        // 3. Point Cygames's returned bloom handle directly to our full-res bloom texture
        // (keep res_h.id untouched so Unity safely releases its own temp RT)
        res_h.width = dst_w;
        res_h.height = dst_h;
        res_h.rt_id = dst_rti;
    }
}

type FinalBlitExecuteFn =
    extern "C" fn(this: *mut Il2CppObject, context: usize, rendering_data: *mut Il2CppObject);

#[inline]
fn get_unity_frame_count() -> i32 {
    unsafe {
        if TIME_GET_FRAME_COUNT_ADDR != 0 {
            let get_fc: extern "C" fn() -> i32 = std::mem::transmute(TIME_GET_FRAME_COUNT_ADDR);
            get_fc()
        } else {
            -1
        }
    }
}

#[inline]
unsafe fn is_ui_camera(rendering_data: *mut Il2CppObject) -> bool {
    let cam = *((rendering_data as *const u8).add(0xd8) as *const *mut Il2CppObject);
    if cam.is_null() {
        return false;
    }
    let cam_addr = cam as u64;
    if UI_CAM_PTR.load(Ordering::Acquire) == cam_addr {
        return true;
    }
    if OBJ_GET_NAME_ADDR != 0 {
        let get_name: extern "C" fn(*mut Il2CppObject) -> *mut Il2CppString =
            std::mem::transmute(OBJ_GET_NAME_ADDR);
        let s = get_name(cam);
        if !s.is_null() && crate::il2cpp::ext::Il2CppStringExt::as_utf16str(&*s) == "UICamera" {
            UI_CAM_PTR.store(cam_addr, Ordering::Release);
            return true;
        }
    }
    false
}

#[inline]
fn record_bloom_frame() {
    let fc = get_unity_frame_count();
    if fc >= 0 {
        LAST_BLOOM_FRAME.store(fc, Ordering::Release);
    }
}

extern "C" fn FinalBlitExecute(
    this: *mut Il2CppObject,
    mut context: usize,
    rendering_data: *mut Il2CppObject,
) {
    let frame_count = get_unity_frame_count();
    if frame_count >= 0 {
        let prev_fc = LAST_AREA_FRAME.swap(frame_count, Ordering::AcqRel);
        if prev_fc != frame_count {
            let cur = CUR_FRAME_MAX_AREA.swap(0, Ordering::AcqRel);
            if cur > 0 {
                PREV_FRAME_MAX_AREA.store(cur, Ordering::Release);
            }
        }
    } else {
        let cur = CUR_FRAME_MAX_AREA.swap(0, Ordering::AcqRel);
        if cur > 0 {
            PREV_FRAME_MAX_AREA.store(cur, Ordering::Release);
        }
    }

    let (quality, temporal, final_post) = get_smaa_config();
    let active = quality != SmaaQuality::Off || final_post.is_active();
    let was_active = WAS_SMAA_ENABLED.swap(active, Ordering::AcqRel);
    #[cfg(target_os = "android")]
    let mut swapped_rt: Option<(*mut Il2CppObject, bool)> = None;

    if (active || was_active)
        && !this.is_null()
        && unsafe {
            !RENDER_TEXTURE_FIELD.is_null()
                && !IS_DEPTH_ONLY_FIELD.is_null()
                && GET_NATIVE_TEXTURE_PTR_ADDR != 0
                && CMD_CLEAR_ADDR != 0
                && SRC_EXECUTE_CMD_ADDR != 0
        }
    {
        let mut is_depth_only = false;
        let mut rt: *mut Il2CppObject = std::ptr::null_mut();
        unsafe {
            il2cpp_field_get_value(
                this,
                IS_DEPTH_ONLY_FIELD,
                &mut is_depth_only as *mut _ as *mut c_void,
            );
            il2cpp_field_get_value(this, RENDER_TEXTURE_FIELD, &mut rt as *mut _ as *mut c_void);
        }
        let last_bloom = LAST_BLOOM_FRAME.load(Ordering::Acquire);
        let last_non_depth = LAST_NON_DEPTH_FRAME.load(Ordering::Acquire);
        let bloom_recent = frame_count >= 0
            && last_bloom >= 0
            && frame_count >= last_bloom
            && frame_count - last_bloom <= 1;
        let fin_target = !rendering_data.is_null()
            && unsafe { *((rendering_data as *const u8).add(0x1d8)) != 0 };
        let cam_target: *mut Il2CppObject = if !rendering_data.is_null() {
            unsafe { *((rendering_data as *const u8).add(0xe8) as *const *mut Il2CppObject) }
        } else {
            std::ptr::null_mut()
        };
        let is_ui = !rendering_data.is_null() && unsafe { is_ui_camera(rendering_data) };
        let ctgt_addr = cam_target as usize;
        let (ctgt_in_scene, ctgt_in_prev_scene, ctgt_post_done) = if frame_count >= 0 {
            if let Ok(mut st) = FRAME_CTGT_STATE.lock() {
                st.advance(frame_count);
                (
                    ctgt_addr != 0 && st.scene_ctgts.contains(&ctgt_addr),
                    ctgt_addr != 0 && st.prev_scene_ctgts.contains(&ctgt_addr),
                    ctgt_addr != 0 && st.post_done_ctgts.contains(&ctgt_addr),
                )
            } else {
                (false, false, false)
            }
        } else {
            (false, false, false)
        };
        let (target_rt, from_depth_only) = if !is_depth_only && !rt.is_null() {
            let w = Texture::GetDataWidth(rt);
            let h = Texture::GetDataHeight(rt);
            if w >= 256 && h >= 256 {
                let area = (w as u64) * (h as u64);
                let cur_max = CUR_FRAME_MAX_AREA.fetch_max(area, Ordering::AcqRel).max(area);
                let ref_area = cur_max.max(PREV_FRAME_MAX_AREA.load(Ordering::Acquire));
                if area * 4 >= ref_area && frame_count >= 0 {
                    LAST_NON_DEPTH_FRAME.store(frame_count, Ordering::Release);
                    if ctgt_addr != 0 {
                        if let Ok(mut st) = FRAME_CTGT_STATE.lock() {
                            st.advance(frame_count);
                            st.mark_scene(ctgt_addr);
                        }
                    }
                }
            }
            if !fin_target && ctgt_addr != 0 {
                // Defer intermediate cameras in a stack (e.g. RaceCourseCamera, CutInCamera,
                // New Game Object) so SMAA/Final Post runs exactly once on the final target.
                (std::ptr::null_mut(), false)
            } else {
                (rt, false)
            }
        } else if is_depth_only
            && active
            && !rendering_data.is_null()
            && fin_target
            && !is_ui
            && !ctgt_post_done
            && !cam_target.is_null()
            && (ctgt_in_scene
                || (ctgt_in_prev_scene && bloom_recent)
                || (bloom_recent
                    && last_non_depth < frame_count - 1
                    && DEPTH_ONLY_DONE_FRAME.load(Ordering::Acquire) != frame_count))
        {
            // GallopRenderer sets _isDepthOnlyTexture=true on:
            //   (a) RaceEnvEffect (resolveFinalTarget=true) after stacked d=0 cameras targeting the same ctgt
            //   (b) 1-frame race-finish transitions matching the previous frame's scene ctgt
            //   (c) stacked depth-only 3D shots (e.g. story-race close-ups) with recent bloom.
            // Running once on cameraData.targetTexture (offset 0xe8) prevents 2x/3x stacking
            // during cut-ins and avoids 1-frame drops at race finish, while never touching UI/letterbox RTs.
            (cam_target, true)
        } else {
            (std::ptr::null_mut(), false)
        };
        if !target_rt.is_null() {
            let rt = target_rt;
            let w = Texture::GetDataWidth(rt);
            let h = Texture::GetDataHeight(rt);
            if w >= 256 && h >= 256 {
                let area = (w as u64) * (h as u64);
                let cur_max = CUR_FRAME_MAX_AREA.fetch_max(area, Ordering::AcqRel).max(area);
                let ref_area = cur_max.max(PREV_FRAME_MAX_AREA.load(Ordering::Acquire));
                if area * 4 >= ref_area && (!from_depth_only || area * 2 >= ref_area) {
                    if from_depth_only && frame_count >= 0 {
                        DEPTH_ONLY_DONE_FRAME.store(frame_count, Ordering::Release);
                    }
                    if !from_depth_only && frame_count >= 0 {
                        LAST_NON_DEPTH_FRAME.store(frame_count, Ordering::Release);
                    }
                    if frame_count >= 0 && ctgt_addr != 0 {
                        if let Ok(mut st) = FRAME_CTGT_STATE.lock() {
                            st.advance(frame_count);
                            st.mark_post_done(ctgt_addr);
                        }
                    }
                    let is_fullres = area * 2 >= ref_area;
                    let (slot, run_this_pass, pass_temporal) = if frame_count >= 0 {
                        let prev_smaa_fc = LAST_SMAA_FRAME.swap(frame_count, Ordering::AcqRel);
                        let next_slot = if prev_smaa_fc != frame_count {
                            SMAA_FRAME_SLOT.store(1, Ordering::Release);
                            SMAA_PRIMARY_USED.store(false, Ordering::Release);
                            0
                        } else {
                            SMAA_FRAME_SLOT.fetch_add(1, Ordering::AcqRel)
                        };
                        #[cfg(target_os = "android")]
                        let allowed = next_slot < MAX_FULLRES_CAMERAS_PER_FRAME;
                        #[cfg(not(target_os = "android"))]
                        let allowed = next_slot < 8;
                        let pt = allowed
                            && temporal
                            && is_fullres
                            && !SMAA_PRIMARY_USED.swap(true, Ordering::AcqRel);
                        (next_slot, allowed, pt)
                    } else {
                        (0, true, temporal && is_fullres)
                    };
                    if !run_this_pass {
                        get_orig_fn!(FinalBlitExecute, FinalBlitExecuteFn)(this, context, rendering_data);
                        return;
                    }
                    #[cfg(not(target_os = "android"))]
                    let _ = slot;
                    #[cfg(target_os = "windows")]
                    if unsafe { CMD_ISSUE_PLUGIN_EVENT_ADDR != 0 } {
                        let get_native: extern "C" fn(*mut Il2CppObject) -> usize =
                            unsafe { std::mem::transmute(GET_NATIVE_TEXTURE_PTR_ADDR) };
                        let native_ptr = get_native(rt);
                        if native_ptr != 0 {
                            if let Some(cmd) = get_or_create_smaa_cmd_buffer() {
                                unsafe {
                                    let clear: extern "C" fn(*mut Il2CppObject) =
                                        std::mem::transmute(CMD_CLEAR_ADDR);
                                    clear(cmd);

                                    if let Ok(mut q) = SMAA_JOB_QUEUE.lock() {
                                        if q.len() >= 32 {
                                            q.pop_front();
                                        }
                                        q.push_back(SmaaJob {
                                            ptr: native_ptr,
                                            quality,
                                            temporal: pass_temporal,
                                            final_post,
                                        });
                                    }

                                    let issue: extern "C" fn(*mut Il2CppObject, usize, i32) =
                                        std::mem::transmute(CMD_ISSUE_PLUGIN_EVENT_ADDR);
                                    issue(cmd, on_render_event as usize, 2);

                                    let exec_cmd: extern "C" fn(*mut usize, *mut Il2CppObject) =
                                        std::mem::transmute(SRC_EXECUTE_CMD_ADDR);
                                    exec_cmd(&mut context, cmd);
                                }
                            }
                        }
                    }

                    #[cfg(target_os = "android")]
                    if active
                        && unsafe { CMD_BLIT_RTI_RTI_ADDR != 0 && RTI_CTOR_TEX_ADDR != 0 }
                    {
                        let use_vk = crate::android::gui_impl::vulkan::has_vk_device();
                        let use_gl = crate::android::gui_impl::render_hook::has_gl_context();
                        if use_vk || use_gl {
                            if let Some(cmd) = get_or_create_smaa_cmd_buffer() {
                                unsafe {
                                    let clear: extern "C" fn(*mut Il2CppObject) =
                                        std::mem::transmute(CMD_CLEAR_ADDR);
                                    clear(cmd);

                                    let mut scene_rti = RenderTargetIdentifier::default();
                                    let rti_ctor: extern "C" fn(
                                        *mut RenderTargetIdentifier,
                                        *mut Il2CppObject,
                                    ) = std::mem::transmute(RTI_CTOR_TEX_ADDR);
                                    rti_ctor(&mut scene_rti, rt);

                                    let blit: extern "C" fn(
                                        *mut Il2CppObject,
                                        *const RenderTargetIdentifier,
                                        *const RenderTargetIdentifier,
                                    ) = std::mem::transmute(CMD_BLIT_RTI_RTI_ADDR);

                                    let can_swap_rt = !from_depth_only
                                        && !DELAY_RELEASE_FIELD.is_null()
                                        && RT_RELEASE_TEMP_ADDR != 0;
                                    let dst_pool = &SMAA_DST_RTS[slot as usize];

                                    if use_vk {
                                        let get_native: extern "C" fn(*mut Il2CppObject) -> usize =
                                            std::mem::transmute(GET_NATIVE_TEXTURE_PTR_ADDR);
                                        let scene_ptr = get_native(rt);
                                        if scene_ptr != 0 {
                                            if let Some((smaa_dst_rti, smaa_dst_ptr, smaa_dst_obj)) =
                                                ensure_scratch_rt_obj(dst_pool, w, h)
                                            {
                                                // Single blit: populates smaa_dst fallback AND transitions scene_img -> SHADER_READ_ONLY_OPTIMAL.
                                                // When orig FinalBlitExecute samples smaa_dst, Unity emits smaa_dst -> SHADER_READ_ONLY_OPTIMAL
                                                // which triggers VkSmaaPass(src=scene_img, dst=smaa_dst_img) right before presenting.
                                                blit(cmd, &scene_rti, &smaa_dst_rti);
                                                crate::android::gui_impl::vulkan::enqueue_smaa_job(
                                                    scene_ptr as u64,
                                                    smaa_dst_ptr as u64,
                                                    w as u32,
                                                    h as u32,
                                                    quality,
                                                    pass_temporal,
                                                    final_post,
                                                );
                                                if !can_swap_rt {
                                                    blit(cmd, &smaa_dst_rti, &scene_rti);
                                                }
                                                let exec_cmd: extern "C" fn(
                                                    *mut usize,
                                                    *mut Il2CppObject,
                                                ) = std::mem::transmute(SRC_EXECUTE_CMD_ADDR);
                                                exec_cmd(&mut context, cmd);

                                                if can_swap_rt {
                                                    let mut orig_delay = false;
                                                    il2cpp_field_get_value(
                                                        this,
                                                        DELAY_RELEASE_FIELD,
                                                        &mut orig_delay as *mut _ as *mut c_void,
                                                    );
                                                    let mut keep = true;
                                                    il2cpp_field_set_value_object(
                                                        this,
                                                        RENDER_TEXTURE_FIELD,
                                                        smaa_dst_obj,
                                                    );
                                                    il2cpp_field_set_value(
                                                        this,
                                                        DELAY_RELEASE_FIELD,
                                                        &mut keep as *mut _ as *mut c_void,
                                                    );
                                                    swapped_rt = Some((rt, orig_delay));
                                                }
                                            }
                                        }
                                    } else if use_gl {
                                        if let Some((smaa_dst_rti, smaa_dst_ptr, smaa_dst_obj)) =
                                            ensure_scratch_rt_obj(dst_pool, w, h)
                                        {
                                            blit(cmd, &scene_rti, &smaa_dst_rti);
                                            crate::android::gui_impl::smaa::enqueue_smaa_job(
                                                smaa_dst_ptr as u32,
                                                w,
                                                h,
                                                quality,
                                                pass_temporal,
                                                final_post,
                                            );
                                            if !can_swap_rt {
                                                blit(cmd, &smaa_dst_rti, &scene_rti);
                                            }

                                            let exec_cmd: extern "C" fn(
                                                *mut usize,
                                                *mut Il2CppObject,
                                            ) = std::mem::transmute(SRC_EXECUTE_CMD_ADDR);
                                            exec_cmd(&mut context, cmd);

                                            if can_swap_rt {
                                                let mut orig_delay = false;
                                                il2cpp_field_get_value(
                                                    this,
                                                    DELAY_RELEASE_FIELD,
                                                    &mut orig_delay as *mut _ as *mut c_void,
                                                );
                                                let mut keep = true;
                                                il2cpp_field_set_value_object(
                                                    this,
                                                    RENDER_TEXTURE_FIELD,
                                                    smaa_dst_obj,
                                                );
                                                il2cpp_field_set_value(
                                                    this,
                                                    DELAY_RELEASE_FIELD,
                                                    &mut keep as *mut _ as *mut c_void,
                                                );
                                                swapped_rt = Some((rt, orig_delay));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    get_orig_fn!(FinalBlitExecute, FinalBlitExecuteFn)(this, context, rendering_data);

    #[cfg(target_os = "android")]
    if let Some((orig_rt, orig_delay)) = swapped_rt {
        unsafe {
            let mut delay = orig_delay;
            il2cpp_field_set_value(
                this,
                DELAY_RELEASE_FIELD,
                &mut delay as *mut _ as *mut c_void,
            );
            if orig_delay {
                il2cpp_field_set_value_object(this, RENDER_TEXTURE_FIELD, orig_rt);
            } else {
                let release_temp: extern "C" fn(*mut Il2CppObject) =
                    std::mem::transmute(RT_RELEASE_TEMP_ADDR);
                release_temp(orig_rt);
                il2cpp_field_set_value_object(this, RENDER_TEXTURE_FIELD, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(target_os = "windows")]
type CreateBloomTexture4Fn = extern "C" fn(
    sret: *mut RenderTextureHandle,
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: *const RenderTextureHandle,
    method: *const c_void,
) -> *mut RenderTextureHandle;

#[cfg(target_os = "windows")]
extern "C" fn CreateBloomTexture4(
    sret: *mut RenderTextureHandle,
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: *const RenderTextureHandle,
    method: *const c_void,
) -> *mut RenderTextureHandle {
    let was_in = IN_BLOOM_HOOK.with(|c| c.replace(true));
    let ret = get_orig_fn!(CreateBloomTexture4, CreateBloomTexture4Fn)(
        sret, this, context, cmd, param, source, method,
    );
    IN_BLOOM_HOOK.with(|c| c.set(was_in));
    if !was_in && !source.is_null() && !ret.is_null() {
        record_bloom_frame();
        replace_bloom_texture(cmd, param, unsafe { *source }, unsafe { &mut *ret });
    }
    ret
}

#[cfg(target_os = "windows")]
type CreateBloomTexture5Fn = extern "C" fn(
    sret: *mut RenderTextureHandle,
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: *const RenderTextureHandle,
    down_sample: *const RenderTextureHandle,
    method: *const c_void,
) -> *mut RenderTextureHandle;

#[cfg(target_os = "windows")]
extern "C" fn CreateBloomTexture5(
    sret: *mut RenderTextureHandle,
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: *const RenderTextureHandle,
    down_sample: *const RenderTextureHandle,
    method: *const c_void,
) -> *mut RenderTextureHandle {
    let was_in = IN_BLOOM_HOOK.with(|c| c.replace(true));
    let ret = get_orig_fn!(CreateBloomTexture5, CreateBloomTexture5Fn)(
        sret,
        this,
        context,
        cmd,
        param,
        source,
        down_sample,
        method,
    );
    IN_BLOOM_HOOK.with(|c| c.set(was_in));
    if !was_in && !source.is_null() && !ret.is_null() {
        record_bloom_frame();
        replace_bloom_texture(cmd, param, unsafe { *source }, unsafe { &mut *ret });
    }
    ret
}

#[cfg(target_os = "android")]
type CreateBloomTexture4Fn = extern "C" fn(
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: RenderTextureHandle,
    method: *const c_void,
) -> RenderTextureHandle;

#[cfg(target_os = "android")]
extern "C" fn CreateBloomTexture4(
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: RenderTextureHandle,
    method: *const c_void,
) -> RenderTextureHandle {
    let was_in = IN_BLOOM_HOOK.with(|c| c.replace(true));
    let mut ret = get_orig_fn!(CreateBloomTexture4, CreateBloomTexture4Fn)(
        this, context, cmd, param, source, method,
    );
    IN_BLOOM_HOOK.with(|c| c.set(was_in));
    if !was_in {
        record_bloom_frame();
        replace_bloom_texture(cmd, param, source, &mut ret);
    }
    ret
}

#[cfg(target_os = "android")]
type CreateBloomTexture5Fn = extern "C" fn(
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: RenderTextureHandle,
    down_sample: RenderTextureHandle,
    method: *const c_void,
) -> RenderTextureHandle;

#[cfg(target_os = "android")]
extern "C" fn CreateBloomTexture5(
    this: *mut Il2CppObject,
    context: *mut usize,
    cmd: *mut Il2CppObject,
    param: *mut u8,
    source: RenderTextureHandle,
    down_sample: RenderTextureHandle,
    method: *const c_void,
) -> RenderTextureHandle {
    let was_in = IN_BLOOM_HOOK.with(|c| c.replace(true));
    let mut ret = get_orig_fn!(CreateBloomTexture5, CreateBloomTexture5Fn)(
        this,
        context,
        cmd,
        param,
        source,
        down_sample,
        method,
    );
    IN_BLOOM_HOOK.with(|c| c.set(was_in));
    if !was_in {
        record_bloom_frame();
        replace_bloom_texture(cmd, param, source, &mut ret);
    }
    ret
}

unsafe fn struct_field_offset(klass: *mut Il2CppClass, name: &CStr) -> usize {
    let f = get_field_from_name(klass, name);
    if f.is_null() {
        return usize::MAX;
    }
    il2cpp_field_get_offset(f).saturating_sub(0x10)
}

unsafe fn find_method_by_param_types(
    klass: *mut Il2CppClass,
    name: &str,
    expected_types: &[&str],
) -> usize {
    let mut miter: *mut c_void = std::ptr::null_mut();
    loop {
        let m = il2cpp_class_get_methods(klass, &mut miter);
        if m.is_null() {
            break;
        }
        let mname = CStr::from_ptr(il2cpp_method_get_name(m)).to_string_lossy();
        if mname != name {
            continue;
        }
        let pcnt = il2cpp_method_get_param_count(m) as usize;
        if pcnt != expected_types.len() {
            continue;
        }
        let mut matched = true;
        for (i, expected) in expected_types.iter().enumerate() {
            let pt_ptr = il2cpp_type_get_name(il2cpp_method_get_param(m, i as u32));
            if pt_ptr.is_null() {
                matched = false;
                break;
            }
            let pt = CStr::from_ptr(pt_ptr).to_string_lossy().into_owned();
            il2cpp_free(pt_ptr as *mut c_void);
            if pt != *expected {
                matched = false;
                break;
            }
        }
        if matched {
            return (*m).methodPointer;
        }
    }
    0
}

pub fn init(umamusume: *const Il2CppImage) {
    let Some(dof_class) =
        get_class_opt(umamusume, c"Gallop.RenderPipeline", c"DofDiffusionBloomOverlayPass")
    else {
        return;
    };
    let Ok(core_img) = get_assembly_image(c"UnityEngine.CoreModule") else {
        return;
    };
    let Some(cmd_class) = get_class_opt(core_img, c"UnityEngine.Rendering", c"CommandBuffer")
    else {
        return;
    };
    let Some(src_class) =
        get_class_opt(core_img, c"UnityEngine.Rendering", c"ScriptableRenderContext")
    else {
        return;
    };
    let Some(rti_class) =
        get_class_opt(core_img, c"UnityEngine.Rendering", c"RenderTargetIdentifier")
    else {
        return;
    };
    let Some(rt_class) = get_class_opt(core_img, c"UnityEngine", c"RenderTexture") else {
        return;
    };

    unsafe {
        let mut niter: *mut c_void = std::ptr::null_mut();
        loop {
            let nested = il2cpp_class_get_nested_types(dof_class, &mut niter);
            if nested.is_null() {
                break;
            }
            let cname = CStr::from_ptr((*nested).name).to_string_lossy();
            if cname == "Parameter" {
                OFF_BLOOM_THRESHOLD = struct_field_offset(nested, c"BloomThreshold");
                OFF_BLOOM_INTENSITY = struct_field_offset(nested, c"BloomIntensity");
                OFF_BLOOM_BLUR_SIZE = struct_field_offset(nested, c"BloomBlurSize");
                break;
            }
        }

        RT_CLASS = rt_class;
        RT_CTOR_ADDR = find_method_by_param_types(
            rt_class,
            ".ctor",
            &["System.Int32", "System.Int32", "System.Int32"],
        );
        RT_CREATE_ADDR = get_method_addr_opt(rt_class, c"Create", 0).unwrap_or(0);
        RT_IS_CREATED_ADDR = get_method_addr_opt(rt_class, c"IsCreated", 0).unwrap_or(0);
        RT_RELEASE_ADDR = get_method_addr_opt(rt_class, c"Release", 0).unwrap_or(0);
        #[cfg(target_os = "android")]
        {
            RT_RELEASE_TEMP_ADDR = find_method_by_param_types(
                rt_class,
                "ReleaseTemporary",
                &["UnityEngine.RenderTexture"],
            );
        }
        TIME_GET_FRAME_COUNT_ADDR =
            il2cpp_resolve_icall(c"UnityEngine.Time::get_frameCount()".as_ptr());
        if let Some(obj_class) = get_class_opt(core_img, c"UnityEngine", c"Object") {
            OBJ_SET_HIDE_FLAGS_ADDR =
                get_method_addr_opt(obj_class, c"set_hideFlags", 1).unwrap_or(0);
            OBJ_GET_NAME_ADDR = get_method_addr_opt(obj_class, c"get_name", 0).unwrap_or(0);
        }
        RTI_CTOR_TEX_ADDR =
            find_method_by_param_types(rti_class, ".ctor", &["UnityEngine.Texture"]);

        CMD_CLASS = cmd_class;
        CMD_CTOR_ADDR = get_method_addr_opt(cmd_class, c".ctor", 0).unwrap_or(0);
        CMD_CLEAR_ADDR = get_method_addr_opt(cmd_class, c"Clear", 0).unwrap_or(0);
        CMD_BLIT_RTI_RTI_ADDR = find_method_by_param_types(
            cmd_class,
            "Blit",
            &[
                "UnityEngine.Rendering.RenderTargetIdentifier",
                "UnityEngine.Rendering.RenderTargetIdentifier",
            ],
        );
        SRC_EXECUTE_CMD_ADDR =
            get_method_addr_opt(src_class, c"ExecuteCommandBuffer", 1).unwrap_or(0);

        #[cfg(target_os = "windows")]
        {
            CMD_ISSUE_PLUGIN_EVENT_ADDR = il2cpp_resolve_icall(
                c"UnityEngine.Rendering.CommandBuffer::IssuePluginEventInternal(System.IntPtr,System.Int32)".as_ptr(),
            );
        }
        GET_NATIVE_TEXTURE_PTR_ADDR =
            il2cpp_resolve_icall(c"UnityEngine.Texture::GetNativeTexturePtr()".as_ptr());

        #[cfg(target_os = "windows")]
        let issue_missing = CMD_ISSUE_PLUGIN_EVENT_ADDR == 0;
        #[cfg(target_os = "android")]
        let issue_missing = false;

        if RT_CTOR_ADDR == 0
            || RT_CREATE_ADDR == 0
            || RTI_CTOR_TEX_ADDR == 0
            || CMD_BLIT_RTI_RTI_ADDR == 0
            || issue_missing
            || GET_NATIVE_TEXTURE_PTR_ADDR == 0
        {
            warn!(
                "ImprovedBloom: missing Unity bindings (rt_ctor={:#x} rt_create={:#x} rti_ctor={:#x} blit={:#x} native={:#x})",
                RT_CTOR_ADDR,
                RT_CREATE_ADDR,
                RTI_CTOR_TEX_ADDR,
                CMD_BLIT_RTI_RTI_ADDR,
                GET_NATIVE_TEXTURE_PTR_ADDR
            );
            return;
        }

        if let Some(addr) = get_method_addr_opt(dof_class, c"CreateBloomTexture", 4) {
            new_hook!(addr, CreateBloomTexture4);
        }
        if let Some(addr) = get_method_addr_opt(dof_class, c"CreateBloomTexture", 5) {
            new_hook!(addr, CreateBloomTexture5);
        }

        if let Some(fbp_class) =
            get_class_opt(umamusume, c"Gallop.RenderPipeline", c"FinalBlitPass")
        {
            RENDER_TEXTURE_FIELD = get_field_from_name(fbp_class, c"_renderTexture");
            #[cfg(target_os = "android")]
            {
                DELAY_RELEASE_FIELD = get_field_from_name(fbp_class, c"_delayRelease");
            }
            IS_DEPTH_ONLY_FIELD = get_field_from_name(fbp_class, c"_isDepthOnly");
            if let Some(addr) = get_method_addr_opt(fbp_class, c"Execute", 2) {
                new_hook!(addr, FinalBlitExecute);
            }
        }

        info!("Improved Bloom & Scene-Only SMAA hooks ready");
    }
}
