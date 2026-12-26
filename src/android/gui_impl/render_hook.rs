#![allow(non_snake_case)]

use std::num::NonZeroU32;
use std::os::raw::c_char;
use std::os::raw::{c_uint, c_void};
use std::sync::Arc;
use glow::HasContext;

use crate::core::{Error, Gui, Hachimi};

type EGLBoolean = c_uint;
type EGLDisplay = *mut c_void;
type EGLSurface = *mut c_void;
type EGLint = i32;

const EGL_WIDTH: EGLint = 0x3057;
const EGL_HEIGHT: EGLint = 0x3056;

fn get_binding_parameter<T>(gl: &Arc<glow::Context>, parameter: u32, create_wrapper: fn(NonZeroU32) -> T) -> Option<T> {
    let v = unsafe { gl.get_parameter_i32(parameter) };
    if let Some(value) = NonZeroU32::new(v as u32) {
        return Some(create_wrapper(value));
    }

    None
}

static mut EGLQUERYSURFACE_ADDR: usize = 0;
type EGLQuerySurfaceFn = extern "C" fn(display: EGLDisplay, surface: EGLSurface, attribute: EGLint, value: *mut EGLint) -> EGLBoolean;
fn eglQuerySurface(display: EGLDisplay, surface: EGLSurface, attribute: EGLint, value: *mut EGLint) -> EGLBoolean {
    let orig_fn: EGLQuerySurfaceFn = unsafe { std::mem::transmute(EGLQUERYSURFACE_ADDR) };
    orig_fn(display, surface, attribute, value)
}

static mut EGLGETCURRENTCONTEXT_ADDR: usize = 0;
type EGLGetCurrentContextFn = extern "C" fn() -> *mut c_void;
fn eglGetCurrentContext() -> *mut c_void {
    let addr = unsafe { EGLGETCURRENTCONTEXT_ADDR };
    if addr == 0 {
        return std::ptr::null_mut();
    }
    let orig_fn: EGLGetCurrentContextFn = unsafe { std::mem::transmute(addr) };
    orig_fn()
}

static mut GLBINDTEXTURE_ADDR: usize = 0;
type GlBindTextureFn = extern "C" fn(target: c_uint, texture: c_uint);
extern "C" fn glBindTexture_hook(target: c_uint, texture: c_uint) {
    super::bloom::on_gl_bind_texture(target, texture);
    super::smaa::on_gl_bind_texture(target, texture);
    let orig_fn: GlBindTextureFn = unsafe { std::mem::transmute(GLBINDTEXTURE_ADDR) };
    orig_fn(target, texture);
}

// Performance critical, store the trampoline addr directly
static mut EGLSWAPBUFFERS_ADDR: usize = 0;
type EGLSwapBuffersFn = extern "C" fn(display: EGLDisplay, surface: EGLSurface) -> EGLBoolean;
extern "C" fn eglSwapBuffers(display: EGLDisplay, surface: EGLSurface) -> EGLBoolean {
    let orig_fn: EGLSwapBuffersFn = unsafe { std::mem::transmute(EGLSWAPBUFFERS_ADDR) };
    if super::vulkan::has_vk_device() {
        return orig_fn(display, surface);
    }
    let current_context = eglGetCurrentContext();
    if unsafe { EGLGETCURRENTCONTEXT_ADDR } != 0 && current_context.is_null() {
        return orig_fn(display, surface);
    }

    let unhook = {
        let mut gui = Gui::instance_or_init("android.menu_open_key")
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Big fat state destroyer, initialize it as soon as possible
        match init_painter(current_context) {
            Ok(painter) => {
                // Skip if it's still too early or nothing to draw
                if gui.start_time.elapsed().as_secs_f32() >= 1.0 && !gui.is_empty() {
                    // these queries are actually relatively fast
                    let mut width = 0;
                    let mut height = 0;
                    eglQuerySurface(display, surface, EGL_WIDTH, &mut width);
                    eglQuerySurface(display, surface, EGL_HEIGHT, &mut height);

                    gui.input.max_texture_side = Some(
                        MAX_TEXTURE_SIDE
                            .load(std::sync::atomic::Ordering::Acquire)
                            .clamp(2048, 8192),
                    );
                    gui.set_screen_size(width, height);
                    let output = gui.run();

                    let clipped_primitives = gui.context.tessellate(output.shapes, output.pixels_per_point);
                    if !clipped_primitives.is_empty() || !output.textures_delta.is_empty() {
                        let dimensions: [u32; 2] = [width as u32, height as u32];

                        // Backup state
                        let gl = painter.gl().clone();
                        let prev_vbo = get_binding_parameter(&gl, glow::ARRAY_BUFFER_BINDING, glow::NativeBuffer);
                        let prev_vao = get_binding_parameter(&gl, glow::VERTEX_ARRAY_BINDING, glow::NativeVertexArray);
                        let prev_enable_scissor_test = unsafe { gl.is_enabled(glow::SCISSOR_TEST) };
                        let prev_enable_cull_face = unsafe { gl.is_enabled(glow::CULL_FACE) };
                        let prev_enable_depth_test = unsafe { gl.is_enabled(glow::DEPTH_TEST) };
                        let prev_enable_blend = unsafe { gl.is_enabled(glow::BLEND) };
                        let prev_blend_equation_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_EQUATION_RGB) as _ };
                        let prev_blend_equation_alpha = unsafe { gl.get_parameter_i32(glow::BLEND_EQUATION_ALPHA) as _ };
                        let prev_blend_src_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_SRC_RGB) as _ };
                        let prev_blend_dst_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_DST_RGB) as _ };
                        let prev_blend_src_alpha = unsafe { gl.get_parameter_i32(glow::BLEND_SRC_ALPHA) as _ };
                        let prev_blend_dst_alpha = unsafe { gl.get_parameter_i32(glow::BLEND_DST_ALPHA) as _ };
                        let prev_program = get_binding_parameter(&gl, glow::CURRENT_PROGRAM, glow::NativeProgram);
                        let prev_texture = get_binding_parameter(&gl, glow::TEXTURE_BINDING_2D, glow::NativeTexture);
                        let prev_active_texture = unsafe { gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as _ };
                        let prev_unpack_align = unsafe { gl.get_parameter_i32(glow::UNPACK_ALIGNMENT) };
                        let is_gles3 = gl.version().major >= 3;
                        let (prev_unpack_row_length, prev_unpack_skip_pixels, prev_unpack_skip_rows, prev_unpack_buffer) = if is_gles3 {
                            unsafe {
                                (
                                    gl.get_parameter_i32(glow::UNPACK_ROW_LENGTH),
                                    gl.get_parameter_i32(glow::UNPACK_SKIP_PIXELS),
                                    gl.get_parameter_i32(glow::UNPACK_SKIP_ROWS),
                                    get_binding_parameter(&gl, glow::PIXEL_UNPACK_BUFFER_BINDING, glow::NativeBuffer),
                                )
                            }
                        } else {
                            (0, 0, 0, None)
                        };

                        // Ensure clean pixel unpack state before egui_glow uploads font/texture deltas.
                        unsafe {
                            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                            if is_gles3 {
                                gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
                                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
                                gl.pixel_store_i32(glow::UNPACK_SKIP_PIXELS, 0);
                                gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, 0);
                            }
                        }

                        painter.paint_and_update_textures(dimensions, output.pixels_per_point, &clipped_primitives, &output.textures_delta);

                        // Restore state
                        unsafe {
                            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, prev_unpack_align);
                            if is_gles3 {
                                gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, prev_unpack_buffer);
                                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, prev_unpack_row_length);
                                gl.pixel_store_i32(glow::UNPACK_SKIP_PIXELS, prev_unpack_skip_pixels);
                                gl.pixel_store_i32(glow::UNPACK_SKIP_ROWS, prev_unpack_skip_rows);
                            }
                            gl.bind_buffer(glow::ARRAY_BUFFER, prev_vbo);
                            gl.bind_vertex_array(prev_vao);
                            if prev_enable_scissor_test { gl.enable(glow::SCISSOR_TEST) } else { gl.disable(glow::SCISSOR_TEST) }
                            if prev_enable_cull_face    { gl.enable(glow::CULL_FACE) }    else { gl.disable(glow::CULL_FACE) }
                            if prev_enable_depth_test   { gl.enable(glow::DEPTH_TEST) }   else { gl.disable(glow::DEPTH_TEST) }
                            if prev_enable_blend        { gl.enable(glow::BLEND) }        else { gl.disable(glow::BLEND) }
                            gl.blend_equation_separate(prev_blend_equation_rgb, prev_blend_equation_alpha);
                            gl.blend_func_separate(prev_blend_src_rgb, prev_blend_dst_rgb, prev_blend_src_alpha, prev_blend_dst_alpha);
                            if prev_program.is_none() || gl.is_program(prev_program.unwrap()) {
                                gl.use_program(prev_program);
                            }
                            gl.active_texture(prev_active_texture);
                            gl.bind_texture(glow::TEXTURE_2D, prev_texture);
                        }
                    }
                }
                false
            }
            Err(e) => {
                error!("{}", e);
                info!("Unhooking eglSwapBuffers (deferred)");
                true
            }
        }
    };

    let res = orig_fn(display, surface);
    if unhook {
        crate::core::hook_utils::defer_unhook(eglSwapBuffers as usize);
    }
    res
}

static LAST_EGL_CONTEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static MAX_TEXTURE_SIDE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(2048);
static mut PAINTER: Option<egui_glow::Painter> = None;

pub fn has_gl_context() -> bool {
    LAST_EGL_CONTEXT.load(std::sync::atomic::Ordering::Acquire) != 0
}

pub fn get_gl_and_context() -> Option<(Arc<glow::Context>, usize)> {
    let ctx = eglGetCurrentContext() as usize;
    if ctx == 0 || unsafe { EGLGETPROCADDRESS_ADDR } == 0 {
        return None;
    }
    if let Some(painter) = unsafe { PAINTER.as_ref() } {
        if LAST_EGL_CONTEXT.load(std::sync::atomic::Ordering::Acquire) == ctx {
            return Some((painter.gl().clone(), ctx));
        }
    }
    Some((Arc::new(init_gl()), ctx))
}

fn init_painter(context: *mut c_void) -> Result<&'static mut egui_glow::Painter, Error> {
    let ctx_usize = context as usize;
    let last = LAST_EGL_CONTEXT.load(std::sync::atomic::Ordering::Acquire);
    if last != ctx_usize {
        unsafe {
            PAINTER = None;
        }
        LAST_EGL_CONTEXT.store(ctx_usize, std::sync::atomic::Ordering::Release);
    }

    if let Some(painter) = unsafe { PAINTER.as_mut() } {
        return Ok(painter);
    }

    let gl = Arc::new(init_gl());
    let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
    let version = unsafe { gl.get_parameter_string(glow::VERSION) };
    let max_tex = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) };
    if max_tex > 0 {
        MAX_TEXTURE_SIDE.store(max_tex as usize, std::sync::atomic::Ordering::Release);
    }
    let painter = egui_glow::Painter::new(gl, "", None, false)?;
    unsafe {
        PAINTER = Some(painter);
        info!(
            "Painter initialized for EGLContext {:#x} (renderer='{}', version='{}', max_tex={})",
            ctx_usize, renderer, version, max_tex
        );
        Ok(PAINTER.as_mut().unwrap())
    }
}

impl From<egui_glow::PainterError> for Error {
    fn from(e: egui_glow::PainterError) -> Self {
        Error::GuiRendererInitError(e.to_string())
    }
}

type EGLGetProcAddressFn = extern "C" fn(proc_name: *const c_char) -> *mut c_void;
static mut EGLGETPROCADDRESS_ADDR: usize = 0;
fn init_gl() -> glow::Context {
    let egl_get_proc_address: EGLGetProcAddressFn = unsafe { std::mem::transmute(EGLGETPROCADDRESS_ADDR) };
    unsafe {
        glow::Context::from_loader_function_cstr(|s| egl_get_proc_address(s.as_ptr()))
    }
}

unsafe fn is_safe_arm64_hook_target(addr: usize) -> bool {
    let mut info: libc::Dl_info = std::mem::zeroed();
    if libc::dladdr(addr as *const c_void, &mut info) == 0 || info.dli_fbase.is_null() {
        return false;
    }

    if !info.dli_fname.is_null() {
        let fname = std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy();
        if fname.contains("berberis") || fname.contains("houdini") || fname.contains("ndk_translation") {
            warn!("Skipping inline hook in translation library: {}", fname);
            return false;
        }
    }

    let base = info.dli_fbase as *const u8;
    let magic = std::slice::from_raw_parts(base, 4);
    if magic != b"\x7fELF" {
        return false;
    }

    let e_machine = u16::from_le_bytes([*base.add(18), *base.add(19)]);
    const EM_AARCH64: u16 = 0xb7;
    if e_machine != EM_AARCH64 {
        warn!(
            "Skipping inline hook at {:#x}: mapped ELF e_machine={:#x} is not AArch64",
            addr, e_machine
        );
        return false;
    }

    true
}

fn init_internal() -> Result<(), Error> {
    info!("Hooking eglSwapBuffers");
    let egl_handle = unsafe { libc::dlopen(c"libEGL.so".as_ptr(), libc::RTLD_LAZY) };
    if egl_handle.is_null() {
        return Err(Error::HookingError("Failed to dlopen libEGL.so".to_owned()));
    }

    let swap_addr = unsafe { libc::dlsym(egl_handle, c"eglSwapBuffers".as_ptr()) };
    if swap_addr.is_null() {
        return Err(Error::HookingError("eglSwapBuffers not found in libEGL.so".to_owned()));
    }

    let get_proc_addr = unsafe { libc::dlsym(egl_handle, c"eglGetProcAddress".as_ptr()) };
    if get_proc_addr.is_null() {
        return Err(Error::HookingError("eglGetProcAddress not found in libEGL.so".to_owned()));
    }

    let query_surface_addr = unsafe { libc::dlsym(egl_handle, c"eglQuerySurface".as_ptr()) };
    if query_surface_addr.is_null() {
        return Err(Error::HookingError("eglQuerySurface not found in libEGL.so".to_owned()));
    }

    let get_context_addr = unsafe { libc::dlsym(egl_handle, c"eglGetCurrentContext".as_ptr()) };
    if !get_context_addr.is_null() {
        unsafe {
            EGLGETCURRENTCONTEXT_ADDR = get_context_addr as usize;
        }
    }

    unsafe {
        if !is_safe_arm64_hook_target(swap_addr as usize) {
            warn!("Skipping eglSwapBuffers hook (host/translated library detected)");
            return Ok(());
        }
        EGLSWAPBUFFERS_ADDR = Hachimi::instance().interceptor.hook(swap_addr as usize, eglSwapBuffers as usize)?;
        EGLGETPROCADDRESS_ADDR = get_proc_addr as usize;
        EGLQUERYSURFACE_ADDR = query_surface_addr as usize;

        let egl_get_proc: EGLGetProcAddressFn = std::mem::transmute(get_proc_addr);
        let mut bind_tex_addr = egl_get_proc(c"glBindTexture".as_ptr());
        if bind_tex_addr.is_null() {
            let gles = libc::dlopen(c"libGLESv3.so".as_ptr(), libc::RTLD_LAZY);
            if !gles.is_null() {
                bind_tex_addr = libc::dlsym(gles, c"glBindTexture".as_ptr());
            }
        }
        if !bind_tex_addr.is_null() {
            if is_safe_arm64_hook_target(bind_tex_addr as usize) {
                match Hachimi::instance().interceptor.hook(bind_tex_addr as usize, glBindTexture_hook as usize) {
                    Ok(orig) => {
                        GLBINDTEXTURE_ADDR = orig;
                        info!("Hooked glBindTexture for Improved Bloom");
                    }
                    Err(e) => {
                        warn!("Failed to hook glBindTexture: {}", e);
                    }
                }
            } else {
                warn!("Skipped glBindTexture hook (host/translated library detected)");
            }
        }
    }

    Ok(())
}

pub fn init() {
    init_internal().unwrap_or_else(|e| {
        error!("Init failed: {}", e);
    });
}
