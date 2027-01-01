#![allow(non_snake_case)]

use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, c_void, CStr};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

use ash::vk::{self, Handle};
use log::{info, warn};
use once_cell::sync::Lazy;

use crate::core::hachimi::{FinalPostConfig, SmaaQuality};
use crate::core::Hachimi;

const MIP_COUNT: usize = 5;

const AREA_TEX_BYTES: &[u8] = include_bytes!("../../../assets/smaa_area.bin");
const SEARCH_TEX_BYTES: &[u8] = include_bytes!("../../../assets/smaa_search.bin");

const QUAD_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/vk/quad.vert.spv");
const BLOOM_PREFILTER_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/bloom_prefilter.frag.spv");
const BLOOM_DOWNSAMPLE_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/bloom_downsample.frag.spv");
const BLOOM_UPSAMPLE_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/bloom_upsample.frag.spv");
const BLOOM_COMPOSITE_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/bloom_composite.frag.spv");

const FXAA_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/vk/fxaa.frag.spv");
const FINAL_POST_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/final_post.frag.spv");
const SMAA_TEMPORAL_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_temporal.frag.spv");
const SMAA_EDGE_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/vk/smaa_edge.vert.spv");
const SMAA_BLEND_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_blend.vert.spv");
const SMAA_BLEND_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_blend.frag.spv");

const SMAA_EDGE_LOW_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_edge_low.frag.spv");
const SMAA_WEIGHT_LOW_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_low.vert.spv");
const SMAA_WEIGHT_LOW_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_low.frag.spv");

const SMAA_EDGE_MEDIUM_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_edge_medium.frag.spv");
const SMAA_WEIGHT_MEDIUM_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_medium.vert.spv");
const SMAA_WEIGHT_MEDIUM_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_medium.frag.spv");

const SMAA_EDGE_HIGH_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_edge_high.frag.spv");
const SMAA_WEIGHT_HIGH_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_high.vert.spv");
const SMAA_WEIGHT_HIGH_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_high.frag.spv");

const SMAA_EDGE_ULTRA_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_edge_ultra.frag.spv");
const SMAA_WEIGHT_ULTRA_VERT_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_ultra.vert.spv");
const SMAA_WEIGHT_ULTRA_FRAG_SPV: &[u8] =
    include_bytes!("../../../assets/shaders/vk/smaa_weight_ultra.frag.spv");

#[derive(Copy, Clone)]
struct ImageMeta {
    format: vk::Format,
    width: u32,
    height: u32,
}

#[derive(Copy, Clone)]
enum PendingVkJob {
    Bloom {
        src_img: u64,
        dst_img: u64,
        src_w: u32,
        src_h: u32,
        dst_w: u32,
        dst_h: u32,
        threshold: f32,
        intensity: f32,
        blur_size: f32,
    },
    Smaa {
        src_img: u64,
        dst_img: u64,
        width: u32,
        height: u32,
        quality: SmaaQuality,
        temporal: bool,
        final_post: FinalPostConfig,
    },
}

impl PendingVkJob {
    fn dst_img(&self) -> u64 {
        match *self {
            PendingVkJob::Bloom { dst_img, .. } => dst_img,
            PendingVkJob::Smaa { dst_img, .. } => dst_img,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
struct PrefilterPush {
    texel_size: [f32; 2],
    threshold: f32,
    intensity: f32,
    manual_srgb: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct FinalPostPush {
    rt_metrics: [f32; 4],
    params0: [f32; 4],
    params1: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct DownsamplePush {
    texel_size: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct UpsamplePush {
    texel_size: [f32; 2],
    radius: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct CompositePush {
    texel_size: [f32; 2],
    manual_srgb: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct MetricsPush {
    rt_metrics: [f32; 4],
}

fn as_bytes<T: Copy>(val: &T) -> &[u8] {
    unsafe { std::slice::from_raw_parts((val as *const T) as *const u8, std::mem::size_of::<T>()) }
}

pub(super) fn is_srgb_format(fmt: vk::Format) -> bool {
    matches!(
        fmt,
        vk::Format::R8G8B8A8_SRGB
            | vk::Format::B8G8R8A8_SRGB
            | vk::Format::A8B8G8R8_SRGB_PACK32
    )
}

pub(super) fn create_shader_module(device: &ash::Device, spv: &[u8]) -> Option<vk::ShaderModule> {
    if spv.len() % 4 != 0 {
        return None;
    }
    let words: Vec<u32> = spv
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let info = vk::ShaderModuleCreateInfo::default().code(&words);
    unsafe { device.create_shader_module(&info, None).ok() }
}

pub(super) fn find_memory_type(
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    type_filter: u32,
    properties: vk::MemoryPropertyFlags,
) -> Option<u32> {
    for i in 0..mem_props.memory_type_count {
        if (type_filter & (1 << i)) != 0
            && mem_props.memory_types[i as usize]
                .property_flags
                .contains(properties)
        {
            return Some(i);
        }
    }
    None
}

struct OwnedImage {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    width: u32,
    height: u32,
}

impl OwnedImage {
    fn new(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
    ) -> Option<Self> {
        Self::new_with_aspect(
            device,
            mem_props,
            width,
            height,
            format,
            usage,
            vk::ImageAspectFlags::COLOR,
        )
    }

    fn new_with_aspect(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        aspect_mask: vk::ImageAspectFlags,
    ) -> Option<Self> {
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { device.create_image(&info, None).ok()? };
        let req = unsafe { device.get_image_memory_requirements(image) };
        let mem_idx = find_memory_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| {
            find_memory_type(
                mem_props,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::empty(),
            )
        })?;
        let alloc_info = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_idx);
        let memory = unsafe {
            match device.allocate_memory(&alloc_info, None) {
                Ok(m) => m,
                Err(_) => {
                    device.destroy_image(image, None);
                    return None;
                }
            }
        };
        if unsafe { device.bind_image_memory(image, memory, 0) }.is_err() {
            unsafe {
                device.destroy_image(image, None);
                device.free_memory(memory, None);
            }
            return None;
        }
        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        let view = unsafe {
            match device.create_image_view(&view_info, None) {
                Ok(v) => v,
                Err(_) => {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    return None;
                }
            }
        };
        Some(Self {
            image,
            memory,
            view,
            width,
            height,
        })
    }

    fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

struct OwnedBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
}

impl OwnedBuffer {
    fn new_host_visible(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        size: vk::DeviceSize,
        usage: vk::BufferUsageFlags,
        data: &[u8],
    ) -> Option<Self> {
        let info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let buffer = unsafe { device.create_buffer(&info, None).ok()? };
        let req = unsafe { device.get_buffer_memory_requirements(buffer) };
        let mem_idx = find_memory_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_idx);
        let memory = unsafe {
            match device.allocate_memory(&alloc, None) {
                Ok(m) => m,
                Err(_) => {
                    device.destroy_buffer(buffer, None);
                    return None;
                }
            }
        };
        unsafe {
            if device.bind_buffer_memory(buffer, memory, 0).is_err() {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
                return None;
            }
            let ptr = match device.map_memory(memory, 0, size, vk::MemoryMapFlags::empty()) {
                Ok(p) => p as *mut u8,
                Err(_) => {
                    device.destroy_buffer(buffer, None);
                    device.free_memory(memory, None);
                    return None;
                }
            };
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len().min(size as usize));
            device.unmap_memory(memory);
        }
        Some(Self { buffer, memory })
    }

    fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
    }
}

fn create_render_pass(
    device: &ash::Device,
    format: vk::Format,
    load_op: vk::AttachmentLoadOp,
    initial_layout: vk::ImageLayout,
    final_layout: vk::ImageLayout,
) -> Option<vk::RenderPass> {
    let attachment = vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(load_op)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(initial_layout)
        .final_layout(final_layout);
    let color_ref = vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(std::slice::from_ref(&color_ref));
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::FRAGMENT_SHADER
                    | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::TRANSFER,
            )
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(
                vk::AccessFlags::SHADER_READ
                    | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::TRANSFER_WRITE,
            )
            .dst_access_mask(if load_op == vk::AttachmentLoadOp::LOAD {
                vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE
            } else {
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
            }),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    let info = vk::RenderPassCreateInfo::default()
        .attachments(std::slice::from_ref(&attachment))
        .subpasses(std::slice::from_ref(&subpass))
        .dependencies(&deps);
    unsafe { device.create_render_pass(&info, None).ok() }
}

fn create_smaa_render_pass(
    device: &ash::Device,
    color_format: vk::Format,
    color_load_op: vk::AttachmentLoadOp,
    stencil: Option<(
        vk::Format,
        vk::AttachmentLoadOp,
        vk::AttachmentStoreOp,
        vk::ImageLayout,
        vk::ImageLayout,
    )>,
) -> Option<vk::RenderPass> {
    let color_attach = vk::AttachmentDescription::default()
        .format(color_format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(color_load_op)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let color_ref = vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
    let ds_ref = vk::AttachmentReference::default()
        .attachment(1)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

    let mut attachments = vec![color_attach];
    let mut subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(std::slice::from_ref(&color_ref));

    let deps = if let Some((s_fmt, s_load, s_store, s_init, s_final)) = stencil {
        attachments.push(
            vk::AttachmentDescription::default()
                .format(s_fmt)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::DONT_CARE)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .stencil_load_op(s_load)
                .stencil_store_op(s_store)
                .initial_layout(s_init)
                .final_layout(s_final),
        );
        subpass = subpass.depth_stencil_attachment(&ds_ref);
        let is_writer = s_store == vk::AttachmentStoreOp::STORE;
        if is_writer {
            [
                vk::SubpassDependency::default()
                    .src_subpass(vk::SUBPASS_EXTERNAL)
                    .dst_subpass(0)
                    .src_stage_mask(
                        vk::PipelineStageFlags::FRAGMENT_SHADER
                            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .dst_stage_mask(
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .src_access_mask(
                        vk::AccessFlags::SHADER_READ
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    )
                    .dst_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    ),
                vk::SubpassDependency::default()
                    .src_subpass(0)
                    .dst_subpass(vk::SUBPASS_EXTERNAL)
                    .src_stage_mask(
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .dst_stage_mask(
                        vk::PipelineStageFlags::FRAGMENT_SHADER
                            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .src_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    )
                    .dst_access_mask(
                        vk::AccessFlags::SHADER_READ
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
                    ),
            ]
        } else {
            [
                vk::SubpassDependency::default()
                    .src_subpass(vk::SUBPASS_EXTERNAL)
                    .dst_subpass(0)
                    .src_stage_mask(
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .dst_stage_mask(
                        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                            | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                            | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    )
                    .src_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    )
                    .dst_access_mask(
                        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
                    ),
                vk::SubpassDependency::default()
                    .src_subpass(0)
                    .dst_subpass(vk::SUBPASS_EXTERNAL)
                    .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                    .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                    .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ),
            ]
        }
    } else {
        [
            vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags::SHADER_READ)
                .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
            vk::SubpassDependency::default()
                .src_subpass(0)
                .dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ),
        ]
    };

    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(std::slice::from_ref(&subpass))
        .dependencies(&deps);
    unsafe { device.create_render_pass(&info, None).ok() }
}

fn create_temporal_mrt_render_pass(
    device: &ash::Device,
    dst_format: vk::Format,
    history_format: vk::Format,
) -> Option<vk::RenderPass> {
    let attachments = [
        vk::AttachmentDescription::default()
            .format(dst_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
        vk::AttachmentDescription::default()
            .format(history_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::DONT_CARE)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
    ];
    let color_refs = [
        vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
        vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL),
    ];
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_refs);
    let deps = [
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags::SHADER_READ)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(std::slice::from_ref(&subpass))
        .dependencies(&deps);
    unsafe { device.create_render_pass(&info, None).ok() }
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum StencilMode {
    None,
    WriteEdge,
    TestEdge,
}

fn create_graphics_pipeline(
    device: &ash::Device,
    vert_spv: &[u8],
    frag_spv: &[u8],
    layout: vk::PipelineLayout,
    render_pass: vk::RenderPass,
    additive: bool,
) -> Option<vk::Pipeline> {
    create_graphics_pipeline_with_stencil(
        device,
        vert_spv,
        frag_spv,
        layout,
        render_pass,
        additive,
        StencilMode::None,
    )
}

fn create_graphics_pipeline_with_stencil(
    device: &ash::Device,
    vert_spv: &[u8],
    frag_spv: &[u8],
    layout: vk::PipelineLayout,
    render_pass: vk::RenderPass,
    additive: bool,
    stencil_mode: StencilMode,
) -> Option<vk::Pipeline> {
    create_graphics_pipeline_inner(
        device,
        vert_spv,
        frag_spv,
        layout,
        render_pass,
        additive,
        stencil_mode,
        1,
    )
}

fn create_graphics_pipeline_inner(
    device: &ash::Device,
    vert_spv: &[u8],
    frag_spv: &[u8],
    layout: vk::PipelineLayout,
    render_pass: vk::RenderPass,
    additive: bool,
    stencil_mode: StencilMode,
    color_attachment_count: usize,
) -> Option<vk::Pipeline> {
    let vs = create_shader_module(device, vert_spv)?;
    let fs = match create_shader_module(device, frag_spv) {
        Some(m) => m,
        None => {
            unsafe { device.destroy_shader_module(vs, None) };
            return None;
        }
    };

    let entry = c"main";
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(vs)
            .name(entry),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(fs)
            .name(entry),
    ];

    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport_state = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let blend_attach = if additive {
        vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA)
    } else {
        vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)
    };
    let blend_attaches = vec![blend_attach; color_attachment_count];
    let color_blend = vk::PipelineColorBlendStateCreateInfo::default()
        .attachments(&blend_attaches);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic =
        vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let depth_stencil = match stencil_mode {
        StencilMode::None => None,
        StencilMode::WriteEdge => {
            let op = vk::StencilOpState::default()
                .fail_op(vk::StencilOp::KEEP)
                .pass_op(vk::StencilOp::REPLACE)
                .depth_fail_op(vk::StencilOp::KEEP)
                .compare_op(vk::CompareOp::ALWAYS)
                .compare_mask(0xFF)
                .write_mask(0xFF)
                .reference(1);
            Some(
                vk::PipelineDepthStencilStateCreateInfo::default()
                    .depth_test_enable(false)
                    .depth_write_enable(false)
                    .stencil_test_enable(true)
                    .front(op)
                    .back(op),
            )
        }
        StencilMode::TestEdge => {
            let op = vk::StencilOpState::default()
                .fail_op(vk::StencilOp::KEEP)
                .pass_op(vk::StencilOp::KEEP)
                .depth_fail_op(vk::StencilOp::KEEP)
                .compare_op(vk::CompareOp::EQUAL)
                .compare_mask(0xFF)
                .write_mask(0x00)
                .reference(1);
            Some(
                vk::PipelineDepthStencilStateCreateInfo::default()
                    .depth_test_enable(false)
                    .depth_write_enable(false)
                    .stencil_test_enable(true)
                    .front(op)
                    .back(op),
            )
        }
    };

    let mut pipe_info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport_state)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .color_blend_state(&color_blend)
        .dynamic_state(&dynamic)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0);
    if let Some(ref ds) = depth_stencil {
        pipe_info = pipe_info.depth_stencil_state(ds);
    }

    let res = unsafe {
        device.create_graphics_pipelines(
            vk::PipelineCache::null(),
            std::slice::from_ref(&pipe_info),
            None,
        )
    };
    unsafe {
        device.destroy_shader_module(vs, None);
        device.destroy_shader_module(fs, None);
    }
    res.ok().and_then(|v| v.into_iter().next())
}

fn cmd_image_barrier(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    image: vk::Image,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) {
    let barrier = vk::ImageMemoryBarrier::default()
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })
        .src_access_mask(src_access)
        .dst_access_mask(dst_access);
    unsafe {
        device.cmd_pipeline_barrier(
            cmd,
            src_stage,
            dst_stage,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            std::slice::from_ref(&barrier),
        );
    }
}

fn begin_single_pass(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    rp: vk::RenderPass,
    fb: vk::Framebuffer,
    w: u32,
    h: u32,
    clear: Option<[f32; 4]>,
) {
    begin_single_pass_clear_ds(device, cmd, rp, fb, w, h, clear, None);
}

fn begin_single_pass_clear_ds(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    rp: vk::RenderPass,
    fb: vk::Framebuffer,
    w: u32,
    h: u32,
    clear: Option<[f32; 4]>,
    clear_stencil: Option<u32>,
) {
    let mut clear_vals: Vec<vk::ClearValue> = Vec::with_capacity(2);
    if let Some(c) = clear {
        clear_vals.push(vk::ClearValue {
            color: vk::ClearColorValue { float32: c },
        });
    }
    if let Some(s) = clear_stencil {
        clear_vals.push(vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: s,
            },
        });
    }
    let mut info = vk::RenderPassBeginInfo::default()
        .render_pass(rp)
        .framebuffer(fb)
        .render_area(vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: vk::Extent2D {
                width: w,
                height: h,
            },
        });
    if !clear_vals.is_empty() {
        info = info.clear_values(&clear_vals);
    }
    let vp = vk::Viewport {
        x: 0.0,
        y: 0.0,
        width: w as f32,
        height: h as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    let sc = vk::Rect2D {
        offset: vk::Offset2D { x: 0, y: 0 },
        extent: vk::Extent2D {
            width: w,
            height: h,
        },
    };
    unsafe {
        device.cmd_begin_render_pass(cmd, &info, vk::SubpassContents::INLINE);
        device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&vp));
        device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&sc));
    }
}

fn alloc_desc_set_1tex(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    view: vk::ImageView,
    sampler: vk::Sampler,
) -> Option<vk::DescriptorSet> {
    let alloc = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(pool)
        .set_layouts(std::slice::from_ref(&layout));
    let ds = unsafe { device.allocate_descriptor_sets(&alloc).ok()?.into_iter().next()? };
    let img_info = vk::DescriptorImageInfo::default()
        .sampler(sampler)
        .image_view(view)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let write = vk::WriteDescriptorSet::default()
        .dst_set(ds)
        .dst_binding(0)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .image_info(std::slice::from_ref(&img_info));
    unsafe { device.update_descriptor_sets(std::slice::from_ref(&write), &[]) };
    Some(ds)
}

fn alloc_desc_set_2tex(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    view0: vk::ImageView,
    smp0: vk::Sampler,
    view1: vk::ImageView,
    smp1: vk::Sampler,
) -> Option<vk::DescriptorSet> {
    let alloc = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(pool)
        .set_layouts(std::slice::from_ref(&layout));
    let ds = unsafe { device.allocate_descriptor_sets(&alloc).ok()?.into_iter().next()? };
    let info0 = vk::DescriptorImageInfo::default()
        .sampler(smp0)
        .image_view(view0)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let info1 = vk::DescriptorImageInfo::default()
        .sampler(smp1)
        .image_view(view1)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let writes = [
        vk::WriteDescriptorSet::default()
            .dst_set(ds)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&info0)),
        vk::WriteDescriptorSet::default()
            .dst_set(ds)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&info1)),
    ];
    unsafe { device.update_descriptor_sets(&writes, &[]) };
    Some(ds)
}

fn alloc_desc_set_3tex(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    view0: vk::ImageView,
    smp0: vk::Sampler,
    view1: vk::ImageView,
    smp1: vk::Sampler,
    view2: vk::ImageView,
    smp2: vk::Sampler,
) -> Option<vk::DescriptorSet> {
    let alloc = vk::DescriptorSetAllocateInfo::default()
        .descriptor_pool(pool)
        .set_layouts(std::slice::from_ref(&layout));
    let ds = unsafe { device.allocate_descriptor_sets(&alloc).ok()?.into_iter().next()? };
    let info0 = vk::DescriptorImageInfo::default()
        .sampler(smp0)
        .image_view(view0)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let info1 = vk::DescriptorImageInfo::default()
        .sampler(smp1)
        .image_view(view1)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let info2 = vk::DescriptorImageInfo::default()
        .sampler(smp2)
        .image_view(view2)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let writes = [
        vk::WriteDescriptorSet::default()
            .dst_set(ds)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&info0)),
        vk::WriteDescriptorSet::default()
            .dst_set(ds)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&info1)),
        vk::WriteDescriptorSet::default()
            .dst_set(ds)
            .dst_binding(2)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&info2)),
    ];
    unsafe { device.update_descriptor_sets(&writes, &[]) };
    Some(ds)
}

struct CachedExtImage {
    format: vk::Format,
    width: u32,
    height: u32,
    view: vk::ImageView,
    desc_1tex: Option<vk::DescriptorSet>,
    fb_by_format: HashMap<vk::Format, vk::Framebuffer>,
}

struct VkShared {
    device: ash::Device,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    linear_sampler: vk::Sampler,
    point_sampler: vk::Sampler,
    desc_pool: vk::DescriptorPool,
    set_layout_1: vk::DescriptorSetLayout,
    set_layout_2: vk::DescriptorSetLayout,
    set_layout_3: vk::DescriptorSetLayout,
    ext_images: HashMap<u64, CachedExtImage>,
}

impl VkShared {
    fn new(instance: &ash::Instance, phys: vk::PhysicalDevice, device: ash::Device) -> Option<Self> {
        let mem_props = unsafe { instance.get_physical_device_memory_properties(phys) };

        let smp_lin = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .max_lod(1.0);
        let linear_sampler = unsafe { device.create_sampler(&smp_lin, None).ok()? };

        let smp_pt = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .max_lod(1.0);
        let point_sampler = unsafe { device.create_sampler(&smp_pt, None).ok()? };

        let pool_size = vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(512);
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(256)
            .pool_sizes(std::slice::from_ref(&pool_size));
        let desc_pool = unsafe { device.create_descriptor_pool(&pool_info, None).ok()? };

        let mk_layout = |count: u32| -> Option<vk::DescriptorSetLayout> {
            let bindings: Vec<_> = (0..count)
                .map(|b| {
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(b)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                })
                .collect();
            let info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
            unsafe { device.create_descriptor_set_layout(&info, None).ok() }
        };

        let set_layout_1 = mk_layout(1)?;
        let set_layout_2 = mk_layout(2)?;
        let set_layout_3 = mk_layout(3)?;

        Some(Self {
            device,
            mem_props,
            linear_sampler,
            point_sampler,
            desc_pool,
            set_layout_1,
            set_layout_2,
            set_layout_3,
            ext_images: HashMap::new(),
        })
    }

    fn get_or_create_ext_image(
        &mut self,
        img_raw: u64,
        meta: ImageMeta,
    ) -> Option<&mut CachedExtImage> {
        let recreate = self
            .ext_images
            .get(&img_raw)
            .map(|c| c.format != meta.format || c.width != meta.width || c.height != meta.height)
            .unwrap_or(true);
        if recreate {
            self.remove_ext_image(img_raw);
            let view_info = vk::ImageViewCreateInfo::default()
                .image(vk::Image::from_raw(img_raw))
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(meta.format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            let view = unsafe { self.device.create_image_view(&view_info, None).ok()? };
            let desc_1tex = alloc_desc_set_1tex(
                &self.device,
                self.desc_pool,
                self.set_layout_1,
                view,
                self.linear_sampler,
            );
            self.ext_images.insert(
                img_raw,
                CachedExtImage {
                    format: meta.format,
                    width: meta.width,
                    height: meta.height,
                    view,
                    desc_1tex,
                    fb_by_format: HashMap::new(),
                },
            );
        }
        self.ext_images.get_mut(&img_raw)
    }

    fn get_or_create_ext_fb(
        &mut self,
        img_raw: u64,
        meta: ImageMeta,
        rp: vk::RenderPass,
    ) -> Option<vk::Framebuffer> {
        let view = {
            let entry = self.get_or_create_ext_image(img_raw, meta)?;
            if let Some(&fb) = entry.fb_by_format.get(&meta.format) {
                return Some(fb);
            }
            entry.view
        };
        let fb_info = vk::FramebufferCreateInfo::default()
            .render_pass(rp)
            .attachments(std::slice::from_ref(&view))
            .width(meta.width)
            .height(meta.height)
            .layers(1);
        let fb = unsafe { self.device.create_framebuffer(&fb_info, None).ok()? };
        if let Some(entry) = self.ext_images.get_mut(&img_raw) {
            entry.fb_by_format.insert(meta.format, fb);
        }
        Some(fb)
    }

    fn remove_ext_image(&mut self, img_raw: u64) {
        if let Some(old) = self.ext_images.remove(&img_raw) {
            unsafe {
                for (_, fb) in old.fb_by_format {
                    self.device.destroy_framebuffer(fb, None);
                }
                if let Some(ds) = old.desc_1tex {
                    let _ = self
                        .device
                        .free_descriptor_sets(self.desc_pool, std::slice::from_ref(&ds));
                }
                self.device.destroy_image_view(old.view, None);
            }
        }
    }

    fn destroy(&mut self) {
        let keys: Vec<u64> = self.ext_images.keys().copied().collect();
        for k in keys {
            self.remove_ext_image(k);
        }
        unsafe {
            self.device.destroy_descriptor_set_layout(self.set_layout_1, None);
            self.device.destroy_descriptor_set_layout(self.set_layout_2, None);
            self.device.destroy_descriptor_set_layout(self.set_layout_3, None);
            self.device.destroy_descriptor_pool(self.desc_pool, None);
            self.device.destroy_sampler(self.linear_sampler, None);
            self.device.destroy_sampler(self.point_sampler, None);
        }
    }
}

struct VkMipLevel {
    img: OwnedImage,
    fb_overwrite: vk::Framebuffer,
    fb_additive: vk::Framebuffer,
    desc_set: vk::DescriptorSet,
}

struct VkBloomPass {
    mip_format: vk::Format,
    rp_overwrite: vk::RenderPass,
    rp_additive: vk::RenderPass,
    rp_composite_by_fmt: HashMap<vk::Format, vk::RenderPass>,
    pipe_layout_prefilter: vk::PipelineLayout,
    pipe_layout_downsample: vk::PipelineLayout,
    pipe_layout_upsample: vk::PipelineLayout,
    pipe_layout_composite: vk::PipelineLayout,
    pipe_prefilter: vk::Pipeline,
    pipe_downsample: vk::Pipeline,
    pipe_upsample: vk::Pipeline,
    pipe_composite_by_fmt: HashMap<vk::Format, vk::Pipeline>,
    src_w: u32,
    src_h: u32,
    mips: Vec<VkMipLevel>,
}

fn pick_mip_format(instance: &ash::Instance, phys: vk::PhysicalDevice) -> vk::Format {
    let needed = vk::FormatFeatureFlags::COLOR_ATTACHMENT
        | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
    for fmt in [
        vk::Format::B10G11R11_UFLOAT_PACK32,
        vk::Format::R16G16B16A16_SFLOAT,
        vk::Format::R8G8B8A8_UNORM,
    ] {
        let props = unsafe { instance.get_physical_device_format_properties(phys, fmt) };
        if props.optimal_tiling_features.contains(needed) {
            return fmt;
        }
    }
    vk::Format::R8G8B8A8_UNORM
}

fn create_push_layout(
    device: &ash::Device,
    set_layout: vk::DescriptorSetLayout,
    push_size: u32,
    stages: vk::ShaderStageFlags,
) -> Option<vk::PipelineLayout> {
    let range = vk::PushConstantRange::default()
        .stage_flags(stages)
        .offset(0)
        .size(push_size);
    let info = vk::PipelineLayoutCreateInfo::default()
        .set_layouts(std::slice::from_ref(&set_layout))
        .push_constant_ranges(std::slice::from_ref(&range));
    unsafe { device.create_pipeline_layout(&info, None).ok() }
}

impl VkBloomPass {
    fn new(instance: &ash::Instance, phys: vk::PhysicalDevice, shared: &VkShared) -> Option<Self> {
        let device = &shared.device;
        let mip_format = pick_mip_format(instance, phys);

        let rp_overwrite = create_render_pass(
            device,
            mip_format,
            vk::AttachmentLoadOp::DONT_CARE,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        )?;
        let rp_additive = create_render_pass(
            device,
            mip_format,
            vk::AttachmentLoadOp::LOAD,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        )?;

        let pipe_layout_prefilter = create_push_layout(
            device,
            shared.set_layout_1,
            std::mem::size_of::<PrefilterPush>() as u32,
            vk::ShaderStageFlags::FRAGMENT,
        )?;
        let pipe_layout_downsample = create_push_layout(
            device,
            shared.set_layout_1,
            std::mem::size_of::<DownsamplePush>() as u32,
            vk::ShaderStageFlags::FRAGMENT,
        )?;
        let pipe_layout_upsample = create_push_layout(
            device,
            shared.set_layout_1,
            std::mem::size_of::<UpsamplePush>() as u32,
            vk::ShaderStageFlags::FRAGMENT,
        )?;
        let pipe_layout_composite = create_push_layout(
            device,
            shared.set_layout_1,
            std::mem::size_of::<CompositePush>() as u32,
            vk::ShaderStageFlags::FRAGMENT,
        )?;

        let pipe_prefilter = create_graphics_pipeline(
            device,
            QUAD_VERT_SPV,
            BLOOM_PREFILTER_SPV,
            pipe_layout_prefilter,
            rp_overwrite,
            false,
        )?;
        let pipe_downsample = create_graphics_pipeline(
            device,
            QUAD_VERT_SPV,
            BLOOM_DOWNSAMPLE_SPV,
            pipe_layout_downsample,
            rp_overwrite,
            false,
        )?;
        let pipe_upsample = create_graphics_pipeline(
            device,
            QUAD_VERT_SPV,
            BLOOM_UPSAMPLE_SPV,
            pipe_layout_upsample,
            rp_additive,
            true,
        )?;

        info!("Improved Bloom (Vulkan) initialized (mip_fmt={})", mip_format.as_raw());
        Some(Self {
            mip_format,
            rp_overwrite,
            rp_additive,
            rp_composite_by_fmt: HashMap::new(),
            pipe_layout_prefilter,
            pipe_layout_downsample,
            pipe_layout_upsample,
            pipe_layout_composite,
            pipe_prefilter,
            pipe_downsample,
            pipe_upsample,
            pipe_composite_by_fmt: HashMap::new(),
            src_w: 0,
            src_h: 0,
            mips: Vec::new(),
        })
    }

    fn ensure_composite_for_fmt(
        &mut self,
        device: &ash::Device,
        fmt: vk::Format,
    ) -> Option<(vk::RenderPass, vk::Pipeline)> {
        if let (Some(&rp), Some(&pipe)) = (
            self.rp_composite_by_fmt.get(&fmt),
            self.pipe_composite_by_fmt.get(&fmt),
        ) {
            return Some((rp, pipe));
        }
        let rp = create_render_pass(
            device,
            fmt,
            vk::AttachmentLoadOp::DONT_CARE,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        )?;
        let pipe = create_graphics_pipeline(
            device,
            QUAD_VERT_SPV,
            BLOOM_COMPOSITE_SPV,
            self.pipe_layout_composite,
            rp,
            false,
        )?;
        self.rp_composite_by_fmt.insert(fmt, rp);
        self.pipe_composite_by_fmt.insert(fmt, pipe);
        Some((rp, pipe))
    }

    fn ensure_mips(&mut self, shared: &VkShared, src_w: u32, src_h: u32) -> bool {
        if self.src_w == src_w && self.src_h == src_h && self.mips.len() == MIP_COUNT {
            return true;
        }
        self.free_mips(shared);

        let mut mw = (src_w / 2).max(1);
        let mut mh = (src_h / 2).max(1);
        for _ in 0..MIP_COUNT {
            let Some(img) = OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                mw,
                mh,
                self.mip_format,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            ) else {
                self.free_mips(shared);
                return false;
            };
            let fb_ow_info = vk::FramebufferCreateInfo::default()
                .render_pass(self.rp_overwrite)
                .attachments(std::slice::from_ref(&img.view))
                .width(mw)
                .height(mh)
                .layers(1);
            let fb_add_info = vk::FramebufferCreateInfo::default()
                .render_pass(self.rp_additive)
                .attachments(std::slice::from_ref(&img.view))
                .width(mw)
                .height(mh)
                .layers(1);
            let fb_overwrite = match unsafe { shared.device.create_framebuffer(&fb_ow_info, None) } {
                Ok(f) => f,
                Err(_) => {
                    img.destroy(&shared.device);
                    self.free_mips(shared);
                    return false;
                }
            };
            let fb_additive = match unsafe { shared.device.create_framebuffer(&fb_add_info, None) } {
                Ok(f) => f,
                Err(_) => {
                    unsafe { shared.device.destroy_framebuffer(fb_overwrite, None) };
                    img.destroy(&shared.device);
                    self.free_mips(shared);
                    return false;
                }
            };
            let Some(desc_set) = alloc_desc_set_1tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_1,
                img.view,
                shared.linear_sampler,
            ) else {
                unsafe {
                    shared.device.destroy_framebuffer(fb_overwrite, None);
                    shared.device.destroy_framebuffer(fb_additive, None);
                }
                img.destroy(&shared.device);
                self.free_mips(shared);
                return false;
            };

            self.mips.push(VkMipLevel {
                img,
                fb_overwrite,
                fb_additive,
                desc_set,
            });
            mw = (mw / 2).max(1);
            mh = (mh / 2).max(1);
        }

        self.src_w = src_w;
        self.src_h = src_h;
        true
    }

    fn free_mips(&mut self, shared: &VkShared) {
        for m in self.mips.drain(..) {
            unsafe {
                let _ = shared.device.free_descriptor_sets(
                    shared.desc_pool,
                    std::slice::from_ref(&m.desc_set),
                );
                shared.device.destroy_framebuffer(m.fb_overwrite, None);
                shared.device.destroy_framebuffer(m.fb_additive, None);
            }
            m.img.destroy(&shared.device);
        }
        self.src_w = 0;
        self.src_h = 0;
    }

    fn record(
        &mut self,
        shared: &mut VkShared,
        cmd: vk::CommandBuffer,
        src_img: u64,
        src_meta: ImageMeta,
        dst_img: u64,
        dst_meta: ImageMeta,
        threshold: f32,
        intensity: f32,
        blur_size: f32,
    ) {
        if !self.ensure_mips(shared, src_meta.width, src_meta.height) {
            return;
        }
        let Some((rp_comp, pipe_comp)) = self.ensure_composite_for_fmt(&shared.device, dst_meta.format)
        else {
            return;
        };
        let Some(src_ds) = shared
            .get_or_create_ext_image(src_img, src_meta)
            .and_then(|c| c.desc_1tex)
        else {
            return;
        };
        let Some(dst_fb) = shared.get_or_create_ext_fb(dst_img, dst_meta, rp_comp) else {
            return;
        };

        let device = &shared.device;
        // Scale mip-chain step sizes relative to PC's 1080p reference so Android's
        // 720p cap matches PC's screen-space halo width without extra GPU cost.
        // Keep prefilter at 1.0 (zero Nyquist aliasing) and floor downsample at 0.75.
        let ref_scale = (src_meta.width.min(src_meta.height) as f32 / 1080.0).clamp(0.5, 1.0);
        let down_scale = ref_scale.max(0.75);
        let radius = (0.9 + blur_size * 0.14).clamp(1.0, 1.35) * ref_scale;
        let pre_srgb = if is_srgb_format(src_meta.format) {
            0.0
        } else {
            1.0
        };
        let comp_srgb = if is_srgb_format(dst_meta.format) {
            0.0
        } else {
            1.0
        };

        unsafe {
            // 1. Prefilter src_img -> mip[0]
            let pc_pre = PrefilterPush {
                texel_size: [
                    1.0 / src_meta.width.max(1) as f32,
                    1.0 / src_meta.height.max(1) as f32,
                ],
                threshold,
                intensity,
                manual_srgb: pre_srgb,
            };
            begin_single_pass(
                device,
                cmd,
                self.rp_overwrite,
                self.mips[0].fb_overwrite,
                self.mips[0].img.width,
                self.mips[0].img.height,
                None,
            );
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_prefilter);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipe_layout_prefilter,
                0,
                std::slice::from_ref(&src_ds),
                &[],
            );
            device.cmd_push_constants(
                cmd,
                self.pipe_layout_prefilter,
                vk::ShaderStageFlags::FRAGMENT,
                0,
                as_bytes(&pc_pre),
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);
            device.cmd_end_render_pass(cmd);

            // 2. Downsample mip[i-1] -> mip[i]
            for i in 1..MIP_COUNT {
                let pc_down = DownsamplePush {
                    texel_size: [
                        down_scale / self.mips[i - 1].img.width.max(1) as f32,
                        down_scale / self.mips[i - 1].img.height.max(1) as f32,
                    ],
                };
                begin_single_pass(
                    device,
                    cmd,
                    self.rp_overwrite,
                    self.mips[i].fb_overwrite,
                    self.mips[i].img.width,
                    self.mips[i].img.height,
                    None,
                );
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_downsample);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_downsample,
                    0,
                    std::slice::from_ref(&self.mips[i - 1].desc_set),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_downsample,
                    vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&pc_down),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            }

            // 3. Additive tent upsample mip[i+1] -> mip[i]
            for i in (0..MIP_COUNT - 1).rev() {
                let pc_up = UpsamplePush {
                    texel_size: [
                        1.0 / self.mips[i + 1].img.width.max(1) as f32,
                        1.0 / self.mips[i + 1].img.height.max(1) as f32,
                    ],
                    radius,
                };
                begin_single_pass(
                    device,
                    cmd,
                    self.rp_additive,
                    self.mips[i].fb_additive,
                    self.mips[i].img.width,
                    self.mips[i].img.height,
                    None,
                );
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipe_upsample);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_upsample,
                    0,
                    std::slice::from_ref(&self.mips[i + 1].desc_set),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_upsample,
                    vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&pc_up),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            }

            // 4. Composite mip[0] -> dst_img (finalLayout = SHADER_READ_ONLY_OPTIMAL)
            let comp_scale = 1.25 * ref_scale;
            let comp_tx = (comp_scale / self.mips[0].img.width.max(1) as f32)
                .max(0.75 * ref_scale / dst_meta.width.max(1) as f32);
            let comp_ty = (comp_scale / self.mips[0].img.height.max(1) as f32)
                .max(0.75 * ref_scale / dst_meta.height.max(1) as f32);
            let pc_comp = CompositePush {
                texel_size: [comp_tx, comp_ty],
                manual_srgb: comp_srgb,
            };
            begin_single_pass(
                device,
                cmd,
                rp_comp,
                dst_fb,
                dst_meta.width,
                dst_meta.height,
                None,
            );
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe_comp);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipe_layout_composite,
                0,
                std::slice::from_ref(&self.mips[0].desc_set),
                &[],
            );
            device.cmd_push_constants(
                cmd,
                self.pipe_layout_composite,
                vk::ShaderStageFlags::FRAGMENT,
                0,
                as_bytes(&pc_comp),
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);
            device.cmd_end_render_pass(cmd);
        }
    }

    fn destroy(&mut self, shared: &VkShared) {
        self.free_mips(shared);
        unsafe {
            for (_, p) in self.pipe_composite_by_fmt.drain() {
                shared.device.destroy_pipeline(p, None);
            }
            for (_, rp) in self.rp_composite_by_fmt.drain() {
                shared.device.destroy_render_pass(rp, None);
            }
            shared.device.destroy_pipeline(self.pipe_prefilter, None);
            shared.device.destroy_pipeline(self.pipe_downsample, None);
            shared.device.destroy_pipeline(self.pipe_upsample, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_prefilter, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_downsample, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_upsample, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_composite, None);
            shared.device.destroy_render_pass(self.rp_overwrite, None);
            shared.device.destroy_render_pass(self.rp_additive, None);
        }
    }
}

struct VkSmaaPresetPipes {
    quality: SmaaQuality,
    edge_pipe: vk::Pipeline,
    weight_pipe: vk::Pipeline,
}

impl VkSmaaPresetPipes {
    fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.edge_pipe, None);
            device.destroy_pipeline(self.weight_pipe, None);
        }
    }
}

struct VkSmaaTemporalState {
    history_imgs: [OwnedImage; 2],
    history_idx: usize,
    has_history: bool,
    temporal_ds: [vk::DescriptorSet; 2],
    mrt_fbs: HashMap<u64, [vk::Framebuffer; 2]>,
}

impl VkSmaaTemporalState {
    fn destroy(&mut self, shared: &VkShared) {
        unsafe {
            for (_, fbs) in self.mrt_fbs.drain() {
                shared.device.destroy_framebuffer(fbs[0], None);
                shared.device.destroy_framebuffer(fbs[1], None);
            }
            let _ = shared
                .device
                .free_descriptor_sets(shared.desc_pool, &self.temporal_ds);
        }
        self.history_imgs[0].destroy(&shared.device);
        self.history_imgs[1].destroy(&shared.device);
    }
}

struct VkSmaaTargets {
    width: u32,
    height: u32,
    edges_img: OwnedImage,
    edges_fb: vk::Framebuffer,
    edges_ds: vk::DescriptorSet,
    blend_img: OwnedImage,
    blend_fb: vk::Framebuffer,
    stencil_img: Option<OwnedImage>,
    aa_scratch_img: OwnedImage,
    aa_scratch_fb: vk::Framebuffer,
    aa_scratch_ds: vk::DescriptorSet,
    temporal: Option<VkSmaaTemporalState>,
    blend_ds_by_src: HashMap<u64, vk::DescriptorSet>,
}

impl VkSmaaTargets {
    fn remove_ext_image(&mut self, shared: &VkShared, img_raw: u64) {
        if let Some(ds) = self.blend_ds_by_src.remove(&img_raw) {
            unsafe {
                let _ = shared
                    .device
                    .free_descriptor_sets(shared.desc_pool, std::slice::from_ref(&ds));
            }
        }
        if let Some(ref mut ts) = self.temporal {
            if let Some(fbs) = ts.mrt_fbs.remove(&img_raw) {
                unsafe {
                    shared.device.destroy_framebuffer(fbs[0], None);
                    shared.device.destroy_framebuffer(fbs[1], None);
                }
            }
        }
    }

    fn destroy(&mut self, shared: &VkShared) {
        if let Some(mut ts) = self.temporal.take() {
            ts.destroy(shared);
        }
        unsafe {
            for (_, ds) in self.blend_ds_by_src.drain() {
                let _ = shared
                    .device
                    .free_descriptor_sets(shared.desc_pool, std::slice::from_ref(&ds));
            }
            let _ = shared
                .device
                .free_descriptor_sets(shared.desc_pool, &[self.edges_ds, self.aa_scratch_ds]);
            shared.device.destroy_framebuffer(self.edges_fb, None);
            shared.device.destroy_framebuffer(self.blend_fb, None);
            shared.device.destroy_framebuffer(self.aa_scratch_fb, None);
        }
        self.edges_img.destroy(&shared.device);
        self.blend_img.destroy(&shared.device);
        if let Some(ref s) = self.stencil_img {
            s.destroy(&shared.device);
        }
        self.aa_scratch_img.destroy(&shared.device);
    }

    fn ensure_temporal(&mut self, shared: &VkShared) -> Option<&mut VkSmaaTemporalState> {
        if self.temporal.is_none() {
            let h0 = OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                self.width,
                self.height,
                vk::Format::R8G8B8A8_UNORM,
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::SAMPLED,
            )?;
            let h1 = match OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                self.width,
                self.height,
                vk::Format::R8G8B8A8_UNORM,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            ) {
                Some(img) => img,
                None => {
                    h0.destroy(&shared.device);
                    return None;
                }
            };
            let Some(ds0) = alloc_desc_set_2tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_2,
                self.aa_scratch_img.view,
                shared.point_sampler,
                h0.view,
                shared.point_sampler,
            ) else {
                h0.destroy(&shared.device);
                h1.destroy(&shared.device);
                return None;
            };
            let Some(ds1) = alloc_desc_set_2tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_2,
                self.aa_scratch_img.view,
                shared.point_sampler,
                h1.view,
                shared.point_sampler,
            ) else {
                unsafe {
                    let _ = shared
                        .device
                        .free_descriptor_sets(shared.desc_pool, std::slice::from_ref(&ds0));
                }
                h0.destroy(&shared.device);
                h1.destroy(&shared.device);
                return None;
            };
            self.temporal = Some(VkSmaaTemporalState {
                history_imgs: [h0, h1],
                history_idx: 0,
                has_history: false,
                temporal_ds: [ds0, ds1],
                mrt_fbs: HashMap::new(),
            });
        }
        self.temporal.as_mut()
    }
}

struct VkSmaaPass {
    edges_format: vk::Format,
    stencil_format: Option<(vk::Format, vk::ImageAspectFlags)>,
    area_img: OwnedImage,
    search_img: OwnedImage,
    lut_staging: OwnedBuffer,
    area_offset: vk::DeviceSize,
    search_offset: vk::DeviceSize,
    area_expand_rgba8: bool,
    search_expand_rgba8: bool,
    luts_uploaded: bool,
    rp_edges: vk::RenderPass,
    rp_blend: vk::RenderPass,
    rp_scratch: vk::RenderPass,
    rp_out_by_fmt: HashMap<vk::Format, vk::RenderPass>,
    rp_temporal_by_fmt: HashMap<vk::Format, vk::RenderPass>,
    pipe_layout_1: vk::PipelineLayout,
    pipe_layout_2: vk::PipelineLayout,
    pipe_layout_3: vk::PipelineLayout,
    pipe_layout_fp: vk::PipelineLayout,
    pipe_fxaa_scratch: vk::Pipeline,
    pipe_smaa_blend_scratch: vk::Pipeline,
    pipe_fxaa_by_fmt: HashMap<vk::Format, vk::Pipeline>,
    pipe_smaa_blend_by_fmt: HashMap<vk::Format, vk::Pipeline>,
    pipe_temporal_by_fmt: HashMap<vk::Format, vk::Pipeline>,
    pipe_fp_by_fmt: HashMap<vk::Format, vk::Pipeline>,
    preset_pipes: Option<VkSmaaPresetPipes>,
    targets: Vec<VkSmaaTargets>,
}

fn supports_sampled_linear(instance: &ash::Instance, phys: vk::PhysicalDevice, fmt: vk::Format) -> bool {
    let props = unsafe { instance.get_physical_device_format_properties(phys, fmt) };
    props
        .optimal_tiling_features
        .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR)
}

fn supports_color_rt(instance: &ash::Instance, phys: vk::PhysicalDevice, fmt: vk::Format) -> bool {
    let needed = vk::FormatFeatureFlags::COLOR_ATTACHMENT
        | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR;
    let props = unsafe { instance.get_physical_device_format_properties(phys, fmt) };
    props.optimal_tiling_features.contains(needed)
}

impl VkSmaaPass {
    fn new(instance: &ash::Instance, phys: vk::PhysicalDevice, shared: &VkShared) -> Option<Self> {
        let device = &shared.device;
        let edges_format = if supports_color_rt(instance, phys, vk::Format::R8G8_UNORM) {
            vk::Format::R8G8_UNORM
        } else {
            vk::Format::R8G8B8A8_UNORM
        };

        let stencil_format = [
            (vk::Format::S8_UINT, vk::ImageAspectFlags::STENCIL),
            (
                vk::Format::D24_UNORM_S8_UINT,
                vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL,
            ),
            (
                vk::Format::D32_SFLOAT_S8_UINT,
                vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL,
            ),
        ]
        .into_iter()
        .find(|(fmt, _)| {
            let props = unsafe { instance.get_physical_device_format_properties(phys, *fmt) };
            props
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
        });

        let area_expand_rgba8 = !supports_sampled_linear(instance, phys, vk::Format::R8G8_UNORM);
        let area_fmt = if area_expand_rgba8 {
            vk::Format::R8G8B8A8_UNORM
        } else {
            vk::Format::R8G8_UNORM
        };
        let search_expand_rgba8 = !unsafe {
            instance
                .get_physical_device_format_properties(phys, vk::Format::R8_UNORM)
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE)
        };
        let search_fmt = if search_expand_rgba8 {
            vk::Format::R8G8B8A8_UNORM
        } else {
            vk::Format::R8_UNORM
        };

        let area_img = OwnedImage::new(
            device,
            &shared.mem_props,
            160,
            560,
            area_fmt,
            vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
        )?;
        let search_img = OwnedImage::new(
            device,
            &shared.mem_props,
            64,
            16,
            search_fmt,
            vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
        )?;

        let mut staging_bytes = Vec::with_capacity(160 * 560 * 4 + 64 * 16 * 4 + 16);
        let area_offset = 0u64;
        if area_expand_rgba8 {
            for px in AREA_TEX_BYTES.chunks_exact(2) {
                staging_bytes.extend_from_slice(&[px[0], px[1], 0, 255]);
            }
        } else {
            staging_bytes.extend_from_slice(AREA_TEX_BYTES);
        }
        while staging_bytes.len() % 16 != 0 {
            staging_bytes.push(0);
        }
        let search_offset = staging_bytes.len() as vk::DeviceSize;
        if search_expand_rgba8 {
            for &b in SEARCH_TEX_BYTES {
                staging_bytes.extend_from_slice(&[b, 0, 0, 255]);
            }
        } else {
            staging_bytes.extend_from_slice(SEARCH_TEX_BYTES);
        }

        let lut_staging = OwnedBuffer::new_host_visible(
            device,
            &shared.mem_props,
            staging_bytes.len() as vk::DeviceSize,
            vk::BufferUsageFlags::TRANSFER_SRC,
            &staging_bytes,
        )?;

        let rp_edges = create_smaa_render_pass(
            device,
            edges_format,
            vk::AttachmentLoadOp::CLEAR,
            stencil_format.map(|(fmt, _)| {
                (
                    fmt,
                    vk::AttachmentLoadOp::CLEAR,
                    vk::AttachmentStoreOp::STORE,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                )
            }),
        )?;
        let rp_blend = create_smaa_render_pass(
            device,
            vk::Format::R8G8B8A8_UNORM,
            vk::AttachmentLoadOp::CLEAR,
            stencil_format.map(|(fmt, _)| {
                (
                    fmt,
                    vk::AttachmentLoadOp::LOAD,
                    vk::AttachmentStoreOp::DONT_CARE,
                    vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                    vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                )
            }),
        )?;
        let rp_scratch = create_smaa_render_pass(
            device,
            vk::Format::R8G8B8A8_UNORM,
            vk::AttachmentLoadOp::DONT_CARE,
            None,
        )?;

        let push_sz = std::mem::size_of::<MetricsPush>() as u32;
        let pipe_layout_1 = create_push_layout(
            device,
            shared.set_layout_1,
            push_sz,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        )?;
        let pipe_layout_2 = create_push_layout(
            device,
            shared.set_layout_2,
            push_sz,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        )?;
        let pipe_layout_3 = create_push_layout(
            device,
            shared.set_layout_3,
            push_sz,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        )?;
        let fp_push_sz = std::mem::size_of::<FinalPostPush>() as u32;
        let pipe_layout_fp = create_push_layout(
            device,
            shared.set_layout_1,
            fp_push_sz,
            vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        )?;

        let pipe_fxaa_scratch = create_graphics_pipeline(
            device,
            QUAD_VERT_SPV,
            FXAA_FRAG_SPV,
            pipe_layout_1,
            rp_scratch,
            false,
        )?;
        let pipe_smaa_blend_scratch = create_graphics_pipeline(
            device,
            SMAA_BLEND_VERT_SPV,
            SMAA_BLEND_FRAG_SPV,
            pipe_layout_2,
            rp_scratch,
            false,
        )?;

        info!(
            "Scene-Only SMAA/FXAA (Vulkan) initialized (stencil_fmt={:?})",
            stencil_format.map(|(f, _)| f.as_raw())
        );
        Some(Self {
            edges_format,
            stencil_format,
            area_img,
            search_img,
            lut_staging,
            area_offset,
            search_offset,
            area_expand_rgba8,
            search_expand_rgba8,
            luts_uploaded: false,
            rp_edges,
            rp_blend,
            rp_scratch,
            rp_out_by_fmt: HashMap::new(),
            rp_temporal_by_fmt: HashMap::new(),
            pipe_layout_1,
            pipe_layout_2,
            pipe_layout_3,
            pipe_layout_fp,
            pipe_fxaa_scratch,
            pipe_smaa_blend_scratch,
            pipe_fxaa_by_fmt: HashMap::new(),
            pipe_smaa_blend_by_fmt: HashMap::new(),
            pipe_temporal_by_fmt: HashMap::new(),
            pipe_fp_by_fmt: HashMap::new(),
            preset_pipes: None,
            targets: Vec::with_capacity(3),
        })
    }

    fn ensure_out_pipelines(
        &mut self,
        device: &ash::Device,
        fmt: vk::Format,
    ) -> Option<(vk::RenderPass, vk::RenderPass, vk::Pipeline, vk::Pipeline, vk::Pipeline, vk::Pipeline)> {
        let rp = if let Some(&existing) = self.rp_out_by_fmt.get(&fmt) {
            existing
        } else {
            let rp = create_render_pass(
                device,
                fmt,
                vk::AttachmentLoadOp::DONT_CARE,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            )?;
            self.rp_out_by_fmt.insert(fmt, rp);
            rp
        };

        let rp_temporal = if let Some(&existing) = self.rp_temporal_by_fmt.get(&fmt) {
            existing
        } else {
            let rpt = create_temporal_mrt_render_pass(device, fmt, vk::Format::R8G8B8A8_UNORM)?;
            self.rp_temporal_by_fmt.insert(fmt, rpt);
            rpt
        };

        let fxaa = if let Some(&p) = self.pipe_fxaa_by_fmt.get(&fmt) {
            p
        } else {
            let p = create_graphics_pipeline(
                device,
                QUAD_VERT_SPV,
                FXAA_FRAG_SPV,
                self.pipe_layout_1,
                rp,
                false,
            )?;
            self.pipe_fxaa_by_fmt.insert(fmt, p);
            p
        };

        let blend = if let Some(&p) = self.pipe_smaa_blend_by_fmt.get(&fmt) {
            p
        } else {
            let p = create_graphics_pipeline(
                device,
                SMAA_BLEND_VERT_SPV,
                SMAA_BLEND_FRAG_SPV,
                self.pipe_layout_2,
                rp,
                false,
            )?;
            self.pipe_smaa_blend_by_fmt.insert(fmt, p);
            p
        };

        let temporal = if let Some(&p) = self.pipe_temporal_by_fmt.get(&fmt) {
            p
        } else {
            let p = create_graphics_pipeline_inner(
                device,
                QUAD_VERT_SPV,
                SMAA_TEMPORAL_SPV,
                self.pipe_layout_2,
                rp_temporal,
                false,
                StencilMode::None,
                2,
            )?;
            self.pipe_temporal_by_fmt.insert(fmt, p);
            p
        };

        let final_post = if let Some(&p) = self.pipe_fp_by_fmt.get(&fmt) {
            p
        } else {
            let p = create_graphics_pipeline(
                device,
                QUAD_VERT_SPV,
                FINAL_POST_FRAG_SPV,
                self.pipe_layout_fp,
                rp,
                false,
            )?;
            self.pipe_fp_by_fmt.insert(fmt, p);
            p
        };

        Some((rp, rp_temporal, fxaa, blend, temporal, final_post))
    }

    fn ensure_preset(&mut self, device: &ash::Device, quality: SmaaQuality) -> Option<&VkSmaaPresetPipes> {
        if self.preset_pipes.as_ref().map(|p| p.quality) != Some(quality) {
            if let Some(old) = self.preset_pipes.take() {
                old.destroy(device);
            }
            let (edge_frag, w_vert, w_frag) = match quality {
                SmaaQuality::Off | SmaaQuality::Fxaa => return None,
                SmaaQuality::Low => (
                    SMAA_EDGE_LOW_SPV,
                    SMAA_WEIGHT_LOW_VERT_SPV,
                    SMAA_WEIGHT_LOW_FRAG_SPV,
                ),
                SmaaQuality::Medium => (
                    SMAA_EDGE_MEDIUM_SPV,
                    SMAA_WEIGHT_MEDIUM_VERT_SPV,
                    SMAA_WEIGHT_MEDIUM_FRAG_SPV,
                ),
                SmaaQuality::High => (
                    SMAA_EDGE_HIGH_SPV,
                    SMAA_WEIGHT_HIGH_VERT_SPV,
                    SMAA_WEIGHT_HIGH_FRAG_SPV,
                ),
                SmaaQuality::Ultra => (
                    SMAA_EDGE_ULTRA_SPV,
                    SMAA_WEIGHT_ULTRA_VERT_SPV,
                    SMAA_WEIGHT_ULTRA_FRAG_SPV,
                ),
            };
            let (edge_stencil, weight_stencil) = if self.stencil_format.is_some() {
                (StencilMode::WriteEdge, StencilMode::TestEdge)
            } else {
                (StencilMode::None, StencilMode::None)
            };
            let edge_pipe = create_graphics_pipeline_with_stencil(
                device,
                SMAA_EDGE_VERT_SPV,
                edge_frag,
                self.pipe_layout_1,
                self.rp_edges,
                false,
                edge_stencil,
            )?;
            let weight_pipe = create_graphics_pipeline_with_stencil(
                device,
                w_vert,
                w_frag,
                self.pipe_layout_3,
                self.rp_blend,
                false,
                weight_stencil,
            )
            .or_else(|| {
                unsafe { device.destroy_pipeline(edge_pipe, None) };
                None
            })?;
            self.preset_pipes = Some(VkSmaaPresetPipes {
                quality,
                edge_pipe,
                weight_pipe,
            });
        }
        self.preset_pipes.as_ref()
    }

    fn ensure_targets(&mut self, shared: &VkShared, width: u32, height: u32) -> Option<usize> {
        if let Some(pos) = self
            .targets
            .iter()
            .position(|t| t.width == width && t.height == height)
        {
            // Keep most recently used target at the back for LRU eviction.
            let last = self.targets.len() - 1;
            if pos != last {
                let entry = self.targets.remove(pos);
                self.targets.push(entry);
            }
            return Some(last);
        }
        {
            if self.targets.len() >= 3 {
                let mut old = self.targets.remove(0);
                old.destroy(shared);
            }
            let edges_img = OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                width,
                height,
                self.edges_format,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            )?;
            let blend_img = OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                width,
                height,
                vk::Format::R8G8B8A8_UNORM,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            )?;
            let stencil_img = match self.stencil_format {
                Some((s_fmt, s_aspect)) => Some(OwnedImage::new_with_aspect(
                    &shared.device,
                    &shared.mem_props,
                    width,
                    height,
                    s_fmt,
                    vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
                    s_aspect,
                )?),
                None => None,
            };
            let aa_scratch_img = OwnedImage::new(
                &shared.device,
                &shared.mem_props,
                width,
                height,
                vk::Format::R8G8B8A8_UNORM,
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::TRANSFER_DST,
            )?;

            let edges_attachments: Vec<vk::ImageView> = match stencil_img {
                Some(ref s) => vec![edges_img.view, s.view],
                None => vec![edges_img.view],
            };
            let blend_attachments: Vec<vk::ImageView> = match stencil_img {
                Some(ref s) => vec![blend_img.view, s.view],
                None => vec![blend_img.view],
            };

            let edges_fb = unsafe {
                shared
                    .device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.rp_edges)
                            .attachments(&edges_attachments)
                            .width(width)
                            .height(height)
                            .layers(1),
                        None,
                    )
                    .ok()?
            };
            let blend_fb = unsafe {
                shared
                    .device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.rp_blend)
                            .attachments(&blend_attachments)
                            .width(width)
                            .height(height)
                            .layers(1),
                        None,
                    )
                    .ok()?
            };
            let aa_scratch_fb = unsafe {
                shared
                    .device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.rp_scratch)
                            .attachments(std::slice::from_ref(&aa_scratch_img.view))
                            .width(width)
                            .height(height)
                            .layers(1),
                        None,
                    )
                    .ok()?
            };

            let edges_ds = alloc_desc_set_3tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_3,
                edges_img.view,
                shared.linear_sampler,
                self.area_img.view,
                shared.linear_sampler,
                self.search_img.view,
                shared.point_sampler,
            )?;
            let aa_scratch_ds = alloc_desc_set_1tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_1,
                aa_scratch_img.view,
                shared.linear_sampler,
            )?;

            self.targets.push(VkSmaaTargets {
                width,
                height,
                edges_img,
                edges_fb,
                edges_ds,
                blend_img,
                blend_fb,
                stencil_img,
                aa_scratch_img,
                aa_scratch_fb,
                aa_scratch_ds,
                temporal: None,
                blend_ds_by_src: HashMap::new(),
            });
        }
        Some(self.targets.len() - 1)
    }

    fn upload_luts_if_needed(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        if self.luts_uploaded {
            return;
        }
        let _ = (self.area_expand_rgba8, self.search_expand_rgba8);
        cmd_image_barrier(
            device,
            cmd,
            self.area_img.image,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::empty(),
            vk::AccessFlags::TRANSFER_WRITE,
        );
        cmd_image_barrier(
            device,
            cmd,
            self.search_img.image,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::empty(),
            vk::AccessFlags::TRANSFER_WRITE,
        );

        let sub = vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        };
        let area_copy = vk::BufferImageCopy::default()
            .buffer_offset(self.area_offset)
            .image_subresource(sub)
            .image_extent(vk::Extent3D {
                width: 160,
                height: 560,
                depth: 1,
            });
        let search_copy = vk::BufferImageCopy::default()
            .buffer_offset(self.search_offset)
            .image_subresource(sub)
            .image_extent(vk::Extent3D {
                width: 64,
                height: 16,
                depth: 1,
            });
        unsafe {
            device.cmd_copy_buffer_to_image(
                cmd,
                self.lut_staging.buffer,
                self.area_img.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                std::slice::from_ref(&area_copy),
            );
            device.cmd_copy_buffer_to_image(
                cmd,
                self.lut_staging.buffer,
                self.search_img.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                std::slice::from_ref(&search_copy),
            );
        }

        cmd_image_barrier(
            device,
            cmd,
            self.area_img.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::AccessFlags::TRANSFER_WRITE,
            vk::AccessFlags::SHADER_READ,
        );
        cmd_image_barrier(
            device,
            cmd,
            self.search_img.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::AccessFlags::TRANSFER_WRITE,
            vk::AccessFlags::SHADER_READ,
        );
        self.luts_uploaded = true;
    }

    fn record(
        &mut self,
        shared: &mut VkShared,
        cmd: vk::CommandBuffer,
        src_img: u64,
        src_meta: ImageMeta,
        dst_img: u64,
        dst_meta: ImageMeta,
        quality: SmaaQuality,
        temporal: bool,
        final_post: FinalPostConfig,
    ) {
        let fp_active = final_post.is_active();
        if quality == SmaaQuality::Off && !fp_active {
            for t in &mut self.targets {
                if let Some(ref mut ts) = t.temporal {
                    ts.has_history = false;
                }
            }
            return;
        }
        if quality == SmaaQuality::Off {
            for t in &mut self.targets {
                if let Some(ref mut ts) = t.temporal {
                    ts.has_history = false;
                }
            }
        }
        let w = dst_meta.width;
        let h = dst_meta.height;
        if w == 0 || h == 0 {
            return;
        }

        let is_aa = quality != SmaaQuality::Off;
        let Some((rp_out, rp_temporal, pipe_fxaa_out, pipe_blend_out, pipe_temporal_out, pipe_fp_out)) =
            self.ensure_out_pipelines(&shared.device, dst_meta.format)
        else {
            return;
        };

        let Some(src_view) = shared
            .get_or_create_ext_image(src_img, src_meta)
            .map(|c| c.view)
        else {
            return;
        };
        let Some(src_ds) = shared.ext_images.get(&src_img).and_then(|c| c.desc_1tex) else {
            return;
        };
        let Some(dst_view) = shared
            .get_or_create_ext_image(dst_img, dst_meta)
            .map(|c| c.view)
        else {
            return;
        };
        let Some(dst_fb) = shared.get_or_create_ext_fb(dst_img, dst_meta, rp_out) else {
            return;
        };

        let metrics = MetricsPush {
            rt_metrics: [1.0 / w as f32, 1.0 / h as f32, w as f32, h as f32],
        };
        let fp_push = FinalPostPush {
            rt_metrics: metrics.rt_metrics,
            params0: final_post.params0(),
            params1: final_post.params1(),
        };

        if !is_aa {
            // Standalone Final Post Pass: single pass straight from src_img -> dst_img,
            // skipping SMAA LUT upload and scratch target allocation completely.
            let device = &shared.device;
            unsafe {
                begin_single_pass(device, cmd, rp_out, dst_fb, w, h, None);
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe_fp_out);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_fp,
                    0,
                    std::slice::from_ref(&src_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_fp,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&fp_push),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            }
            return;
        }

        self.upload_luts_if_needed(&shared.device, cmd);

        let is_smaa = !matches!(quality, SmaaQuality::Off | SmaaQuality::Fxaa);
        let (edge_pipe, weight_pipe) = if is_smaa {
            let Some(p) = self.ensure_preset(&shared.device, quality) else {
                return;
            };
            (p.edge_pipe, p.weight_pipe)
        } else {
            (vk::Pipeline::null(), vk::Pipeline::null())
        };

        let Some(t_idx) = self.ensure_targets(shared, w, h) else {
            return;
        };
        let t = &mut self.targets[t_idx];

        let temporal_ready = if is_aa && temporal {
            t.ensure_temporal(shared).is_some()
        } else {
            if let Some(ref mut ts) = t.temporal {
                ts.has_history = false;
            }
            false
        };

        let blend_ds = if is_smaa {
            if let Some(&ds) = t.blend_ds_by_src.get(&src_img) {
                Some(ds)
            } else if let Some(ds) = alloc_desc_set_2tex(
                &shared.device,
                shared.desc_pool,
                shared.set_layout_2,
                src_view,
                shared.linear_sampler,
                t.blend_img.view,
                shared.linear_sampler,
            ) {
                t.blend_ds_by_src.insert(src_img, ds);
                Some(ds)
            } else {
                None
            }
        } else {
            None
        };

        let device = &shared.device;
        let temporal_has_hist = temporal_ready
            && t.temporal.as_ref().map(|ts| ts.has_history).unwrap_or(false);
        let write_to_scratch = temporal_has_hist || (is_aa && !temporal_ready && fp_active);

        unsafe {
            if !is_smaa {
                let (rp, fb, pipe) = if write_to_scratch {
                    (self.rp_scratch, t.aa_scratch_fb, self.pipe_fxaa_scratch)
                } else {
                    (rp_out, dst_fb, pipe_fxaa_out)
                };
                begin_single_pass(device, cmd, rp, fb, w, h, None);
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_1,
                    0,
                    std::slice::from_ref(&src_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_1,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&metrics),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            } else if let Some(blend_ds) = blend_ds {
                // Pass 1: Edge detection -> edges_img (clear color to 0, clear stencil to 0)
                let clear_stencil = self.stencil_format.map(|_| 0u32);
                begin_single_pass_clear_ds(
                    device,
                    cmd,
                    self.rp_edges,
                    t.edges_fb,
                    w,
                    h,
                    Some([0.0, 0.0, 0.0, 0.0]),
                    clear_stencil,
                );
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, edge_pipe);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_1,
                    0,
                    std::slice::from_ref(&src_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_1,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&metrics),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);

                // Pass 2: Weight calculation -> blend_img (clear to 0)
                begin_single_pass(
                    device,
                    cmd,
                    self.rp_blend,
                    t.blend_fb,
                    w,
                    h,
                    Some([0.0, 0.0, 0.0, 0.0]),
                );
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, weight_pipe);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_3,
                    0,
                    std::slice::from_ref(&t.edges_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_3,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&metrics),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);

                // Pass 3: Neighborhood blending -> dst_img or aa_scratch_img
                let (rp, fb, pipe) = if write_to_scratch {
                    (self.rp_scratch, t.aa_scratch_fb, self.pipe_smaa_blend_scratch)
                } else {
                    (rp_out, dst_fb, pipe_blend_out)
                };
                begin_single_pass(device, cmd, rp, fb, w, h, None);
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_2,
                    0,
                    std::slice::from_ref(&blend_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_2,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&metrics),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            }

            if temporal_ready {
                if let Some(ref mut ts) = t.temporal {
                    if write_to_scratch {
                        let prev = ts.history_idx;
                        let cur = prev ^ 1;
                        let mrt_fb = if let Some(pair) = ts.mrt_fbs.get(&dst_img) {
                            Some(pair[cur])
                        } else {
                            let mk_fb = |hist_view: vk::ImageView| -> Option<vk::Framebuffer> {
                                let atts = [dst_view, hist_view];
                                device
                                    .create_framebuffer(
                                        &vk::FramebufferCreateInfo::default()
                                            .render_pass(rp_temporal)
                                            .attachments(&atts)
                                            .width(w)
                                            .height(h)
                                            .layers(1),
                                        None,
                                    )
                                    .ok()
                            };
                            if let Some(fb0) = mk_fb(ts.history_imgs[0].view) {
                                if let Some(fb1) = mk_fb(ts.history_imgs[1].view) {
                                    ts.mrt_fbs.insert(dst_img, [fb0, fb1]);
                                    Some(if cur == 0 { fb0 } else { fb1 })
                                } else {
                                    device.destroy_framebuffer(fb0, None);
                                    None
                                }
                            } else {
                                None
                            }
                        };
                        if let Some(mrt_fb) = mrt_fb {
                            // Single MRT pass writes blended result to dst_img (loc 0) AND history_imgs[cur] (loc 1).
                            // Eliminates the full-res cmd_copy_image DRAM readback and all TRANSFER barriers.
                            begin_single_pass(device, cmd, rp_temporal, mrt_fb, w, h, None);
                            device.cmd_bind_pipeline(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                pipe_temporal_out,
                            );
                            device.cmd_bind_descriptor_sets(
                                cmd,
                                vk::PipelineBindPoint::GRAPHICS,
                                self.pipe_layout_2,
                                0,
                                std::slice::from_ref(&ts.temporal_ds[prev]),
                                &[],
                            );
                            device.cmd_push_constants(
                                cmd,
                                self.pipe_layout_2,
                                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                                0,
                                as_bytes(&metrics),
                            );
                            device.cmd_draw(cmd, 3, 1, 0, 0);
                            device.cmd_end_render_pass(cmd);
                            ts.history_idx = cur;
                        }
                    } else {
                        // First frame only: seed history_imgs[0] from dst_img.
                        let dst = vk::Image::from_raw(dst_img);
                        cmd_image_barrier(
                            device,
                            cmd,
                            dst,
                            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                            vk::PipelineStageFlags::FRAGMENT_SHADER,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::AccessFlags::SHADER_READ,
                            vk::AccessFlags::TRANSFER_READ,
                        );
                        cmd_image_barrier(
                            device,
                            cmd,
                            ts.history_imgs[0].image,
                            vk::ImageLayout::UNDEFINED,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            vk::PipelineStageFlags::FRAGMENT_SHADER,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::AccessFlags::SHADER_READ,
                            vk::AccessFlags::TRANSFER_WRITE,
                        );
                        let sub = vk::ImageSubresourceLayers {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            mip_level: 0,
                            base_array_layer: 0,
                            layer_count: 1,
                        };
                        let region = vk::ImageCopy::default()
                            .src_subresource(sub)
                            .dst_subresource(sub)
                            .extent(vk::Extent3D {
                                width: w,
                                height: h,
                                depth: 1,
                            });
                        device.cmd_copy_image(
                            cmd,
                            dst,
                            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                            ts.history_imgs[0].image,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            std::slice::from_ref(&region),
                        );
                        cmd_image_barrier(
                            device,
                            cmd,
                            ts.history_imgs[0].image,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::PipelineStageFlags::FRAGMENT_SHADER,
                            vk::AccessFlags::TRANSFER_WRITE,
                            vk::AccessFlags::SHADER_READ,
                        );
                        cmd_image_barrier(
                            device,
                            cmd,
                            dst,
                            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::PipelineStageFlags::FRAGMENT_SHADER,
                            vk::AccessFlags::TRANSFER_READ,
                            vk::AccessFlags::SHADER_READ,
                        );
                        ts.history_idx = 0;
                        ts.has_history = true;
                    }
                }
            }

            if fp_active {
                if temporal_ready {
                    // Temporal wrote clean AA to dst_img (and history); copy dst -> aa_scratch so history stays unsharpened.
                    let dst = vk::Image::from_raw(dst_img);
                    cmd_image_barrier(
                        device,
                        cmd,
                        dst,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::AccessFlags::SHADER_READ,
                        vk::AccessFlags::TRANSFER_READ,
                    );
                    cmd_image_barrier(
                        device,
                        cmd,
                        t.aa_scratch_img.image,
                        vk::ImageLayout::UNDEFINED,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::AccessFlags::SHADER_READ,
                        vk::AccessFlags::TRANSFER_WRITE,
                    );
                    let sub = vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    };
                    let region = vk::ImageCopy::default()
                        .src_subresource(sub)
                        .dst_subresource(sub)
                        .extent(vk::Extent3D {
                            width: w,
                            height: h,
                            depth: 1,
                        });
                    device.cmd_copy_image(
                        cmd,
                        dst,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        t.aa_scratch_img.image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        std::slice::from_ref(&region),
                    );
                    cmd_image_barrier(
                        device,
                        cmd,
                        t.aa_scratch_img.image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::AccessFlags::SHADER_READ,
                    );
                    cmd_image_barrier(
                        device,
                        cmd,
                        dst,
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::AccessFlags::TRANSFER_READ,
                        vk::AccessFlags::SHADER_READ,
                    );
                }

                begin_single_pass(device, cmd, rp_out, dst_fb, w, h, None);
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe_fp_out);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipe_layout_fp,
                    0,
                    std::slice::from_ref(&t.aa_scratch_ds),
                    &[],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipe_layout_fp,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    as_bytes(&fp_push),
                );
                device.cmd_draw(cmd, 3, 1, 0, 0);
                device.cmd_end_render_pass(cmd);
            }
        }
    }

    fn destroy(&mut self, shared: &VkShared) {
        for mut t in self.targets.drain(..) {
            t.destroy(shared);
        }
        if let Some(p) = self.preset_pipes.take() {
            p.destroy(&shared.device);
        }
        unsafe {
            for (_, p) in self.pipe_fxaa_by_fmt.drain() {
                shared.device.destroy_pipeline(p, None);
            }
            for (_, p) in self.pipe_smaa_blend_by_fmt.drain() {
                shared.device.destroy_pipeline(p, None);
            }
            for (_, p) in self.pipe_temporal_by_fmt.drain() {
                shared.device.destroy_pipeline(p, None);
            }
            for (_, p) in self.pipe_fp_by_fmt.drain() {
                shared.device.destroy_pipeline(p, None);
            }
            for (_, rp) in self.rp_out_by_fmt.drain() {
                shared.device.destroy_render_pass(rp, None);
            }
            for (_, rp) in self.rp_temporal_by_fmt.drain() {
                shared.device.destroy_render_pass(rp, None);
            }
            shared.device.destroy_pipeline(self.pipe_fxaa_scratch, None);
            shared
                .device
                .destroy_pipeline(self.pipe_smaa_blend_scratch, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_1, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_2, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_3, None);
            shared.device.destroy_pipeline_layout(self.pipe_layout_fp, None);
            shared.device.destroy_render_pass(self.rp_edges, None);
            shared.device.destroy_render_pass(self.rp_blend, None);
            shared.device.destroy_render_pass(self.rp_scratch, None);
        }
        self.lut_staging.destroy(&shared.device);
        self.area_img.destroy(&shared.device);
        self.search_img.destroy(&shared.device);
    }
}

struct VkEngine {
    instance: ash::Instance,
    phys: vk::PhysicalDevice,
    shared: VkShared,
    default_queue_family: u32,
    bloom: Option<VkBloomPass>,
    smaa: Option<VkSmaaPass>,
    egui: Option<super::vulkan_egui::VkEguiOverlay>,
    logged_bloom_miss: bool,
    logged_smaa_miss: bool,
}

impl VkEngine {
    fn destroy(&mut self) {
        if let Some(mut e) = self.egui.take() {
            e.destroy(&self.shared.device);
        }
        if let Some(mut b) = self.bloom.take() {
            b.destroy(&self.shared);
        }
        if let Some(mut s) = self.smaa.take() {
            s.destroy(&self.shared);
        }
        self.shared.destroy();
    }
}

type PfnVkGetInstanceProcAddr =
    unsafe extern "C" fn(instance: vk::Instance, p_name: *const c_char) -> *mut c_void;
type PfnVkGetDeviceProcAddr =
    unsafe extern "C" fn(device: vk::Device, p_name: *const c_char) -> *mut c_void;
type PfnVkCreateDevice = unsafe extern "C" fn(
    physical_device: vk::PhysicalDevice,
    p_create_info: *const vk::DeviceCreateInfo<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_device: *mut vk::Device,
) -> vk::Result;
type PfnVkDestroyDevice = unsafe extern "C" fn(
    device: vk::Device,
    p_allocator: *const vk::AllocationCallbacks<'_>,
);
type PfnVkCreateImage = unsafe extern "C" fn(
    device: vk::Device,
    p_create_info: *const vk::ImageCreateInfo<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_image: *mut vk::Image,
) -> vk::Result;
type PfnVkDestroyImage = unsafe extern "C" fn(
    device: vk::Device,
    image: vk::Image,
    p_allocator: *const vk::AllocationCallbacks<'_>,
);
type PfnVkCmdPipelineBarrier = unsafe extern "C" fn(
    command_buffer: vk::CommandBuffer,
    src_stage_mask: vk::PipelineStageFlags,
    dst_stage_mask: vk::PipelineStageFlags,
    dependency_flags: vk::DependencyFlags,
    memory_barrier_count: u32,
    p_memory_barriers: *const vk::MemoryBarrier<'_>,
    buffer_memory_barrier_count: u32,
    p_buffer_memory_barriers: *const vk::BufferMemoryBarrier<'_>,
    image_memory_barrier_count: u32,
    p_image_memory_barriers: *const vk::ImageMemoryBarrier<'_>,
);
type PfnVkCmdPipelineBarrier2 = unsafe extern "C" fn(
    command_buffer: vk::CommandBuffer,
    p_dependency_info: *const vk::DependencyInfo<'_>,
);
type PfnVkCreateSwapchainKHR = unsafe extern "C" fn(
    device: vk::Device,
    p_create_info: *const vk::SwapchainCreateInfoKHR<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_swapchain: *mut vk::SwapchainKHR,
) -> vk::Result;
type PfnVkDestroySwapchainKHR = unsafe extern "C" fn(
    device: vk::Device,
    swapchain: vk::SwapchainKHR,
    p_allocator: *const vk::AllocationCallbacks<'_>,
);
type PfnVkGetSwapchainImagesKHR = unsafe extern "C" fn(
    device: vk::Device,
    swapchain: vk::SwapchainKHR,
    p_swapchain_image_count: *mut u32,
    p_swapchain_images: *mut vk::Image,
) -> vk::Result;
type PfnVkQueuePresentKHR = unsafe extern "C" fn(
    queue: vk::Queue,
    p_present_info: *const vk::PresentInfoKHR<'_>,
) -> vk::Result;
type PfnVkGetDeviceQueue = unsafe extern "C" fn(
    device: vk::Device,
    queue_family_index: u32,
    queue_index: u32,
    p_queue: *mut vk::Queue,
);
type PfnVkGetDeviceQueue2 = unsafe extern "C" fn(
    device: vk::Device,
    p_queue_info: *const vk::DeviceQueueInfo2<'_>,
    p_queue: *mut vk::Queue,
);

static HAS_VK_DEVICE: AtomicBool = AtomicBool::new(false);
static HAS_PENDING_JOBS: AtomicBool = AtomicBool::new(false);
static IN_VK_PASS: AtomicBool = AtomicBool::new(false);
static RESOLVED_VK_IMAGE_OFFSET: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);
static LOGGED_RESOLVE: AtomicBool = AtomicBool::new(false);
static LOGGED_UNCONSUMED_JOB: AtomicBool = AtomicBool::new(false);

static PENDING_JOBS: Lazy<Mutex<VecDeque<PendingVkJob>>> =
    Lazy::new(|| Mutex::new(VecDeque::with_capacity(16)));
static IMAGE_INFO: Lazy<Mutex<HashMap<u64, ImageMeta>>> =
    Lazy::new(|| Mutex::new(HashMap::with_capacity(128)));
static DEAD_IMAGES: Lazy<Mutex<Vec<u64>>> = Lazy::new(|| Mutex::new(Vec::new()));
static QUEUE_FAMILIES: Lazy<Mutex<HashMap<u64, u32>>> =
    Lazy::new(|| Mutex::new(HashMap::with_capacity(8)));
static VK_ENGINE: Lazy<Mutex<Option<VkEngine>>> = Lazy::new(|| Mutex::new(None));

static mut ORIG_GET_INSTANCE_PROC_ADDR: Option<PfnVkGetInstanceProcAddr> = None;
static mut REAL_GET_INSTANCE_PROC_ADDR: Option<PfnVkGetInstanceProcAddr> = None;
static mut ORIG_GET_DEVICE_PROC_ADDR: Option<PfnVkGetDeviceProcAddr> = None;
static mut REAL_GET_DEVICE_PROC_ADDR: Option<PfnVkGetDeviceProcAddr> = None;
static mut ORIG_CREATE_DEVICE: Option<PfnVkCreateDevice> = None;
static mut REAL_CREATE_DEVICE: Option<PfnVkCreateDevice> = None;
static mut REAL_DESTROY_DEVICE: Option<PfnVkDestroyDevice> = None;
static mut REAL_CREATE_IMAGE: Option<PfnVkCreateImage> = None;
static mut REAL_DESTROY_IMAGE: Option<PfnVkDestroyImage> = None;
static mut REAL_CMD_PIPELINE_BARRIER: Option<PfnVkCmdPipelineBarrier> = None;
static mut REAL_CMD_PIPELINE_BARRIER2: Option<PfnVkCmdPipelineBarrier2> = None;
static mut REAL_CMD_PIPELINE_BARRIER2_KHR: Option<PfnVkCmdPipelineBarrier2> = None;
static mut REAL_CREATE_SWAPCHAIN_KHR: Option<PfnVkCreateSwapchainKHR> = None;
static mut REAL_DESTROY_SWAPCHAIN_KHR: Option<PfnVkDestroySwapchainKHR> = None;
static mut REAL_GET_SWAPCHAIN_IMAGES_KHR: Option<PfnVkGetSwapchainImagesKHR> = None;
static mut REAL_QUEUE_PRESENT_KHR: Option<PfnVkQueuePresentKHR> = None;
static mut REAL_GET_DEVICE_QUEUE: Option<PfnVkGetDeviceQueue> = None;
static mut REAL_GET_DEVICE_QUEUE2: Option<PfnVkGetDeviceQueue2> = None;

static mut CAPTURED_INSTANCE: vk::Instance = vk::Instance::null();

pub fn has_vk_device() -> bool {
    HAS_VK_DEVICE.load(Ordering::Acquire)
}

fn resolve_vk_image(native_ptr: u64) -> Option<u64> {
    if native_ptr == 0 {
        return None;
    }
    let Ok(map) = IMAGE_INFO.lock() else {
        return None;
    };
    if map.contains_key(&native_ptr) {
        return Some(native_ptr);
    }

    let known_off = RESOLVED_VK_IMAGE_OFFSET.load(Ordering::Acquire);
    if known_off >= 0 && native_ptr >= 0x10000 && native_ptr % 8 == 0 {
        let cand = unsafe { *((native_ptr as usize + known_off as usize) as *const u64) };
        if cand != 0 && map.contains_key(&cand) {
            return Some(cand);
        }
    }

    if native_ptr >= 0x10000
        && native_ptr % 8 == 0
        && crate::android::hook::get_page_protection(native_ptr as usize).is_some()
        && crate::android::hook::get_page_protection(native_ptr as usize + 0x70).is_some()
    {
        for off in (0..=0x70usize).step_by(8) {
            let cand = unsafe { *((native_ptr as usize + off) as *const u64) };
            if cand != 0 && map.contains_key(&cand) {
                RESOLVED_VK_IMAGE_OFFSET.store(off as i32, Ordering::Release);
                if !LOGGED_RESOLVE.swap(true, Ordering::AcqRel) {
                    info!(
                        "Vulkan GetNativeTexturePtr resolved: ptr={:#x} -> vk_image={:#x} (+{:#x})",
                        native_ptr, cand, off
                    );
                }
                return Some(cand);
            }
        }
    }

    static RESOLVE_MISS_CNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if RESOLVE_MISS_CNT.fetch_add(1, Ordering::Relaxed) < 5 {
        warn!(
            "Vulkan GetNativeTexturePtr resolve miss: ptr={:#x} (tracked_images={})",
            native_ptr,
            map.len()
        );
    }
    None
}

pub fn enqueue_bloom_job(
    src_ptr: u64,
    dst_ptr: u64,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    threshold: f32,
    intensity: f32,
    blur_size: f32,
) {
    let (Some(src_img), Some(dst_img)) = (resolve_vk_image(src_ptr), resolve_vk_image(dst_ptr))
    else {
        return;
    };
    if let Ok(mut q) = PENDING_JOBS.lock() {
        if q.len() >= 32 {
            q.pop_front();
        }
        q.push_back(PendingVkJob::Bloom {
            src_img,
            dst_img,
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

pub fn enqueue_smaa_job(
    src_ptr: u64,
    dst_ptr: u64,
    width: u32,
    height: u32,
    quality: SmaaQuality,
    temporal: bool,
    final_post: FinalPostConfig,
) {
    let (Some(src_img), Some(dst_img)) = (resolve_vk_image(src_ptr), resolve_vk_image(dst_ptr))
    else {
        return;
    };
    if let Ok(mut q) = PENDING_JOBS.lock() {
        if q.len() >= 32 {
            q.pop_front();
        }
        q.push_back(PendingVkJob::Smaa {
            src_img,
            dst_img,
            width,
            height,
            quality,
            temporal,
            final_post,
        });
        HAS_PENDING_JOBS.store(true, Ordering::Release);
    }
}

unsafe fn maybe_wrap_instance_proc(name: &str, addr: *mut c_void) -> *mut c_void {
    match name {
        "vkCreateDevice" => {
            REAL_CREATE_DEVICE = Some(std::mem::transmute(addr));
            vkCreateDevice_hook as *mut c_void
        }
        "vkGetDeviceProcAddr" => {
            REAL_GET_DEVICE_PROC_ADDR = Some(std::mem::transmute(addr));
            vkGetDeviceProcAddr_hook as *mut c_void
        }
        "vkDestroyDevice" => {
            REAL_DESTROY_DEVICE = Some(std::mem::transmute(addr));
            vkDestroyDevice_hook as *mut c_void
        }
        "vkCreateImage" => {
            REAL_CREATE_IMAGE = Some(std::mem::transmute(addr));
            vkCreateImage_hook as *mut c_void
        }
        "vkDestroyImage" => {
            REAL_DESTROY_IMAGE = Some(std::mem::transmute(addr));
            vkDestroyImage_hook as *mut c_void
        }
        "vkCmdPipelineBarrier" => {
            REAL_CMD_PIPELINE_BARRIER = Some(std::mem::transmute(addr));
            vkCmdPipelineBarrier_hook as *mut c_void
        }
        "vkCmdPipelineBarrier2" => {
            REAL_CMD_PIPELINE_BARRIER2 = Some(std::mem::transmute(addr));
            vkCmdPipelineBarrier2_hook as *mut c_void
        }
        "vkCmdPipelineBarrier2KHR" => {
            REAL_CMD_PIPELINE_BARRIER2_KHR = Some(std::mem::transmute(addr));
            vkCmdPipelineBarrier2KHR_hook as *mut c_void
        }
        "vkCreateSwapchainKHR" => {
            if addr != vkCreateSwapchainKHR_hook as *mut c_void {
                REAL_CREATE_SWAPCHAIN_KHR = Some(std::mem::transmute(addr));
            }
            vkCreateSwapchainKHR_hook as *mut c_void
        }
        "vkDestroySwapchainKHR" => {
            if addr != vkDestroySwapchainKHR_hook as *mut c_void {
                REAL_DESTROY_SWAPCHAIN_KHR = Some(std::mem::transmute(addr));
            }
            vkDestroySwapchainKHR_hook as *mut c_void
        }
        "vkGetSwapchainImagesKHR" => {
            REAL_GET_SWAPCHAIN_IMAGES_KHR = Some(std::mem::transmute(addr));
            addr
        }
        "vkQueuePresentKHR" => {
            if addr != vkQueuePresentKHR_hook as *mut c_void {
                REAL_QUEUE_PRESENT_KHR = Some(std::mem::transmute(addr));
            }
            vkQueuePresentKHR_hook as *mut c_void
        }
        "vkGetDeviceQueue" => {
            if addr != vkGetDeviceQueue_hook as *mut c_void {
                REAL_GET_DEVICE_QUEUE = Some(std::mem::transmute(addr));
            }
            vkGetDeviceQueue_hook as *mut c_void
        }
        "vkGetDeviceQueue2" => {
            if addr != vkGetDeviceQueue2_hook as *mut c_void {
                REAL_GET_DEVICE_QUEUE2 = Some(std::mem::transmute(addr));
            }
            vkGetDeviceQueue2_hook as *mut c_void
        }
        _ => addr,
    }
}

extern "C" fn vkGetInstanceProcAddr_hook(
    instance: vk::Instance,
    p_name: *const c_char,
) -> *mut c_void {
    unsafe {
        let orig = match ORIG_GET_INSTANCE_PROC_ADDR {
            Some(f) => f,
            None => return std::ptr::null_mut(),
        };
        if !instance.is_null() {
            CAPTURED_INSTANCE = instance;
        }
        let addr = orig(instance, p_name);
        if addr.is_null() || p_name.is_null() {
            return addr;
        }
        let name = CStr::from_ptr(p_name).to_string_lossy();
        maybe_wrap_instance_proc(&name, addr)
    }
}

extern "C" fn vkGetDeviceProcAddr_hook(
    device: vk::Device,
    p_name: *const c_char,
) -> *mut c_void {
    unsafe {
        let orig = match REAL_GET_DEVICE_PROC_ADDR.or(ORIG_GET_DEVICE_PROC_ADDR) {
            Some(f) => f,
            None => return std::ptr::null_mut(),
        };
        let addr = orig(device, p_name);
        if addr.is_null() || p_name.is_null() {
            return addr;
        }
        let name = CStr::from_ptr(p_name).to_string_lossy();
        maybe_wrap_instance_proc(&name, addr)
    }
}

extern "C" fn vkCreateDevice_hook(
    physical_device: vk::PhysicalDevice,
    p_create_info: *const vk::DeviceCreateInfo<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_device: *mut vk::Device,
) -> vk::Result {
    unsafe {
        let create_fn = match REAL_CREATE_DEVICE.or(ORIG_CREATE_DEVICE) {
            Some(f) => f,
            None => return vk::Result::ERROR_INITIALIZATION_FAILED,
        };
        let res = create_fn(physical_device, p_create_info, p_allocator, p_device);
        if res != vk::Result::SUCCESS || p_device.is_null() {
            return res;
        }
        let dev = *p_device;
        let inst_handle = CAPTURED_INSTANCE;
        let get_inst_fn = REAL_GET_INSTANCE_PROC_ADDR.or(ORIG_GET_INSTANCE_PROC_ADDR);
        let get_dev_fn = REAL_GET_DEVICE_PROC_ADDR.or(ORIG_GET_DEVICE_PROC_ADDR);

        if !inst_handle.is_null() {
            if let (Some(gi), Some(gd)) = (get_inst_fn, get_dev_fn) {
                let instance = ash::Instance::load_with(
                    |name| gi(inst_handle, name.as_ptr()) as *const c_void,
                    inst_handle,
                );
                let q_props = instance.get_physical_device_queue_family_properties(physical_device);
                let default_queue_family = q_props
                    .iter()
                    .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                    .unwrap_or(0) as u32;
                let get_sc_imgs = gd(dev, c"vkGetSwapchainImagesKHR".as_ptr());
                if !get_sc_imgs.is_null() {
                    REAL_GET_SWAPCHAIN_IMAGES_KHR = Some(std::mem::transmute(get_sc_imgs));
                }
                let ash_dev = ash::Device::load_with(
                    |name| gd(dev, name.as_ptr()) as *const c_void,
                    dev,
                );
                if let Some(shared) = VkShared::new(&instance, physical_device, ash_dev) {
                    let phys_props = instance.get_physical_device_properties(physical_device);
                    let egui_overlay = super::vulkan_egui::VkEguiOverlay::new(
                        &shared.device,
                        phys_props.limits.optimal_buffer_copy_offset_alignment,
                        phys_props.limits.max_image_dimension2_d,
                    );
                    if let Ok(mut guard) = VK_ENGINE.lock() {
                        if let Some(mut old) = guard.take() {
                            old.destroy();
                        }
                        *guard = Some(VkEngine {
                            instance,
                            phys: physical_device,
                            shared,
                            default_queue_family,
                            bloom: None,
                            smaa: None,
                            egui: egui_overlay,
                            logged_bloom_miss: false,
                            logged_smaa_miss: false,
                        });
                        HAS_VK_DEVICE.store(true, Ordering::Release);
                        info!("Vulkan Improved Bloom / Scene-Only SMAA / egui Overlay device ready");
                    }
                }
            }
        }
        res
    }
}

extern "C" fn vkDestroyDevice_hook(
    device: vk::Device,
    p_allocator: *const vk::AllocationCallbacks<'_>,
) {
    HAS_VK_DEVICE.store(false, Ordering::Release);
    HAS_PENDING_JOBS.store(false, Ordering::Release);
    if let Ok(mut q) = PENDING_JOBS.lock() {
        q.clear();
    }
    if let Ok(mut guard) = VK_ENGINE.lock() {
        if let Some(mut eng) = guard.take() {
            eng.destroy();
        }
    }
    if let Ok(mut map) = IMAGE_INFO.lock() {
        map.clear();
    }
    if let Ok(mut qm) = QUEUE_FAMILIES.lock() {
        qm.clear();
    }
    unsafe {
        if let Some(f) = REAL_DESTROY_DEVICE {
            f(device, p_allocator);
        }
    }
}

extern "C" fn vkCreateImage_hook(
    device: vk::Device,
    p_create_info: *const vk::ImageCreateInfo<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_image: *mut vk::Image,
) -> vk::Result {
    unsafe {
        let orig = match REAL_CREATE_IMAGE {
            Some(f) => f,
            None => return vk::Result::ERROR_INITIALIZATION_FAILED,
        };
        let res = orig(device, p_create_info, p_allocator, p_image);
        if res == vk::Result::SUCCESS && !p_image.is_null() && !p_create_info.is_null() {
            let info = &*p_create_info;
            if let Ok(mut map) = IMAGE_INFO.lock() {
                map.insert(
                    (*p_image).as_raw(),
                    ImageMeta {
                        format: info.format,
                        width: info.extent.width,
                        height: info.extent.height,
                    },
                );
            }
        }
        res
    }
}

extern "C" fn vkDestroyImage_hook(
    device: vk::Device,
    image: vk::Image,
    p_allocator: *const vk::AllocationCallbacks<'_>,
) {
    let raw = image.as_raw();
    if let Ok(mut map) = IMAGE_INFO.lock() {
        map.remove(&raw);
    }
    if let Ok(mut dead) = DEAD_IMAGES.lock() {
        dead.push(raw);
    }
    unsafe {
        if let Some(f) = REAL_DESTROY_IMAGE {
            f(device, image, p_allocator);
        }
    }
}

fn pop_matching_jobs<'a>(
    images: impl Iterator<Item = u64>,
) -> Vec<PendingVkJob> {
    let imgs: Vec<u64> = images.collect();
    if imgs.is_empty() {
        return Vec::new();
    }
    let Ok(mut q) = PENDING_JOBS.lock() else {
        return Vec::new();
    };
    let mut matched = Vec::new();
    let mut i = 0;
    while i < q.len() {
        let dst = q[i].dst_img();
        if imgs.contains(&dst) {
            if let Some(job) = q.remove(i) {
                matched.push(job);
            }
            continue;
        }
        i += 1;
    }
    if q.is_empty() {
        HAS_PENDING_JOBS.store(false, Ordering::Release);
    }
    matched
}

fn process_matched_jobs(cmd: vk::CommandBuffer, jobs: Vec<PendingVkJob>) {
    if jobs.is_empty() {
        return;
    }
    IN_VK_PASS.store(true, Ordering::Release);

    if let Ok(mut guard) = VK_ENGINE.lock() {
        if let Some(eng) = guard.as_mut() {
            if let Ok(mut dead) = DEAD_IMAGES.lock() {
                for raw in dead.drain(..) {
                    if let Some(ref mut smaa) = eng.smaa {
                        for t in &mut smaa.targets {
                            t.remove_ext_image(&eng.shared, raw);
                        }
                    }
                    eng.shared.remove_ext_image(raw);
                }
            }

            let cfg = Hachimi::instance().config.load();
            for job in jobs {
                match job {
                    PendingVkJob::Bloom {
                        src_img,
                        dst_img,
                        src_w,
                        src_h,
                        dst_w,
                        dst_h,
                        threshold,
                        intensity,
                        blur_size,
                    } => {
                        if !cfg.android.custom_bloom {
                            continue;
                        }
                        let (src_meta, dst_meta) = {
                            let Ok(map) = IMAGE_INFO.lock() else {
                                continue;
                            };
                            match (map.get(&src_img).copied(), map.get(&dst_img).copied()) {
                                (Some(s), Some(d)) => (s, d),
                                _ => {
                                    if !eng.logged_bloom_miss {
                                        eng.logged_bloom_miss = true;
                                        warn!(
                                            "Vulkan Bloom: image meta miss (src={:#x} {}x{}, dst={:#x} {}x{})",
                                            src_img, src_w, src_h, dst_img, dst_w, dst_h
                                        );
                                    }
                                    continue;
                                }
                            }
                        };
                        if eng.bloom.is_none() {
                            eng.bloom = VkBloomPass::new(&eng.instance, eng.phys, &eng.shared);
                        }
                        if let Some(ref mut bloom) = eng.bloom {
                            bloom.record(
                                &mut eng.shared,
                                cmd,
                                src_img,
                                src_meta,
                                dst_img,
                                dst_meta,
                                threshold,
                                intensity,
                                blur_size,
                            );
                        }
                    }
                    PendingVkJob::Smaa {
                        src_img,
                        dst_img,
                        width,
                        height,
                        quality,
                        temporal,
                        final_post,
                    } => {
                        if quality == SmaaQuality::Off && !final_post.is_active() {
                            continue;
                        }
                        let (src_meta, dst_meta) = {
                            let Ok(map) = IMAGE_INFO.lock() else {
                                continue;
                            };
                            match (map.get(&src_img).copied(), map.get(&dst_img).copied()) {
                                (Some(s), Some(d)) => (s, d),
                                _ => {
                                    if !eng.logged_smaa_miss {
                                        eng.logged_smaa_miss = true;
                                        warn!(
                                            "Vulkan SMAA: image meta miss (src={:#x}, dst={:#x} {}x{})",
                                            src_img, dst_img, width, height
                                        );
                                    }
                                    continue;
                                }
                            }
                        };
                        if eng.smaa.is_none() {
                            eng.smaa = VkSmaaPass::new(&eng.instance, eng.phys, &eng.shared);
                        }
                        if let Some(ref mut smaa) = eng.smaa {
                            smaa.record(
                                &mut eng.shared,
                                cmd,
                                src_img,
                                src_meta,
                                dst_img,
                                dst_meta,
                                quality,
                                temporal,
                                final_post,
                            );
                        }
                    }
                }
            }
        }
    }

    IN_VK_PASS.store(false, Ordering::Release);
}

extern "C" fn vkCmdPipelineBarrier_hook(
    command_buffer: vk::CommandBuffer,
    src_stage_mask: vk::PipelineStageFlags,
    dst_stage_mask: vk::PipelineStageFlags,
    dependency_flags: vk::DependencyFlags,
    memory_barrier_count: u32,
    p_memory_barriers: *const vk::MemoryBarrier<'_>,
    buffer_memory_barrier_count: u32,
    p_buffer_memory_barriers: *const vk::BufferMemoryBarrier<'_>,
    image_memory_barrier_count: u32,
    p_image_memory_barriers: *const vk::ImageMemoryBarrier<'_>,
) {
    let matched = if HAS_PENDING_JOBS.load(Ordering::Acquire)
        && !IN_VK_PASS.load(Ordering::Acquire)
        && image_memory_barrier_count > 0
        && !p_image_memory_barriers.is_null()
    {
        let slice = unsafe {
            std::slice::from_raw_parts(p_image_memory_barriers, image_memory_barrier_count as usize)
        };
        pop_matching_jobs(
            slice
                .iter()
                .filter(|b| b.new_layout == vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .map(|b| b.image.as_raw()),
        )
    } else {
        Vec::new()
    };

    unsafe {
        if let Some(orig) = REAL_CMD_PIPELINE_BARRIER {
            orig(
                command_buffer,
                src_stage_mask,
                dst_stage_mask,
                dependency_flags,
                memory_barrier_count,
                p_memory_barriers,
                buffer_memory_barrier_count,
                p_buffer_memory_barriers,
                image_memory_barrier_count,
                p_image_memory_barriers,
            );
        }
    }

    if !matched.is_empty() {
        process_matched_jobs(command_buffer, matched);
    }
}

fn handle_barrier2(
    orig: Option<PfnVkCmdPipelineBarrier2>,
    command_buffer: vk::CommandBuffer,
    p_dependency_info: *const vk::DependencyInfo<'_>,
) {
    let matched = if HAS_PENDING_JOBS.load(Ordering::Acquire)
        && !IN_VK_PASS.load(Ordering::Acquire)
        && !p_dependency_info.is_null()
    {
        let info = unsafe { &*p_dependency_info };
        if info.image_memory_barrier_count > 0 && !info.p_image_memory_barriers.is_null() {
            let slice = unsafe {
                std::slice::from_raw_parts(
                    info.p_image_memory_barriers,
                    info.image_memory_barrier_count as usize,
                )
            };
            pop_matching_jobs(
                slice
                    .iter()
                    .filter(|b| b.new_layout == vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .map(|b| b.image.as_raw()),
            )
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    unsafe {
        if let Some(f) = orig {
            f(command_buffer, p_dependency_info);
        }
    }

    if !matched.is_empty() {
        process_matched_jobs(command_buffer, matched);
    }
}

extern "C" fn vkCmdPipelineBarrier2_hook(
    command_buffer: vk::CommandBuffer,
    p_dependency_info: *const vk::DependencyInfo<'_>,
) {
    handle_barrier2(
        unsafe { REAL_CMD_PIPELINE_BARRIER2 },
        command_buffer,
        p_dependency_info,
    );
}

extern "C" fn vkCmdPipelineBarrier2KHR_hook(
    command_buffer: vk::CommandBuffer,
    p_dependency_info: *const vk::DependencyInfo<'_>,
) {
    handle_barrier2(
        unsafe { REAL_CMD_PIPELINE_BARRIER2_KHR },
        command_buffer,
        p_dependency_info,
    );
}

extern "C" fn vkGetDeviceQueue_hook(
    device: vk::Device,
    queue_family_index: u32,
    queue_index: u32,
    p_queue: *mut vk::Queue,
) {
    unsafe {
        if let Some(orig) = REAL_GET_DEVICE_QUEUE {
            orig(device, queue_family_index, queue_index, p_queue);
            if !p_queue.is_null() {
                let raw = (*p_queue).as_raw();
                if raw != 0 {
                    if let Ok(mut qm) = QUEUE_FAMILIES.lock() {
                        qm.insert(raw, queue_family_index);
                    }
                }
            }
        }
    }
}

extern "C" fn vkGetDeviceQueue2_hook(
    device: vk::Device,
    p_queue_info: *const vk::DeviceQueueInfo2<'_>,
    p_queue: *mut vk::Queue,
) {
    unsafe {
        if let Some(orig) = REAL_GET_DEVICE_QUEUE2 {
            orig(device, p_queue_info, p_queue);
            if !p_queue.is_null() && !p_queue_info.is_null() {
                let raw = (*p_queue).as_raw();
                if raw != 0 {
                    let family = (*p_queue_info).queue_family_index;
                    if let Ok(mut qm) = QUEUE_FAMILIES.lock() {
                        qm.insert(raw, family);
                    }
                }
            }
        }
    }
}

extern "C" fn vkCreateSwapchainKHR_hook(
    device: vk::Device,
    p_create_info: *const vk::SwapchainCreateInfoKHR<'_>,
    p_allocator: *const vk::AllocationCallbacks<'_>,
    p_swapchain: *mut vk::SwapchainKHR,
) -> vk::Result {
    unsafe {
        let orig = match REAL_CREATE_SWAPCHAIN_KHR {
            Some(f) => f,
            None => return vk::Result::ERROR_INITIALIZATION_FAILED,
        };
        let res = orig(device, p_create_info, p_allocator, p_swapchain);
        if res != vk::Result::SUCCESS || p_swapchain.is_null() || p_create_info.is_null() {
            return res;
        }
        let sc = *p_swapchain;
        let Some(get_imgs) = REAL_GET_SWAPCHAIN_IMAGES_KHR else {
            return res;
        };
        let mut count = 0u32;
        if get_imgs(device, sc, &mut count, std::ptr::null_mut()) != vk::Result::SUCCESS
            || count == 0
        {
            return res;
        }
        let mut images = vec![vk::Image::null(); count as usize];
        if get_imgs(device, sc, &mut count, images.as_mut_ptr()) != vk::Result::SUCCESS {
            return res;
        }
        images.truncate(count as usize);

        let info = &*p_create_info;
        let pre_transform = super::vulkan_egui::pre_transform_mode(info.pre_transform);
        if let Ok(mut guard) = VK_ENGINE.lock() {
            if let Some(ref mut eng) = *guard {
                if let Some(ref mut overlay) = eng.egui {
                    if let Some(state) = super::vulkan_egui::VkSwapchainState::new(
                        &eng.shared.device,
                        images,
                        info.image_format,
                        info.image_extent,
                        pre_transform,
                    ) {
                        overlay.swapchains.insert(sc.as_raw(), state);
                        info!(
                            "Vulkan swapchain created: {:#x} {}x{} fmt={} rot={}",
                            sc.as_raw(),
                            info.image_extent.width,
                            info.image_extent.height,
                            info.image_format.as_raw(),
                            pre_transform
                        );
                    }
                }
            }
        }
        res
    }
}

extern "C" fn vkDestroySwapchainKHR_hook(
    device: vk::Device,
    swapchain: vk::SwapchainKHR,
    p_allocator: *const vk::AllocationCallbacks<'_>,
) {
    if let Ok(mut guard) = VK_ENGINE.lock() {
        if let Some(ref mut eng) = *guard {
            if let Some(ref mut overlay) = eng.egui {
                overlay.destroy_swapchain(&eng.shared.device, swapchain.as_raw());
            }
        }
    }
    unsafe {
        if let Some(orig) = REAL_DESTROY_SWAPCHAIN_KHR {
            orig(device, swapchain, p_allocator);
        }
    }
}

extern "C" fn vkQueuePresentKHR_hook(
    queue: vk::Queue,
    p_present_info: *const vk::PresentInfoKHR<'_>,
) -> vk::Result {
    let orig = match unsafe { REAL_QUEUE_PRESENT_KHR } {
        Some(f) => f,
        None => return vk::Result::ERROR_INITIALIZATION_FAILED,
    };
    if p_present_info.is_null() {
        return unsafe { orig(queue, p_present_info) };
    }
    let info = unsafe { *p_present_info };
    if info.swapchain_count != 1 || info.p_swapchains.is_null() || info.p_image_indices.is_null() {
        return unsafe { orig(queue, p_present_info) };
    }

    let swapchain_raw = unsafe { (*info.p_swapchains).as_raw() };
    let image_index = unsafe { *info.p_image_indices };

    if HAS_PENDING_JOBS.load(Ordering::Acquire) {
        if let Ok(q) = PENDING_JOBS.lock() {
            if !q.is_empty() && !LOGGED_UNCONSUMED_JOB.swap(true, Ordering::AcqRel) {
                warn!(
                    "Vulkan: {} queued job(s) unconsumed before vkQueuePresentKHR (dst={:#x})",
                    q.len(),
                    q[0].dst_img()
                );
            }
        }
    }

    let (logical_size, max_texture_side) = {
        let Ok(guard) = VK_ENGINE.lock() else {
            return unsafe { orig(queue, p_present_info) };
        };
        let Some(ref eng) = *guard else {
            return unsafe { orig(queue, p_present_info) };
        };
        let Some(ref overlay) = eng.egui else {
            return unsafe { orig(queue, p_present_info) };
        };
        let Some(sc) = overlay.swapchains.get(&swapchain_raw) else {
            return unsafe { orig(queue, p_present_info) };
        };
        (
            super::vulkan_egui::logical_extent_for_transform(sc.extent, sc.pre_transform),
            overlay.max_texture_side,
        )
    };

    let (textures_delta, pixels_per_point, clipped) = {
        let mut gui = crate::core::Gui::instance_or_init("android.menu_open_key")
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if gui.start_time.elapsed().as_secs_f32() < 1.0 || gui.is_empty() {
            return unsafe { orig(queue, p_present_info) };
        }
        gui.input.max_texture_side = Some(max_texture_side);
        gui.set_screen_size(logical_size.0 as i32, logical_size.1 as i32);
        let output = gui.run();
        let clipped = gui
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        (output.textures_delta, output.pixels_per_point, clipped)
    };

    if clipped.is_empty() && textures_delta.is_empty() {
        return unsafe { orig(queue, p_present_info) };
    }

    let wait_sems: &[vk::Semaphore] =
        if info.wait_semaphore_count > 0 && !info.p_wait_semaphores.is_null() {
            unsafe {
                std::slice::from_raw_parts(
                    info.p_wait_semaphores,
                    info.wait_semaphore_count as usize,
                )
            }
        } else {
            &[]
        };

    let tracked_qf = QUEUE_FAMILIES
        .lock()
        .ok()
        .and_then(|qm| qm.get(&queue.as_raw()).copied());

    let render_sem = {
        let Ok(mut guard) = VK_ENGINE.lock() else {
            return unsafe { orig(queue, p_present_info) };
        };
        let Some(ref mut eng) = *guard else {
            return unsafe { orig(queue, p_present_info) };
        };
        let qf = tracked_qf.unwrap_or(eng.default_queue_family);
        let mem_props = eng.shared.mem_props;
        let device = &eng.shared.device;
        let Some(ref mut overlay) = eng.egui else {
            return unsafe { orig(queue, p_present_info) };
        };
        overlay.render_and_submit(
            device,
            &mem_props,
            queue,
            qf,
            swapchain_raw,
            image_index,
            wait_sems,
            pixels_per_point,
            &clipped,
            &textures_delta,
        )
    };

    if let Some(sem) = render_sem {
        let mut modified = info;
        modified.wait_semaphore_count = 1;
        modified.p_wait_semaphores = &sem;
        unsafe { orig(queue, &modified) }
    } else {
        unsafe { orig(queue, p_present_info) }
    }
}

#[repr(C)]
struct ElfDyn {
    d_tag: i64,
    d_val: usize,
}

#[repr(C)]
struct ElfRela {
    r_offset: usize,
    r_info: u64,
    r_addend: i64,
}

#[repr(C)]
struct ElfSym {
    st_name: u32,
    st_info: u8,
    st_other: u8,
    st_shndx: u16,
    st_value: usize,
    st_size: usize,
}

#[inline]
fn resolve_elf_ptr(base: usize, val: usize) -> usize {
    if val < base {
        base + val
    } else {
        val
    }
}

static VULKAN_DISABLED: AtomicBool = AtomicBool::new(false);

pub fn disable() {
    VULKAN_DISABLED.store(true, Ordering::Release);
}

extern "C" fn dlsym_vulkan_hook(handle: *mut c_void, symbol: *const c_char) -> *mut c_void {
    unsafe {
        let addr = libc::dlsym(handle, symbol);
        if VULKAN_DISABLED.load(Ordering::Acquire) || addr.is_null() || symbol.is_null() {
            return addr;
        }
        let name = CStr::from_ptr(symbol).to_bytes();
        match name {
            b"vkGetInstanceProcAddr" => {
                if addr != vkGetInstanceProcAddr_hook as *mut c_void {
                    ORIG_GET_INSTANCE_PROC_ADDR = Some(std::mem::transmute(addr));
                    REAL_GET_INSTANCE_PROC_ADDR = Some(std::mem::transmute(addr));
                }
                vkGetInstanceProcAddr_hook as *mut c_void
            }
            b"vkGetDeviceProcAddr" => {
                if addr != vkGetDeviceProcAddr_hook as *mut c_void {
                    REAL_GET_DEVICE_PROC_ADDR = Some(std::mem::transmute(addr));
                }
                vkGetDeviceProcAddr_hook as *mut c_void
            }
            b"vkCreateDevice" => {
                if addr != vkCreateDevice_hook as *mut c_void {
                    ORIG_CREATE_DEVICE = Some(std::mem::transmute(addr));
                    REAL_CREATE_DEVICE = Some(std::mem::transmute(addr));
                }
                vkCreateDevice_hook as *mut c_void
            }
            _ => addr,
        }
    }
}

unsafe fn patch_rela_table(
    base: usize,
    table_addr: usize,
    table_bytes: usize,
    symtab: *const ElfSym,
    strtab: usize,
    strsz: usize,
) -> bool {
    if table_addr == 0 || table_bytes == 0 || symtab.is_null() || strtab == 0 {
        return false;
    }
    let count = table_bytes / std::mem::size_of::<ElfRela>();
    let entries = std::slice::from_raw_parts(table_addr as *const ElfRela, count);
    let mut patched = false;
    for r in entries {
        let r_type = (r.r_info & 0xffff_ffff) as u32;
        let sym_idx = (r.r_info >> 32) as usize;
        if (r_type != 1026 && r_type != 1025) || sym_idx == 0 {
            continue;
        }
        let sym = &*symtab.add(sym_idx);
        let name_off = sym.st_name as usize;
        if strsz != 0 && name_off >= strsz {
            continue;
        }
        let sym_name = CStr::from_ptr((strtab + name_off) as *const c_char);
        if sym_name.to_bytes() != b"dlsym" {
            continue;
        }
        let slot = (base + r.r_offset) as *mut usize;
        let target = dlsym_vulkan_hook as usize;
        if std::ptr::read_volatile(slot) == target {
            continue;
        }
        let addr = slot as usize;
        let orig_prot = crate::android::hook::get_page_protection(addr);
        let is_writable = orig_prot
            .map(|p| (p & libc::PROT_WRITE) != 0)
            .unwrap_or(false);
        if is_writable {
            std::ptr::write_volatile(slot, target);
            patched = true;
        } else {
            let page_size = libc::sysconf(libc::_SC_PAGESIZE) as usize;
            let page_start = addr & !(page_size - 1);
            let page_end = (addr + std::mem::size_of::<usize>() + page_size - 1) & !(page_size - 1);
            let len = page_end - page_start;
            let prot_rw = orig_prot.unwrap_or(libc::PROT_READ) | libc::PROT_WRITE;
            if libc::mprotect(page_start as *mut c_void, len, prot_rw) == 0 {
                std::ptr::write_volatile(slot, target);
                patched = true;
                if let Some(prev) = orig_prot {
                    let _ = libc::mprotect(page_start as *mut c_void, len, prev);
                }
            }
        }
    }
    patched
}

unsafe extern "C" fn dl_iterate_dlsym_cb(
    info: *mut libc::dl_phdr_info,
    _size: libc::size_t,
    _data: *mut c_void,
) -> libc::c_int {
    if info.is_null() || (*info).dlpi_name.is_null() || (*info).dlpi_phdr.is_null() {
        return 0;
    }
    let name = CStr::from_ptr((*info).dlpi_name).to_string_lossy();
    if !name.ends_with("libunity.so") && !name.ends_with("libcri_ware_unity.so") {
        return 0;
    }

    let base = (*info).dlpi_addr as usize;
    if base == 0 {
        return 0;
    }
    let phdrs = std::slice::from_raw_parts((*info).dlpi_phdr, (*info).dlpi_phnum as usize);
    for ph in phdrs {
        if ph.p_type != libc::PT_DYNAMIC {
            continue;
        }
        let mut dyn_ptr = (base + ph.p_vaddr as usize) as *const ElfDyn;
        let mut strtab = 0usize;
        let mut strsz = 0usize;
        let mut symtab = std::ptr::null::<ElfSym>();
        let mut jmprel = 0usize;
        let mut pltrelsz = 0usize;
        let mut pltrel = 7i64;
        let mut rela = 0usize;
        let mut relasz = 0usize;

        while (*dyn_ptr).d_tag != 0 {
            match (*dyn_ptr).d_tag {
                5 => strtab = resolve_elf_ptr(base, (*dyn_ptr).d_val), // DT_STRTAB
                6 => symtab = resolve_elf_ptr(base, (*dyn_ptr).d_val) as *const ElfSym, // DT_SYMTAB
                10 => strsz = (*dyn_ptr).d_val,                       // DT_STRSZ
                23 => jmprel = resolve_elf_ptr(base, (*dyn_ptr).d_val), // DT_JMPREL
                2 => pltrelsz = (*dyn_ptr).d_val,                     // DT_PLTRELSZ
                20 => pltrel = (*dyn_ptr).d_val as i64,               // DT_PLTREL
                7 => rela = resolve_elf_ptr(base, (*dyn_ptr).d_val),  // DT_RELA
                8 => relasz = (*dyn_ptr).d_val,                       // DT_RELASZ
                _ => {}
            }
            dyn_ptr = dyn_ptr.add(1);
        }

        let mut hit = false;
        if pltrel == 7 {
            hit |= patch_rela_table(base, jmprel, pltrelsz, symtab, strtab, strsz);
        }
        hit |= patch_rela_table(base, rela, relasz, symtab, strtab, strsz);
        if hit {
            info!("Patched Vulkan dlsym GOT slot in {}", name);
        }
    }
    0
}

pub fn patch_dlsym_got() {
    if VULKAN_DISABLED.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        libc::dl_iterate_phdr(Some(dl_iterate_dlsym_cb), std::ptr::null_mut());
    }
}

pub fn init() {
    unsafe {
        let vk_lib = libc::dlopen(c"libvulkan.so".as_ptr(), libc::RTLD_LAZY);
        if !vk_lib.is_null() {
            let get_inst = libc::dlsym(vk_lib, c"vkGetInstanceProcAddr".as_ptr());
            if !get_inst.is_null() && ORIG_GET_INSTANCE_PROC_ADDR.is_none() {
                ORIG_GET_INSTANCE_PROC_ADDR = Some(std::mem::transmute(get_inst));
                REAL_GET_INSTANCE_PROC_ADDR = Some(std::mem::transmute(get_inst));
            }
            let get_dev = libc::dlsym(vk_lib, c"vkGetDeviceProcAddr".as_ptr());
            if !get_dev.is_null() && REAL_GET_DEVICE_PROC_ADDR.is_none() {
                ORIG_GET_DEVICE_PROC_ADDR = Some(std::mem::transmute(get_dev));
                REAL_GET_DEVICE_PROC_ADDR = Some(std::mem::transmute(get_dev));
            }
            let create_dev = libc::dlsym(vk_lib, c"vkCreateDevice".as_ptr());
            if !create_dev.is_null() && REAL_CREATE_DEVICE.is_none() {
                ORIG_CREATE_DEVICE = Some(std::mem::transmute(create_dev));
                REAL_CREATE_DEVICE = Some(std::mem::transmute(create_dev));
            }
        }
    }
    patch_dlsym_got();
    info!("Vulkan GOT hooks initialized");
}
