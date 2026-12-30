use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use glow::HasContext;
use log::{error, info};
use once_cell::sync::Lazy;

use crate::core::Hachimi;

const MIP_COUNT: usize = 5;

const FULLSCREEN_VS: &str = r#"#version 300 es
precision highp float;
out vec2 v_uv;
void main() {
    v_uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(v_uv * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const PREFILTER_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_srcTex;
uniform vec2 u_texelSize;
uniform float u_threshold;
uniform float u_intensity;
in vec2 v_uv;
out vec4 fragColor;

float Luminance(vec3 c) {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

vec3 KarisAvg(vec3 a, vec3 b, vec3 c, vec3 d) {
    float wa = 1.0 / (1.0 + Luminance(a));
    float wb = 1.0 / (1.0 + Luminance(b));
    float wc = 1.0 / (1.0 + Luminance(c));
    float wd = 1.0 / (1.0 + Luminance(d));
    return (a * wa + b * wb + c * wc + d * wd) / max(wa + wb + wc + wd, 1e-4);
}

vec3 SrgbToLinear(vec3 c) {
    c = max(c, vec3(0.0));
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec3 SoftThreshold(vec3 c, float thresh) {
    c = SrgbToLinear(c);
    float knee = 0.16;
    vec3 soft = clamp(c - thresh + knee, 0.0, 2.0 * knee);
    soft = (soft * soft) / (4.0 * knee + 1e-4);
    return clamp(max(soft, max(c - thresh, 0.0)) * (u_intensity * 0.40), 0.0, 1.0);
}

void main() {
    vec2 ts = u_texelSize;
    vec2 uv = v_uv;
    vec3 a = SoftThreshold(texture(u_srcTex, uv + vec2(-2.0, -2.0) * ts).rgb, u_threshold);
    vec3 b = SoftThreshold(texture(u_srcTex, uv + vec2( 0.0, -2.0) * ts).rgb, u_threshold);
    vec3 c = SoftThreshold(texture(u_srcTex, uv + vec2( 2.0, -2.0) * ts).rgb, u_threshold);
    vec3 d = SoftThreshold(texture(u_srcTex, uv + vec2(-1.0, -1.0) * ts).rgb, u_threshold);
    vec3 e = SoftThreshold(texture(u_srcTex, uv + vec2( 1.0, -1.0) * ts).rgb, u_threshold);
    vec3 f = SoftThreshold(texture(u_srcTex, uv + vec2(-2.0,  0.0) * ts).rgb, u_threshold);
    vec3 g = SoftThreshold(texture(u_srcTex, uv).rgb, u_threshold);
    vec3 h = SoftThreshold(texture(u_srcTex, uv + vec2( 2.0,  0.0) * ts).rgb, u_threshold);
    vec3 i = SoftThreshold(texture(u_srcTex, uv + vec2(-1.0,  1.0) * ts).rgb, u_threshold);
    vec3 j = SoftThreshold(texture(u_srcTex, uv + vec2( 1.0,  1.0) * ts).rgb, u_threshold);
    vec3 k = SoftThreshold(texture(u_srcTex, uv + vec2(-2.0,  2.0) * ts).rgb, u_threshold);
    vec3 l = SoftThreshold(texture(u_srcTex, uv + vec2( 0.0,  2.0) * ts).rgb, u_threshold);
    vec3 m = SoftThreshold(texture(u_srcTex, uv + vec2( 2.0,  2.0) * ts).rgb, u_threshold);

    vec3 g0 = KarisAvg(a, b, f, g) * 0.125;
    vec3 g1 = KarisAvg(b, c, g, h) * 0.125;
    vec3 g2 = KarisAvg(f, g, k, l) * 0.125;
    vec3 g3 = KarisAvg(g, h, l, m) * 0.125;
    vec3 g4 = KarisAvg(d, e, i, j) * 0.5;
    fragColor = vec4(g0 + g1 + g2 + g3 + g4, 1.0);
}
"#;

const DOWNSAMPLE_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_srcTex;
uniform vec2 u_texelSize;
in vec2 v_uv;
out vec4 fragColor;

void main() {
    vec2 ts = u_texelSize;
    vec2 uv = v_uv;
    vec3 a = texture(u_srcTex, uv + vec2(-2.0, -2.0) * ts).rgb;
    vec3 b = texture(u_srcTex, uv + vec2( 0.0, -2.0) * ts).rgb;
    vec3 c = texture(u_srcTex, uv + vec2( 2.0, -2.0) * ts).rgb;
    vec3 d = texture(u_srcTex, uv + vec2(-1.0, -1.0) * ts).rgb;
    vec3 e = texture(u_srcTex, uv + vec2( 1.0, -1.0) * ts).rgb;
    vec3 f = texture(u_srcTex, uv + vec2(-2.0,  0.0) * ts).rgb;
    vec3 g = texture(u_srcTex, uv).rgb;
    vec3 h = texture(u_srcTex, uv + vec2( 2.0,  0.0) * ts).rgb;
    vec3 i = texture(u_srcTex, uv + vec2(-1.0,  1.0) * ts).rgb;
    vec3 j = texture(u_srcTex, uv + vec2( 1.0,  1.0) * ts).rgb;
    vec3 k = texture(u_srcTex, uv + vec2(-2.0,  2.0) * ts).rgb;
    vec3 l = texture(u_srcTex, uv + vec2( 0.0,  2.0) * ts).rgb;
    vec3 m = texture(u_srcTex, uv + vec2( 2.0,  2.0) * ts).rgb;

    vec3 o = (e + d + i + j) * 0.125;
    o += (a + b + f + g) * 0.03125;
    o += (b + c + g + h) * 0.03125;
    o += (f + g + k + l) * 0.03125;
    o += (g + h + l + m) * 0.03125;
    fragColor = vec4(o, 1.0);
}
"#;

const UPSAMPLE_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_srcTex;
uniform vec2 u_texelSize;
uniform float u_radius;
in vec2 v_uv;
out vec4 fragColor;

void main() {
    vec2 ts = u_texelSize * u_radius;
    vec2 uv = v_uv;
    vec3 s = vec3(0.0);
    s += texture(u_srcTex, uv + vec2(-1.0, -1.0) * ts).rgb * 1.0;
    s += texture(u_srcTex, uv + vec2( 0.0, -1.0) * ts).rgb * 2.0;
    s += texture(u_srcTex, uv + vec2( 1.0, -1.0) * ts).rgb * 1.0;
    s += texture(u_srcTex, uv + vec2(-1.0,  0.0) * ts).rgb * 2.0;
    s += texture(u_srcTex, uv).rgb * 4.0;
    s += texture(u_srcTex, uv + vec2( 1.0,  0.0) * ts).rgb * 2.0;
    s += texture(u_srcTex, uv + vec2(-1.0,  1.0) * ts).rgb * 1.0;
    s += texture(u_srcTex, uv + vec2( 0.0,  1.0) * ts).rgb * 2.0;
    s += texture(u_srcTex, uv + vec2( 1.0,  1.0) * ts).rgb * 1.0;
    fragColor = vec4(s * (0.70 / 16.0), 1.0);
}
"#;

const COMPOSITE_FS: &str = r#"#version 300 es
precision highp float;
uniform sampler2D u_srcTex;
uniform vec2 u_texelSize;
in vec2 v_uv;
out vec4 fragColor;

vec3 LinearToSrgb(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

void main() {
    vec2 ts = u_texelSize;
    vec2 uv = v_uv;
    vec3 a = texture(u_srcTex, uv + vec2(-2.0, -2.0) * ts).rgb;
    vec3 b = texture(u_srcTex, uv + vec2( 0.0, -2.0) * ts).rgb;
    vec3 c = texture(u_srcTex, uv + vec2( 2.0, -2.0) * ts).rgb;
    vec3 d = texture(u_srcTex, uv + vec2(-1.0, -1.0) * ts).rgb;
    vec3 e = texture(u_srcTex, uv + vec2( 1.0, -1.0) * ts).rgb;
    vec3 f = texture(u_srcTex, uv + vec2(-2.0,  0.0) * ts).rgb;
    vec3 g = texture(u_srcTex, uv).rgb;
    vec3 h = texture(u_srcTex, uv + vec2( 2.0,  0.0) * ts).rgb;
    vec3 i = texture(u_srcTex, uv + vec2(-1.0,  1.0) * ts).rgb;
    vec3 j = texture(u_srcTex, uv + vec2( 1.0,  1.0) * ts).rgb;
    vec3 k = texture(u_srcTex, uv + vec2(-2.0,  2.0) * ts).rgb;
    vec3 l = texture(u_srcTex, uv + vec2( 0.0,  2.0) * ts).rgb;
    vec3 m = texture(u_srcTex, uv + vec2( 2.0,  2.0) * ts).rgb;

    vec3 o = (e + d + i + j) * 0.125;
    o += (a + b + f + g) * 0.03125;
    o += (b + c + g + h) * 0.03125;
    o += (f + g + k + l) * 0.03125;
    o += (g + h + l + m) * 0.03125;
    vec3 bloom = LinearToSrgb(o * 0.52);
    fragColor = vec4(bloom, 0.0);
}
"#;

struct MipLevel {
    width: u32,
    height: u32,
    tex: glow::NativeTexture,
    fbo: glow::NativeFramebuffer,
}

struct GlBloomPass {
    gl: Arc<glow::Context>,
    vao: glow::NativeVertexArray,
    dst_fbo: glow::NativeFramebuffer,
    prefilter_prog: glow::NativeProgram,
    downsample_prog: glow::NativeProgram,
    upsample_prog: glow::NativeProgram,
    composite_prog: glow::NativeProgram,
    u_prefilter_texel: Option<glow::UniformLocation>,
    u_prefilter_thresh: Option<glow::UniformLocation>,
    u_prefilter_int: Option<glow::UniformLocation>,
    u_downsample_texel: Option<glow::UniformLocation>,
    u_upsample_texel: Option<glow::UniformLocation>,
    u_upsample_radius: Option<glow::UniformLocation>,
    u_composite_texel: Option<glow::UniformLocation>,
    src_w: u32,
    src_h: u32,
    mips: Vec<MipLevel>,
}

fn compile_program(gl: &glow::Context, vs_src: &str, fs_src: &str) -> Option<glow::NativeProgram> {
    unsafe {
        let vs = gl.create_shader(glow::VERTEX_SHADER).ok()?;
        gl.shader_source(vs, vs_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            error!("Bloom VS compile error: {}", gl.get_shader_info_log(vs));
            gl.delete_shader(vs);
            return None;
        }

        let fs = gl.create_shader(glow::FRAGMENT_SHADER).ok()?;
        gl.shader_source(fs, fs_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            error!("Bloom FS compile error: {}", gl.get_shader_info_log(fs));
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return None;
        }

        let prog = gl.create_program().ok()?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        gl.delete_shader(vs);
        gl.delete_shader(fs);

        if !gl.get_program_link_status(prog) {
            error!("Bloom program link error: {}", gl.get_program_info_log(prog));
            gl.delete_program(prog);
            return None;
        }

        gl.use_program(Some(prog));
        if let Some(loc) = gl.get_uniform_location(prog, "u_srcTex") {
            gl.uniform_1_i32(Some(&loc), 0);
        }
        Some(prog)
    }
}

fn create_mip_texture(
    gl: &glow::Context,
    w: u32,
    h: u32,
    use_r11f: bool,
) -> Option<(glow::NativeTexture, glow::NativeFramebuffer, bool)> {
    unsafe {
        let tex = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);

        if use_r11f {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::R11F_G11F_B10F as i32,
                w as i32,
                h as i32,
                0,
                glow::RGB,
                glow::HALF_FLOAT,
                glow::PixelUnpackData::Slice(None),
            );
        } else {
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w as i32,
                h as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
        }

        let fbo = gl.create_framebuffer().ok()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        let ok = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        Some((tex, fbo, ok))
    }
}

impl GlBloomPass {
    fn new(gl: Arc<glow::Context>) -> Option<Self> {
        let prefilter_prog = compile_program(&gl, FULLSCREEN_VS, PREFILTER_FS)?;
        let downsample_prog = compile_program(&gl, FULLSCREEN_VS, DOWNSAMPLE_FS)?;
        let upsample_prog = compile_program(&gl, FULLSCREEN_VS, UPSAMPLE_FS)?;
        let composite_prog = compile_program(&gl, FULLSCREEN_VS, COMPOSITE_FS)?;

        unsafe {
            let vao = gl.create_vertex_array().ok()?;
            let dst_fbo = gl.create_framebuffer().ok()?;

            let u_prefilter_texel = gl.get_uniform_location(prefilter_prog, "u_texelSize");
            let u_prefilter_thresh = gl.get_uniform_location(prefilter_prog, "u_threshold");
            let u_prefilter_int = gl.get_uniform_location(prefilter_prog, "u_intensity");
            let u_downsample_texel = gl.get_uniform_location(downsample_prog, "u_texelSize");
            let u_upsample_texel = gl.get_uniform_location(upsample_prog, "u_texelSize");
            let u_upsample_radius = gl.get_uniform_location(upsample_prog, "u_radius");
            let u_composite_texel = gl.get_uniform_location(composite_prog, "u_texelSize");

            info!("Improved Bloom (GLES 3.0) compiled");
            Some(Self {
                gl,
                vao,
                dst_fbo,
                prefilter_prog,
                downsample_prog,
                upsample_prog,
                composite_prog,
                u_prefilter_texel,
                u_prefilter_thresh,
                u_prefilter_int,
                u_downsample_texel,
                u_upsample_texel,
                u_upsample_radius,
                u_composite_texel,
                src_w: 0,
                src_h: 0,
                mips: Vec::new(),
            })
        }
    }

    fn ensure_mips(&mut self, src_w: u32, src_h: u32) -> bool {
        if self.src_w == src_w && self.src_h == src_h && self.mips.len() == MIP_COUNT {
            return true;
        }
        unsafe {
            for m in self.mips.drain(..) {
                self.gl.delete_framebuffer(m.fbo);
                self.gl.delete_texture(m.tex);
            }
        }

        let mut mw = (src_w / 2).max(1);
        let mut mh = (src_h / 2).max(1);
        let mut use_r11f = true;

        for idx in 0..MIP_COUNT {
            let Some((tex, fbo, complete)) = create_mip_texture(&self.gl, mw, mh, use_r11f) else {
                return false;
            };
            if !complete {
                unsafe {
                    self.gl.delete_framebuffer(fbo);
                    self.gl.delete_texture(tex);
                }
                if idx == 0 && use_r11f {
                    // Fallback for GLES 3.0 drivers without renderable R11F_G11F_B10F
                    use_r11f = false;
                    let Some((fb_tex, fb_fbo, fb_ok)) = create_mip_texture(&self.gl, mw, mh, false)
                    else {
                        return false;
                    };
                    if !fb_ok {
                        unsafe {
                            self.gl.delete_framebuffer(fb_fbo);
                            self.gl.delete_texture(fb_tex);
                        }
                        return false;
                    }
                    self.mips.push(MipLevel {
                        width: mw,
                        height: mh,
                        tex: fb_tex,
                        fbo: fb_fbo,
                    });
                } else {
                    return false;
                }
            } else {
                self.mips.push(MipLevel {
                    width: mw,
                    height: mh,
                    tex,
                    fbo,
                });
            }
            mw = (mw / 2).max(1);
            mh = (mh / 2).max(1);
        }

        self.src_w = src_w;
        self.src_h = src_h;
        true
    }

    fn apply(
        &mut self,
        src_tex: glow::NativeTexture,
        dst_tex: glow::NativeTexture,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        threshold: f32,
        intensity: f32,
        blur_size: f32,
    ) {
        if !self.ensure_mips(src_w, src_h) {
            return;
        }
        let gl = &self.gl;
        let ref_scale = (src_w.min(src_h) as f32 / 1080.0).clamp(0.5, 1.0);
        let down_scale = ref_scale.max(0.75);
        let radius = (0.9 + blur_size * 0.14).clamp(1.0, 1.35) * ref_scale;

        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::STENCIL_TEST);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);

            // 1. Prefilter src_tex -> mip[0]
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.mips[0].fbo));
            gl.invalidate_framebuffer(glow::FRAMEBUFFER, &[glow::COLOR_ATTACHMENT0]);
            gl.viewport(0, 0, self.mips[0].width as i32, self.mips[0].height as i32);
            gl.use_program(Some(self.prefilter_prog));
            gl.uniform_2_f32(
                self.u_prefilter_texel.as_ref(),
                1.0 / src_w.max(1) as f32,
                1.0 / src_h.max(1) as f32,
            );
            gl.uniform_1_f32(self.u_prefilter_thresh.as_ref(), threshold);
            gl.uniform_1_f32(self.u_prefilter_int.as_ref(), intensity);
            gl.bind_texture(glow::TEXTURE_2D, Some(src_tex));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // 2. Downsample mip[i-1] -> mip[i]
            gl.use_program(Some(self.downsample_prog));
            for i in 1..MIP_COUNT {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.mips[i].fbo));
                gl.invalidate_framebuffer(glow::FRAMEBUFFER, &[glow::COLOR_ATTACHMENT0]);
                gl.viewport(0, 0, self.mips[i].width as i32, self.mips[i].height as i32);
                gl.uniform_2_f32(
                    self.u_downsample_texel.as_ref(),
                    down_scale / self.mips[i - 1].width.max(1) as f32,
                    down_scale / self.mips[i - 1].height.max(1) as f32,
                );
                gl.bind_texture(glow::TEXTURE_2D, Some(self.mips[i - 1].tex));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            // 3. Additive tent upsample mip[i+1] -> mip[i]
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE);
            gl.use_program(Some(self.upsample_prog));
            gl.uniform_1_f32(self.u_upsample_radius.as_ref(), radius);
            for i in (0..MIP_COUNT - 1).rev() {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.mips[i].fbo));
                gl.viewport(0, 0, self.mips[i].width as i32, self.mips[i].height as i32);
                gl.uniform_2_f32(
                    self.u_upsample_texel.as_ref(),
                    1.0 / self.mips[i + 1].width.max(1) as f32,
                    1.0 / self.mips[i + 1].height.max(1) as f32,
                );
                gl.bind_texture(glow::TEXTURE_2D, Some(self.mips[i + 1].tex));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }

            // 4. Write pure mip[0] bloom -> dst_tex (Cygames's official pass composites it)
            gl.disable(glow::BLEND);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.dst_fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(dst_tex),
                0,
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE {
                gl.invalidate_framebuffer(glow::FRAMEBUFFER, &[glow::COLOR_ATTACHMENT0]);
                gl.viewport(0, 0, dst_w as i32, dst_h as i32);
                gl.use_program(Some(self.composite_prog));
                let comp_scale = 1.25 * ref_scale;
                let comp_tx = (comp_scale / self.mips[0].width.max(1) as f32)
                    .max(0.75 * ref_scale / dst_w.max(1) as f32);
                let comp_ty = (comp_scale / self.mips[0].height.max(1) as f32)
                    .max(0.75 * ref_scale / dst_h.max(1) as f32);
                gl.uniform_2_f32(
                    self.u_composite_texel.as_ref(),
                    comp_tx,
                    comp_ty,
                );
                gl.bind_texture(glow::TEXTURE_2D, Some(self.mips[0].tex));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            }
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                None,
                0,
            );
        }
    }
}

fn get_binding_param<T>(
    gl: &glow::Context,
    param: u32,
    wrap: fn(NonZeroU32) -> T,
) -> Option<T> {
    let v = unsafe { gl.get_parameter_i32(param) };
    NonZeroU32::new(v as u32).map(wrap)
}

struct PendingBloomJob {
    src_tex_id: u32,
    dst_tex_id: u32,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
}

static GL_BLOOM_STATE: Lazy<Mutex<Option<(usize, GlBloomPass)>>> = Lazy::new(|| Mutex::new(None));
static PENDING_JOBS: Lazy<Mutex<VecDeque<PendingBloomJob>>> =
    Lazy::new(|| Mutex::new(VecDeque::with_capacity(8)));
static HAS_PENDING_JOBS: AtomicBool = AtomicBool::new(false);
static IN_BLOOM_PASS: AtomicBool = AtomicBool::new(false);
static LOGGED_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn enqueue_bloom_job(
    src_tex_id: u32,
    dst_tex_id: u32,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
) {
    if src_tex_id == 0 || dst_tex_id == 0 {
        return;
    }
    if let Ok(mut q) = PENDING_JOBS.lock() {
        if q.len() >= 16 {
            q.pop_front();
        }
        q.push_back(PendingBloomJob {
            src_tex_id,
            dst_tex_id,
            src_w,
            src_h,
            dst_w,
            dst_h,
            threshold,
            intensity,
            blur_size,
        });
        HAS_PENDING_JOBS.store(true, Ordering::Release);
    }
}

pub fn on_gl_bind_texture(target: u32, texture: u32) {
    if !HAS_PENDING_JOBS.load(Ordering::Acquire)
        || target != glow::TEXTURE_2D
        || texture == 0
        || IN_BLOOM_PASS.load(Ordering::Acquire)
    {
        return;
    }

    let matched = if let Ok(mut q) = PENDING_JOBS.lock() {
        let pos = q.iter().position(|j| j.dst_tex_id == texture);
        let item = pos.and_then(|idx| q.remove(idx));
        if q.is_empty() {
            HAS_PENDING_JOBS.store(false, Ordering::Release);
        }
        item
    } else {
        None
    };

    if let Some(job) = matched {
        IN_BLOOM_PASS.store(true, Ordering::Release);
        on_create_bloom_texture(
            job.src_tex_id,
            job.dst_tex_id,
            job.src_w,
            job.src_h,
            job.dst_w,
            job.dst_h,
            job.threshold,
            job.intensity,
            job.blur_size,
        );
        IN_BLOOM_PASS.store(false, Ordering::Release);
    }
}

pub fn on_create_bloom_texture(
    src_tex_id: u32,
    dst_tex_id: u32,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
) {
    if !Hachimi::instance().config.load().android.custom_bloom {
        return;
    }
    let (Some(src_nz), Some(dst_nz)) = (NonZeroU32::new(src_tex_id), NonZeroU32::new(dst_tex_id))
    else {
        return;
    };
    let Some((gl, egl_ctx)) = super::render_hook::get_gl_and_context() else {
        return;
    };

    let Ok(mut guard) = GL_BLOOM_STATE.lock() else {
        return;
    };

    // Save Unity's GL state
    let prev_draw_fbo =
        get_binding_param(&gl, glow::DRAW_FRAMEBUFFER_BINDING, glow::NativeFramebuffer);
    let prev_read_fbo =
        get_binding_param(&gl, glow::READ_FRAMEBUFFER_BINDING, glow::NativeFramebuffer);
    let mut prev_vp = [0i32; 4];
    unsafe { gl.get_parameter_i32_slice(glow::VIEWPORT, &mut prev_vp) };
    let prev_scissor = unsafe { gl.is_enabled(glow::SCISSOR_TEST) };
    let prev_cull = unsafe { gl.is_enabled(glow::CULL_FACE) };
    let prev_depth = unsafe { gl.is_enabled(glow::DEPTH_TEST) };
    let prev_stencil = unsafe { gl.is_enabled(glow::STENCIL_TEST) };
    let prev_blend = unsafe { gl.is_enabled(glow::BLEND) };
    let prev_eq_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_EQUATION_RGB) as u32 };
    let prev_eq_a = unsafe { gl.get_parameter_i32(glow::BLEND_EQUATION_ALPHA) as u32 };
    let prev_src_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_SRC_RGB) as u32 };
    let prev_dst_rgb = unsafe { gl.get_parameter_i32(glow::BLEND_DST_RGB) as u32 };
    let prev_src_a = unsafe { gl.get_parameter_i32(glow::BLEND_SRC_ALPHA) as u32 };
    let prev_dst_a = unsafe { gl.get_parameter_i32(glow::BLEND_DST_ALPHA) as u32 };
    let prev_prog = get_binding_param(&gl, glow::CURRENT_PROGRAM, glow::NativeProgram);
    let prev_vao = get_binding_param(&gl, glow::VERTEX_ARRAY_BINDING, glow::NativeVertexArray);
    let prev_active_tex = unsafe { gl.get_parameter_i32(glow::ACTIVE_TEXTURE) as u32 };
    unsafe { gl.active_texture(glow::TEXTURE0) };
    let prev_tex0 = get_binding_param(&gl, glow::TEXTURE_BINDING_2D, glow::NativeTexture);

    let needs_init = match guard.as_ref() {
        Some((ctx, _)) => *ctx != egl_ctx,
        None => true,
    };
    if needs_init {
        *guard = GlBloomPass::new(gl.clone()).map(|p| (egl_ctx, p));
    }

    if let Some((_, pass)) = guard.as_mut() {
        if !LOGGED_ACTIVE.swap(true, Ordering::AcqRel) {
            info!(
                "Improved Bloom (GLES 3.0) active: src={}x{} -> dst={}x{}",
                src_w, src_h, dst_w, dst_h
            );
        }
        pass.apply(
            glow::NativeTexture(src_nz),
            glow::NativeTexture(dst_nz),
            src_w,
            src_h,
            dst_w,
            dst_h,
            threshold,
            intensity,
            blur_size,
        );
    }

    // Restore Unity's GL state
    unsafe {
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw_fbo);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_read_fbo);
        gl.viewport(prev_vp[0], prev_vp[1], prev_vp[2], prev_vp[3]);
        if prev_scissor { gl.enable(glow::SCISSOR_TEST) } else { gl.disable(glow::SCISSOR_TEST) }
        if prev_cull { gl.enable(glow::CULL_FACE) } else { gl.disable(glow::CULL_FACE) }
        if prev_depth { gl.enable(glow::DEPTH_TEST) } else { gl.disable(glow::DEPTH_TEST) }
        if prev_stencil { gl.enable(glow::STENCIL_TEST) } else { gl.disable(glow::STENCIL_TEST) }
        if prev_blend { gl.enable(glow::BLEND) } else { gl.disable(glow::BLEND) }
        gl.blend_equation_separate(prev_eq_rgb, prev_eq_a);
        gl.blend_func_separate(prev_src_rgb, prev_dst_rgb, prev_src_a, prev_dst_a);
        gl.bind_vertex_array(prev_vao);
        if prev_prog.is_none() || gl.is_program(prev_prog.unwrap()) {
            gl.use_program(prev_prog);
        }
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, prev_tex0);
        gl.active_texture(prev_active_tex);
    }
}
