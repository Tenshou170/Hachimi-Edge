use std::{
    ffi::{c_void, CStr},
    sync::{
        atomic::Ordering,
        Mutex,
    },
};

use log::{error, info};
use once_cell::sync::Lazy;
use windows::{
    core::{w, HRESULT, IUnknown, Interface, PCSTR},
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{ID3DBlob, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST},
            Direct3D11::{
                ID3D11BlendState, ID3D11Buffer, ID3D11DepthStencilState, ID3D11Device,
                ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState,
                ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
                ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER,
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC,
                D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_COLOR_WRITE_ENABLE_ALL,
                D3D11_COMPARISON_ALWAYS, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE,
                D3D11_DEPTH_STENCIL_DESC, D3D11_DEPTH_WRITE_MASK_ZERO, D3D11_FILL_SOLID,
                D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT, D3D11_MAPPED_SUBRESOURCE,
                D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC,
                D3D11_RENDER_TARGET_VIEW_DESC, D3D11_RTV_DIMENSION_TEXTURE2D,
                D3D11_RTV_DIMENSION_TEXTURE2DMS, D3D11_SAMPLER_DESC, D3D11_TEXTURE2D_DESC,
                D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
                D3D11_VIEWPORT,
            },
            Dxgi::Common::{
                DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
                DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R8G8B8A8_TYPELESS,
                DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, DXGI_SAMPLE_DESC,
            },
        },
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
    },
};

use super::d3d11_backup::BackupState;
use crate::core::Hachimi;

const MIP_COUNT: usize = 4;

#[repr(C)]
#[derive(Copy, Clone)]
struct BloomConstants {
    texel_size: [f32; 2],
    threshold: f32,
    intensity: f32,
}

const BLOOM_HLSL: &str = r#"
cbuffer BloomCB : register(b0) {
    float2 texelSize;
    float threshold;
    float intensity;
};
Texture2D srcTex : register(t0);
Texture2D origTex : register(t1);
SamplerState LinearSampler : register(s0);

struct VSOut {
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

VSOut QuadVS(uint id : SV_VertexID) {
    VSOut o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float Luminance(float3 c) {
    return dot(c, float3(0.2126, 0.7152, 0.0722));
}

float3 KarisAvg(float3 a, float3 b, float3 c, float3 d) {
    float wa = 1.0 / (1.0 + Luminance(a));
    float wb = 1.0 / (1.0 + Luminance(b));
    float wc = 1.0 / (1.0 + Luminance(c));
    float wd = 1.0 / (1.0 + Luminance(d));
    return (a * wa + b * wb + c * wc + d * wd) / max(wa + wb + wc + wd, 1e-4);
}

float3 SoftThreshold(float3 c, float thresh) {
    float knee = 0.08;
    float3 soft = clamp(c - thresh + knee, 0.0, 2.0 * knee);
    soft = (soft * soft) / (4.0 * knee + 1e-4);
    return saturate(max(soft, max(c - thresh, 0.0)) * (intensity * 0.55));
}

float3 Downsample13(float2 uv, bool karis) {
    float2 ts = texelSize;
    float3 a = srcTex.SampleLevel(LinearSampler, uv + float2(-2, -2) * ts, 0).rgb;
    float3 b = srcTex.SampleLevel(LinearSampler, uv + float2( 0, -2) * ts, 0).rgb;
    float3 c = srcTex.SampleLevel(LinearSampler, uv + float2( 2, -2) * ts, 0).rgb;
    float3 d = srcTex.SampleLevel(LinearSampler, uv + float2(-1, -1) * ts, 0).rgb;
    float3 e = srcTex.SampleLevel(LinearSampler, uv + float2( 1, -1) * ts, 0).rgb;
    float3 f = srcTex.SampleLevel(LinearSampler, uv + float2(-2,  0) * ts, 0).rgb;
    float3 g = srcTex.SampleLevel(LinearSampler, uv, 0).rgb;
    float3 h = srcTex.SampleLevel(LinearSampler, uv + float2( 2,  0) * ts, 0).rgb;
    float3 i = srcTex.SampleLevel(LinearSampler, uv + float2(-1,  1) * ts, 0).rgb;
    float3 j = srcTex.SampleLevel(LinearSampler, uv + float2( 1,  1) * ts, 0).rgb;
    float3 k = srcTex.SampleLevel(LinearSampler, uv + float2(-2,  2) * ts, 0).rgb;
    float3 l = srcTex.SampleLevel(LinearSampler, uv + float2( 0,  2) * ts, 0).rgb;
    float3 m = srcTex.SampleLevel(LinearSampler, uv + float2( 2,  2) * ts, 0).rgb;

    if (karis) {
        float3 g0 = KarisAvg(a, b, f, g) * 0.125;
        float3 g1 = KarisAvg(b, c, g, h) * 0.125;
        float3 g2 = KarisAvg(f, g, k, l) * 0.125;
        float3 g3 = KarisAvg(g, h, l, m) * 0.125;
        float3 g4 = KarisAvg(d, e, i, j) * 0.5;
        return g0 + g1 + g2 + g3 + g4;
    }

    float3 o = e + d + i + j;
    o *= 0.125;
    o += (a + b + f + g) * 0.03125;
    o += (b + c + g + h) * 0.03125;
    o += (f + g + k + l) * 0.03125;
    o += (g + h + l + m) * 0.03125;
    return o;
}

float4 PrefilterPS(VSOut input) : SV_TARGET {
    float2 ts = texelSize;
    float2 uv = input.uv;
    float3 a = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2(-2, -2) * ts, 0).rgb, threshold);
    float3 b = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 0, -2) * ts, 0).rgb, threshold);
    float3 c = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 2, -2) * ts, 0).rgb, threshold);
    float3 d = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2(-1, -1) * ts, 0).rgb, threshold);
    float3 e = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 1, -1) * ts, 0).rgb, threshold);
    float3 f = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2(-2,  0) * ts, 0).rgb, threshold);
    float3 g = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv, 0).rgb, threshold);
    float3 h = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 2,  0) * ts, 0).rgb, threshold);
    float3 i = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2(-1,  1) * ts, 0).rgb, threshold);
    float3 j = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 1,  1) * ts, 0).rgb, threshold);
    float3 k = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2(-2,  2) * ts, 0).rgb, threshold);
    float3 l = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 0,  2) * ts, 0).rgb, threshold);
    float3 m = SoftThreshold(srcTex.SampleLevel(LinearSampler, uv + float2( 2,  2) * ts, 0).rgb, threshold);

    float3 g0 = KarisAvg(a, b, f, g) * 0.125;
    float3 g1 = KarisAvg(b, c, g, h) * 0.125;
    float3 g2 = KarisAvg(f, g, k, l) * 0.125;
    float3 g3 = KarisAvg(g, h, l, m) * 0.125;
    float3 g4 = KarisAvg(d, e, i, j) * 0.5;
    return float4(g0 + g1 + g2 + g3 + g4, 1.0);
}

float4 DownsamplePS(VSOut input) : SV_TARGET {
    return float4(Downsample13(input.uv, false), 1.0);
}

float4 UpsamplePS(VSOut input) : SV_TARGET {
    float2 ts = texelSize * intensity;
    float2 uv = input.uv;
    float3 s = float3(0, 0, 0);
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1, -1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 0, -1) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1, -1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1,  0) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv, 0).rgb * 4.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1,  0) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1,  1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 0,  1) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1,  1) * ts, 0).rgb * 1.0;
    return float4(s * (0.55 / 16.0), 1.0);
}

float4 CompositePS(VSOut input) : SV_TARGET {
    float2 ts = texelSize;
    float2 uv = input.uv;
    float3 s = float3(0, 0, 0);
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1, -1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 0, -1) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1, -1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1,  0) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv, 0).rgb * 4.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1,  0) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2(-1,  1) * ts, 0).rgb * 1.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 0,  1) * ts, 0).rgb * 2.0;
    s += srcTex.SampleLevel(LinearSampler, uv + float2( 1,  1) * ts, 0).rgb * 1.0;
    float3 bloom = saturate((s / 16.0) * 0.52);
    return float4(bloom, 0.0);
}
"#;

type D3DCompileFn = unsafe extern "system" fn(
    p_src_data: *const c_void,
    src_data_size: usize,
    p_source_name: *const i8,
    p_defines: *const c_void,
    p_include: *const c_void,
    p_entrypoint: *const i8,
    p_target: *const i8,
    flags1: u32,
    flags2: u32,
    pp_code: *mut *mut c_void,
    pp_error_msgs: *mut *mut c_void,
) -> HRESULT;

fn load_d3d_compile() -> Option<D3DCompileFn> {
    unsafe {
        let module: HMODULE = LoadLibraryW(w!("d3dcompiler_47.dll"))
            .or_else(|_| LoadLibraryW(w!("d3dcompiler_43.dll")))
            .ok()?;
        let proc = GetProcAddress(module, PCSTR(b"D3DCompile\0".as_ptr()))?;
        Some(std::mem::transmute(proc))
    }
}

fn compile_shader(compile: D3DCompileFn, entry: &CStr, target: &CStr) -> Option<Vec<u8>> {
    let mut code: *mut c_void = std::ptr::null_mut();
    let mut err: *mut c_void = std::ptr::null_mut();
    let hr = unsafe {
        compile(
            BLOOM_HLSL.as_ptr() as *const c_void,
            BLOOM_HLSL.len(),
            b"Bloom.hlsl\0".as_ptr() as *const i8,
            std::ptr::null(),
            std::ptr::null(),
            entry.as_ptr(),
            target.as_ptr(),
            1 << 15,
            0,
            &mut code,
            &mut err,
        )
    };
    if hr.is_err() || code.is_null() {
        if !err.is_null() {
            let blob: ID3DBlob = unsafe { ID3DBlob::from_raw(err) };
            let ptr = unsafe { blob.GetBufferPointer() } as *const u8;
            let len = unsafe { blob.GetBufferSize() };
            error!("Bloom {:?}: {}", entry, String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }));
        }
        return None;
    }
    let blob: ID3DBlob = unsafe { ID3DBlob::from_raw(code) };
    let ptr = unsafe { blob.GetBufferPointer() } as *const u8;
    let len = unsafe { blob.GetBufferSize() };
    Some(unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec())
}

struct MipLevel {
    width: u32,
    height: u32,
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

struct BloomTargets {
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
    source_copy: ID3D11Texture2D,
    source_srv: ID3D11ShaderResourceView,
    mips: Vec<MipLevel>,
}

struct BloomPass {
    vs: ID3D11VertexShader,
    prefilter_ps: ID3D11PixelShader,
    downsample_ps: ID3D11PixelShader,
    upsample_ps: ID3D11PixelShader,
    composite_ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuffer: ID3D11Buffer,
    opaque_blend: ID3D11BlendState,
    additive_blend: ID3D11BlendState,
    raster_state: ID3D11RasterizerState,
    depth_state: ID3D11DepthStencilState,
    targets: Option<BloomTargets>,
}

impl BloomPass {
    fn new(device: &ID3D11Device) -> Option<Self> {
        let compile = load_d3d_compile()?;
        let vs_bc = compile_shader(compile, c"QuadVS", c"vs_5_0")?;
        let pf_bc = compile_shader(compile, c"PrefilterPS", c"ps_5_0")?;
        let ds_bc = compile_shader(compile, c"DownsamplePS", c"ps_5_0")?;
        let us_bc = compile_shader(compile, c"UpsamplePS", c"ps_5_0")?;
        let cs_bc = compile_shader(compile, c"CompositePS", c"ps_5_0")?;

        unsafe {
            let mut vs = None;
            device.CreateVertexShader(&vs_bc, None, Some(&mut vs)).ok()?;
            let mut prefilter_ps = None;
            device.CreatePixelShader(&pf_bc, None, Some(&mut prefilter_ps)).ok()?;
            let mut downsample_ps = None;
            device.CreatePixelShader(&ds_bc, None, Some(&mut downsample_ps)).ok()?;
            let mut upsample_ps = None;
            device.CreatePixelShader(&us_bc, None, Some(&mut upsample_ps)).ok()?;
            let mut composite_ps = None;
            device.CreatePixelShader(&cs_bc, None, Some(&mut composite_ps)).ok()?;

            let smp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_ALWAYS,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            device.CreateSamplerState(&smp_desc, Some(&mut sampler)).ok()?;

            let cb_desc = windows::Win32::Graphics::Direct3D11::D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<BloomConstants>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut cbuffer = None;
            device.CreateBuffer(&cb_desc, None, Some(&mut cbuffer)).ok()?;

            let mut opaque_desc = D3D11_BLEND_DESC::default();
            opaque_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: false.into(),
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            };
            let mut opaque_blend = None;
            device.CreateBlendState(&opaque_desc, Some(&mut opaque_blend)).ok()?;

            let mut add_desc = D3D11_BLEND_DESC::default();
            add_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_ONE,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_ONE,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut additive_blend = None;
            device.CreateBlendState(&add_desc, Some(&mut additive_blend)).ok()?;

            let raster_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: false.into(),
                ScissorEnable: false.into(),
                ..Default::default()
            };
            let mut raster_state = None;
            device.CreateRasterizerState(&raster_desc, Some(&mut raster_state)).ok()?;

            let depth_desc = D3D11_DEPTH_STENCIL_DESC {
                DepthEnable: false.into(),
                DepthWriteMask: D3D11_DEPTH_WRITE_MASK_ZERO,
                StencilEnable: false.into(),
                ..Default::default()
            };
            let mut depth_state = None;
            device.CreateDepthStencilState(&depth_desc, Some(&mut depth_state)).ok()?;

            info!("Custom Mip-Chain Bloom compiled");
            Some(Self {
                vs: vs?,
                prefilter_ps: prefilter_ps?,
                downsample_ps: downsample_ps?,
                upsample_ps: upsample_ps?,
                composite_ps: composite_ps?,
                sampler: sampler?,
                cbuffer: cbuffer?,
                opaque_blend: opaque_blend?,
                additive_blend: additive_blend?,
                raster_state: raster_state?,
                depth_state: depth_state?,
                targets: None,
            })
        }
    }

    fn ensure_targets(&mut self, device: &ID3D11Device, width: u32, height: u32, format: DXGI_FORMAT) -> Option<&mut BloomTargets> {
        let needs = match &self.targets {
            Some(t) => t.width != width || t.height != height || t.format != format,
            None => true,
        };
        if needs {
            self.targets = None;
            let make_tex = |w: u32, h: u32, fmt: DXGI_FORMAT, bind: u32| -> Option<ID3D11Texture2D> {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: fmt,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: bind,
                    ..Default::default()
                };
                let mut tex = None;
                unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.ok()?;
                tex
            };

            let source_copy = make_tex(width, height, format, D3D11_BIND_SHADER_RESOURCE.0 as u32)?;
            let mut source_srv = None;
            unsafe { device.CreateShaderResourceView(&source_copy, None, Some(&mut source_srv)) }.ok()?;

            let mut mips = Vec::with_capacity(MIP_COUNT);
            let mut mw = (width / 2).max(1);
            let mut mh = (height / 2).max(1);
            for _ in 0..MIP_COUNT {
                let tex = make_tex(
                    mw,
                    mh,
                    DXGI_FORMAT_R16G16B16A16_FLOAT,
                    (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                )?;
                let mut rtv = None;
                unsafe { device.CreateRenderTargetView(&tex, None, Some(&mut rtv)) }.ok()?;
                let mut srv = None;
                unsafe { device.CreateShaderResourceView(&tex, None, Some(&mut srv)) }.ok()?;
                mips.push(MipLevel {
                    width: mw,
                    height: mh,
                    rtv: rtv?,
                    srv: srv?,
                });
                mw = (mw / 2).max(1);
                mh = (mh / 2).max(1);
            }

            self.targets = Some(BloomTargets {
                width,
                height,
                format,
                source_copy,
                source_srv: source_srv?,
                mips,
            });
        }
        self.targets.as_mut()
    }

    fn write_cb(&self, ctx: &ID3D11DeviceContext, tw: u32, th: u32, threshold: f32, intensity: f32) {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if ctx.Map(&self.cbuffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped)).is_ok() {
                std::ptr::write(
                    mapped.pData as *mut BloomConstants,
                    BloomConstants {
                        texel_size: [1.0 / tw.max(1) as f32, 1.0 / th.max(1) as f32],
                        threshold,
                        intensity,
                    },
                );
                ctx.Unmap(&self.cbuffer, 0);
            }
        }
    }

    fn apply_bloom_only(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        src_tex: &ID3D11Texture2D,
        src_w: u32,
        src_h: u32,
        src_samples: u32,
        src_view_format: DXGI_FORMAT,
        dst_rtv: &ID3D11RenderTargetView,
        dst_w: u32,
        dst_h: u32,
        threshold: f32,
        intensity: f32,
        blur_size: f32,
    ) {
        if self.ensure_targets(device, src_w, src_h, src_view_format).is_none() {
            return;
        }
        let t = self.targets.as_ref().unwrap();
        let radius = (blur_size * 0.65).clamp(0.65, 3.0);

        unsafe {
            if src_samples > 1 {
                ctx.ResolveSubresource(&t.source_copy, 0, src_tex, 0, src_view_format);
            } else {
                ctx.CopyResource(&t.source_copy, src_tex);
            }

            ctx.RSSetState(&self.raster_state);
            ctx.OMSetDepthStencilState(&self.depth_state, 0);
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.cbuffer.clone())]));

            let set_vp = |w: u32, h: u32| {
                let vp = [D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: w as f32,
                    Height: h as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }];
                ctx.RSSetViewports(Some(&vp));
            };

            // Prefilter -> mip[0] (multiplies by game's BloomIntensity & saturates like Cygames's UNORM downsample)
            ctx.OMSetBlendState(&self.opaque_blend, None, 0xFFFF_FFFF);
            set_vp(t.mips[0].width, t.mips[0].height);
            self.write_cb(ctx, src_w, src_h, threshold, intensity);
            ctx.OMSetRenderTargets(Some(&[Some(t.mips[0].rtv.clone())]), None);
            ctx.PSSetShader(&self.prefilter_ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(t.source_srv.clone())]));
            ctx.Draw(3, 0);

            // Downsample mip[i-1] -> mip[i]
            ctx.PSSetShader(&self.downsample_ps, None);
            for i in 1..MIP_COUNT {
                set_vp(t.mips[i].width, t.mips[i].height);
                self.write_cb(ctx, t.mips[i - 1].width, t.mips[i - 1].height, threshold, radius);
                ctx.OMSetRenderTargets(Some(&[Some(t.mips[i].rtv.clone())]), None);
                ctx.PSSetShaderResources(0, Some(&[Some(t.mips[i - 1].srv.clone())]));
                ctx.Draw(3, 0);
            }

            // Upsample additive mip[i+1] -> mip[i]
            ctx.OMSetBlendState(&self.additive_blend, None, 0xFFFF_FFFF);
            ctx.PSSetShader(&self.upsample_ps, None);
            for i in (0..MIP_COUNT - 1).rev() {
                set_vp(t.mips[i].width, t.mips[i].height);
                self.write_cb(ctx, t.mips[i + 1].width, t.mips[i + 1].height, threshold, radius);
                ctx.OMSetRenderTargets(Some(&[Some(t.mips[i].rtv.clone())]), None);
                ctx.PSSetShaderResources(0, Some(&[Some(t.mips[i + 1].srv.clone())]));
                ctx.Draw(3, 0);
            }

            // Write pure mip[0] bloom -> dst_rtv (Cygames's official pass composites it)
            set_vp(dst_w, dst_h);
            self.write_cb(ctx, t.mips[0].width, t.mips[0].height, threshold, radius);
            ctx.OMSetBlendState(&self.opaque_blend, None, 0xFFFF_FFFF);
            ctx.OMSetRenderTargets(Some(&[Some(dst_rtv.clone())]), None);
            ctx.PSSetShader(&self.composite_ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(t.mips[0].srv.clone())]));
            ctx.Draw(3, 0);
        }
    }
}

fn normalize_view_format(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
    if fmt == DXGI_FORMAT_R8G8B8A8_TYPELESS {
        DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
    } else if fmt == DXGI_FORMAT_B8G8R8A8_TYPELESS {
        DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
    } else {
        fmt
    }
}

fn resolve_texture2d(native_ptr: *mut c_void) -> Option<ID3D11Texture2D> {
    if native_ptr.is_null() {
        return None;
    }
    unsafe {
        let unk = IUnknown::from_raw_borrowed(&native_ptr)?;
        if let Ok(tex) = unk.cast::<ID3D11Texture2D>() {
            return Some(tex);
        }
        if let Ok(srv) = unk.cast::<ID3D11ShaderResourceView>() {
            if let Ok(res) = srv.GetResource() {
                if let Ok(tex) = res.cast::<ID3D11Texture2D>() {
                    return Some(tex);
                }
            }
        }
    }
    None
}

static BLOOM_PASS: Lazy<Mutex<Option<BloomPass>>> = Lazy::new(|| Mutex::new(None));
static LOGGED_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn on_create_bloom_texture(
    src_ptr: *mut c_void,
    dst_ptr: *mut c_void,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
) {
    let cfg = Hachimi::instance().config.load();
    if !cfg.windows.custom_bloom {
        return;
    }

    let (Some(src_tex), Some(dst_tex)) = (resolve_texture2d(src_ptr), resolve_texture2d(dst_ptr))
    else {
        return;
    };
    let mut src_desc = D3D11_TEXTURE2D_DESC::default();
    let mut dst_desc = D3D11_TEXTURE2D_DESC::default();
    unsafe {
        src_tex.GetDesc(&mut src_desc);
        dst_tex.GetDesc(&mut dst_desc);
    }
    if src_desc.Width == 0
        || src_desc.Height == 0
        || dst_desc.Width == 0
        || dst_desc.Height == 0
        || (dst_desc.BindFlags & D3D11_BIND_RENDER_TARGET.0 as u32) == 0
    {
        return;
    }

    let Ok(device) = (unsafe { dst_tex.GetDevice() }) else {
        return;
    };
    let Ok(ctx) = (unsafe { device.GetImmediateContext() }) else {
        return;
    };

    let src_view_format = normalize_view_format(src_desc.Format);
    let dst_view_format = normalize_view_format(dst_desc.Format);
    let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
        Format: dst_view_format,
        ViewDimension: if dst_desc.SampleDesc.Count > 1 {
            D3D11_RTV_DIMENSION_TEXTURE2DMS
        } else {
            D3D11_RTV_DIMENSION_TEXTURE2D
        },
        ..Default::default()
    };
    let mut rtv = None;
    if unsafe { device.CreateRenderTargetView(&dst_tex, Some(&rtv_desc), Some(&mut rtv)) }.is_err()
    {
        return;
    }
    let Some(rtv) = rtv else {
        return;
    };

    let Ok(mut guard) = BLOOM_PASS.lock() else {
        return;
    };
    if guard.is_none() {
        *guard = BloomPass::new(&device);
    }
    let Some(bloom) = guard.as_mut() else {
        return;
    };

    if !LOGGED_ACTIVE.swap(true, Ordering::AcqRel) {
        info!(
            "Custom Mip-Chain Bloom active: src={}x{} -> dst={}x{}",
            src_desc.Width, src_desc.Height, dst_desc.Width, dst_desc.Height
        );
    }

    let mut backup = BackupState::default();
    unsafe { backup.save(&ctx) };
    bloom.apply_bloom_only(
        &device,
        &ctx,
        &src_tex,
        src_desc.Width,
        src_desc.Height,
        src_desc.SampleDesc.Count,
        src_view_format,
        &rtv,
        dst_desc.Width,
        dst_desc.Height,
        threshold,
        intensity,
        blur_size,
    );
    unsafe { backup.restore(&ctx) };
}
