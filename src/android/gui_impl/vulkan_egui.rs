use std::collections::HashMap;
use std::mem::size_of;

use ash::vk;
use log::{info, warn};

use super::vulkan::{create_shader_module, find_memory_type, is_srgb_format};

const EGUI_VERT_SPV: &[u8] = include_bytes!("../../../assets/shaders/vk/egui.vert.spv");
const EGUI_FRAG_SPV: &[u8] = include_bytes!("../../../assets/shaders/vk/egui.frag.spv");

const FRAMES_IN_FLIGHT: usize = 3;

#[repr(C)]
#[derive(Copy, Clone)]
struct EguiPush {
    screen_size: [f32; 2],
    pre_transform: i32,
    output_linear: f32,
}

fn push_as_bytes(val: &EguiPush) -> &[u8] {
    unsafe { std::slice::from_raw_parts((val as *const EguiPush) as *const u8, size_of::<EguiPush>()) }
}

pub(super) fn pre_transform_mode(flags: vk::SurfaceTransformFlagsKHR) -> i32 {
    if flags.contains(vk::SurfaceTransformFlagsKHR::ROTATE_90) {
        1
    } else if flags.contains(vk::SurfaceTransformFlagsKHR::ROTATE_180) {
        2
    } else if flags.contains(vk::SurfaceTransformFlagsKHR::ROTATE_270) {
        3
    } else {
        0
    }
}

pub(super) fn logical_extent_for_transform(
    extent: vk::Extent2D,
    pre_transform: i32,
) -> (u32, u32) {
    if pre_transform == 1 || pre_transform == 3 {
        (extent.height, extent.width)
    } else {
        (extent.width, extent.height)
    }
}

struct EguiHostBuffer {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapped: *mut u8,
    capacity: vk::DeviceSize,
}

unsafe impl Send for EguiHostBuffer {}

impl EguiHostBuffer {
    fn new(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        min_capacity: vk::DeviceSize,
        usage: vk::BufferUsageFlags,
    ) -> Option<Self> {
        let cap = min_capacity.max(4096).next_power_of_two();
        let info = vk::BufferCreateInfo::default()
            .size(cap)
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
        let memory = match unsafe { device.allocate_memory(&alloc, None) } {
            Ok(m) => m,
            Err(_) => {
                unsafe { device.destroy_buffer(buffer, None) };
                return None;
            }
        };
        if unsafe { device.bind_buffer_memory(buffer, memory, 0) }.is_err() {
            unsafe {
                device.destroy_buffer(buffer, None);
                device.free_memory(memory, None);
            }
            return None;
        }
        let mapped = match unsafe { device.map_memory(memory, 0, cap, vk::MemoryMapFlags::empty()) }
        {
            Ok(p) => p as *mut u8,
            Err(_) => {
                unsafe {
                    device.destroy_buffer(buffer, None);
                    device.free_memory(memory, None);
                }
                return None;
            }
        };
        Some(Self {
            buffer,
            memory,
            mapped,
            capacity: cap,
        })
    }

    fn ensure<'a>(
        slot: &'a mut Option<Self>,
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        needed: vk::DeviceSize,
        usage: vk::BufferUsageFlags,
    ) -> Option<&'a mut Self> {
        let need_realloc = match slot.as_ref() {
            Some(buf) => buf.capacity < needed,
            None => true,
        };
        if need_realloc {
            if let Some(old) = slot.take() {
                old.destroy(device);
            }
            *slot = Self::new(device, mem_props, needed, usage);
        }
        slot.as_mut()
    }

    fn destroy(self, device: &ash::Device) {
        unsafe {
            device.unmap_memory(self.memory);
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
    }
}

struct RetiredTexture {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    desc_set: vk::DescriptorSet,
}

impl RetiredTexture {
    fn destroy(self, device: &ash::Device, desc_pool: vk::DescriptorPool) {
        unsafe {
            let _ = device.free_descriptor_sets(desc_pool, std::slice::from_ref(&self.desc_set));
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

struct EguiTexture {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    desc_set: vk::DescriptorSet,
    width: u32,
    height: u32,
}

impl EguiTexture {
    fn into_retired(self) -> RetiredTexture {
        RetiredTexture {
            image: self.image,
            memory: self.memory,
            view: self.view,
            desc_set: self.desc_set,
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Hash)]
struct SamplerKey {
    mag: vk::Filter,
    min: vk::Filter,
    wrap: vk::SamplerAddressMode,
}

fn to_vk_filter(f: egui::TextureFilter) -> vk::Filter {
    match f {
        egui::TextureFilter::Nearest => vk::Filter::NEAREST,
        egui::TextureFilter::Linear => vk::Filter::LINEAR,
    }
}

fn to_vk_wrap(w: egui::TextureWrapMode) -> vk::SamplerAddressMode {
    match w {
        egui::TextureWrapMode::ClampToEdge => vk::SamplerAddressMode::CLAMP_TO_EDGE,
        egui::TextureWrapMode::Repeat => vk::SamplerAddressMode::REPEAT,
        egui::TextureWrapMode::MirroredRepeat => vk::SamplerAddressMode::MIRRORED_REPEAT,
    }
}

struct FormatPipeline {
    render_pass: vk::RenderPass,
    pipeline: vk::Pipeline,
}

pub(super) struct EguiFrameSlot {
    queue_family: u32,
    cmd_pool: vk::CommandPool,
    cmd_buf: vk::CommandBuffer,
    fence: vk::Fence,
    submitted: bool,
    render_complete_sem: vk::Semaphore,
    vb: Option<EguiHostBuffer>,
    ib: Option<EguiHostBuffer>,
    staging: Option<EguiHostBuffer>,
    garbage_textures: Vec<RetiredTexture>,
}

impl EguiFrameSlot {
    fn new(device: &ash::Device, queue_family: u32) -> Option<Self> {
        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(queue_family);
        let cmd_pool = unsafe { device.create_command_pool(&pool_info, None).ok()? };
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(cmd_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let cmd_buf = match unsafe { device.allocate_command_buffers(&alloc_info) } {
            Ok(mut v) if !v.is_empty() => v.remove(0),
            _ => {
                unsafe { device.destroy_command_pool(cmd_pool, None) };
                return None;
            }
        };
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let fence = match unsafe { device.create_fence(&fence_info, None) } {
            Ok(f) => f,
            Err(_) => {
                unsafe { device.destroy_command_pool(cmd_pool, None) };
                return None;
            }
        };
        let sem_info = vk::SemaphoreCreateInfo::default();
        let render_complete_sem = match unsafe { device.create_semaphore(&sem_info, None) } {
            Ok(s) => s,
            Err(_) => {
                unsafe {
                    device.destroy_fence(fence, None);
                    device.destroy_command_pool(cmd_pool, None);
                }
                return None;
            }
        };
        Some(Self {
            queue_family,
            cmd_pool,
            cmd_buf,
            fence,
            submitted: false,
            render_complete_sem,
            vb: None,
            ib: None,
            staging: None,
            garbage_textures: Vec::new(),
        })
    }

    fn wait_and_drain(&mut self, device: &ash::Device, desc_pool: vk::DescriptorPool) -> bool {
        if self.submitted {
            if unsafe { device.wait_for_fences(std::slice::from_ref(&self.fence), true, u64::MAX) }
                .is_err()
            {
                return false;
            }
            self.submitted = false;
        }
        for old in self.garbage_textures.drain(..) {
            old.destroy(device, desc_pool);
        }
        true
    }

    fn destroy(mut self, device: &ash::Device, desc_pool: vk::DescriptorPool) {
        if self.submitted {
            let _ = unsafe {
                device.wait_for_fences(std::slice::from_ref(&self.fence), true, u64::MAX)
            };
            self.submitted = false;
        }
        for old in self.garbage_textures.drain(..) {
            old.destroy(device, desc_pool);
        }
        if let Some(vb) = self.vb.take() {
            vb.destroy(device);
        }
        if let Some(ib) = self.ib.take() {
            ib.destroy(device);
        }
        if let Some(st) = self.staging.take() {
            st.destroy(device);
        }
        unsafe {
            device.destroy_semaphore(self.render_complete_sem, None);
            device.destroy_fence(self.fence, None);
            device.destroy_command_pool(self.cmd_pool, None);
        }
    }
}

pub(super) struct VkSwapchainState {
    pub(super) format: vk::Format,
    pub(super) extent: vk::Extent2D,
    pub(super) pre_transform: i32,
    images: Vec<vk::Image>,
    views: Vec<vk::ImageView>,
    fb_render_pass: vk::RenderPass,
    framebuffers: Vec<vk::Framebuffer>,
    frames: Vec<EguiFrameSlot>,
    next_frame: usize,
}

impl VkSwapchainState {
    pub(super) fn new(
        device: &ash::Device,
        images: Vec<vk::Image>,
        format: vk::Format,
        extent: vk::Extent2D,
        pre_transform: i32,
    ) -> Option<Self> {
        let mut views = Vec::with_capacity(images.len());
        for &img in &images {
            let info = vk::ImageViewCreateInfo::default()
                .image(img)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            match unsafe { device.create_image_view(&info, None) } {
                Ok(v) => views.push(v),
                Err(_) => {
                    for v in views {
                        unsafe { device.destroy_image_view(v, None) };
                    }
                    return None;
                }
            }
        }
        Some(Self {
            format,
            extent,
            pre_transform,
            images,
            views,
            fb_render_pass: vk::RenderPass::null(),
            framebuffers: Vec::new(),
            frames: Vec::new(),
            next_frame: 0,
        })
    }

    fn ensure_framebuffers(
        &mut self,
        device: &ash::Device,
        render_pass: vk::RenderPass,
    ) -> bool {
        if self.fb_render_pass == render_pass && self.framebuffers.len() == self.views.len() {
            return true;
        }
        for fb in self.framebuffers.drain(..) {
            unsafe { device.destroy_framebuffer(fb, None) };
        }
        self.fb_render_pass = vk::RenderPass::null();
        for &view in &self.views {
            let info = vk::FramebufferCreateInfo::default()
                .render_pass(render_pass)
                .attachments(std::slice::from_ref(&view))
                .width(self.extent.width)
                .height(self.extent.height)
                .layers(1);
            match unsafe { device.create_framebuffer(&info, None) } {
                Ok(fb) => self.framebuffers.push(fb),
                Err(_) => {
                    for fb in self.framebuffers.drain(..) {
                        unsafe { device.destroy_framebuffer(fb, None) };
                    }
                    return false;
                }
            }
        }
        self.fb_render_pass = render_pass;
        true
    }

    fn wait_all_submitted(&mut self, device: &ash::Device) {
        let fences: Vec<vk::Fence> = self
            .frames
            .iter()
            .filter(|f| f.submitted)
            .map(|f| f.fence)
            .collect();
        if !fences.is_empty() {
            let _ = unsafe { device.wait_for_fences(&fences, true, u64::MAX) };
            for f in &mut self.frames {
                f.submitted = false;
            }
        }
    }

    pub(super) fn destroy(
        mut self,
        device: &ash::Device,
        desc_pool: vk::DescriptorPool,
    ) {
        self.wait_all_submitted(device);
        for slot in self.frames.drain(..) {
            slot.destroy(device, desc_pool);
        }
        for fb in self.framebuffers.drain(..) {
            unsafe { device.destroy_framebuffer(fb, None) };
        }
        for v in self.views.drain(..) {
            unsafe { device.destroy_image_view(v, None) };
        }
    }
}

struct PendingTexUpload {
    tex_id: egui::TextureId,
    pos: Option<[usize; 2]>,
    width: u32,
    height: u32,
    staging_offset: vk::DeviceSize,
    is_new_image: bool,
}

struct PreparedDraw {
    vertex_offset: u32,
    first_index: u32,
    index_count: u32,
    texture_id: egui::TextureId,
    scissor: vk::Rect2D,
}

pub(super) struct VkEguiOverlay {
    desc_pool: vk::DescriptorPool,
    set_layout: vk::DescriptorSetLayout,
    pipe_layout: vk::PipelineLayout,
    buffer_copy_offset_align: usize,
    pub(super) max_texture_side: usize,
    samplers: HashMap<SamplerKey, vk::Sampler>,
    pipelines_by_fmt: HashMap<vk::Format, FormatPipeline>,
    textures: HashMap<egui::TextureId, EguiTexture>,
    pub(super) swapchains: HashMap<u64, VkSwapchainState>,
}

impl VkEguiOverlay {
    pub(super) fn new(
        device: &ash::Device,
        optimal_buffer_copy_offset_alignment: vk::DeviceSize,
        max_image_dimension2_d: u32,
    ) -> Option<Self> {
        let pool_size = vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(512);
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(512)
            .pool_sizes(std::slice::from_ref(&pool_size));
        let desc_pool = unsafe { device.create_descriptor_pool(&pool_info, None).ok()? };

        let binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let set_info = vk::DescriptorSetLayoutCreateInfo::default()
            .bindings(std::slice::from_ref(&binding));
        let set_layout = match unsafe { device.create_descriptor_set_layout(&set_info, None) } {
            Ok(l) => l,
            Err(_) => {
                unsafe { device.destroy_descriptor_pool(desc_pool, None) };
                return None;
            }
        };

        let push_range = vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<EguiPush>() as u32);
        let pipe_info = vk::PipelineLayoutCreateInfo::default()
            .set_layouts(std::slice::from_ref(&set_layout))
            .push_constant_ranges(std::slice::from_ref(&push_range));
        let pipe_layout = match unsafe { device.create_pipeline_layout(&pipe_info, None) } {
            Ok(l) => l,
            Err(_) => {
                unsafe {
                    device.destroy_descriptor_set_layout(set_layout, None);
                    device.destroy_descriptor_pool(desc_pool, None);
                }
                return None;
            }
        };

        info!("Vulkan egui overlay resources initialized");
        let buffer_copy_offset_align = (optimal_buffer_copy_offset_alignment as usize)
            .max(16)
            .next_power_of_two();
        // Cap at 8192 so we avoid the default 2048 atlas overflow on high-DPI phones
        // without risking excessive VRAM usage on 16K-capable GPUs.
        let max_texture_side = (max_image_dimension2_d as usize).clamp(2048, 8192);
        Some(Self {
            desc_pool,
            set_layout,
            pipe_layout,
            buffer_copy_offset_align,
            max_texture_side,
            samplers: HashMap::new(),
            pipelines_by_fmt: HashMap::new(),
            textures: HashMap::new(),
            swapchains: HashMap::new(),
        })
    }

    fn get_or_create_sampler(
        &mut self,
        device: &ash::Device,
        options: egui::TextureOptions,
    ) -> Option<vk::Sampler> {
        let key = SamplerKey {
            mag: to_vk_filter(options.magnification),
            min: to_vk_filter(options.minification),
            wrap: to_vk_wrap(options.wrap_mode),
        };
        if let Some(&s) = self.samplers.get(&key) {
            return Some(s);
        }
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(key.mag)
            .min_filter(key.min)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(key.wrap)
            .address_mode_v(key.wrap)
            .address_mode_w(key.wrap)
            .max_lod(1.0);
        let sampler = unsafe { device.create_sampler(&info, None).ok()? };
        self.samplers.insert(key, sampler);
        Some(sampler)
    }

    fn get_or_create_format_pipeline(
        &mut self,
        device: &ash::Device,
        format: vk::Format,
    ) -> Option<(vk::RenderPass, vk::Pipeline)> {
        if let Some(fp) = self.pipelines_by_fmt.get(&format) {
            return Some((fp.render_pass, fp.pipeline));
        }

        let attachment = vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::PRESENT_SRC_KHR)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);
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
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                ),
            vk::SubpassDependency::default()
                .src_subpass(0)
                .dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::BOTTOM_OF_PIPE)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::empty()),
        ];
        let rp_info = vk::RenderPassCreateInfo::default()
            .attachments(std::slice::from_ref(&attachment))
            .subpasses(std::slice::from_ref(&subpass))
            .dependencies(&deps);
        let render_pass = unsafe { device.create_render_pass(&rp_info, None).ok()? };

        let vs = match create_shader_module(device, EGUI_VERT_SPV) {
            Some(m) => m,
            None => {
                unsafe { device.destroy_render_pass(render_pass, None) };
                return None;
            }
        };
        let fs = match create_shader_module(device, EGUI_FRAG_SPV) {
            Some(m) => m,
            None => {
                unsafe {
                    device.destroy_shader_module(vs, None);
                    device.destroy_render_pass(render_pass, None);
                }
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

        let binding_desc = vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(size_of::<egui::epaint::Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX);
        let attr_descs = [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(std::mem::offset_of!(egui::epaint::Vertex, pos) as u32),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(std::mem::offset_of!(egui::epaint::Vertex, uv) as u32),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R8G8B8A8_UNORM)
                .offset(std::mem::offset_of!(egui::epaint::Vertex, color) as u32),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(std::slice::from_ref(&binding_desc))
            .vertex_attribute_descriptions(&attr_descs);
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
        let blend_attach = vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .src_color_blend_factor(vk::BlendFactor::ONE)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .color_blend_op(vk::BlendOp::ADD)
            .src_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_DST_ALPHA)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE)
            .alpha_blend_op(vk::BlendOp::ADD)
            .color_write_mask(vk::ColorComponentFlags::RGBA);
        let color_blend = vk::PipelineColorBlendStateCreateInfo::default()
            .attachments(std::slice::from_ref(&blend_attach));
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let pipe_info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .color_blend_state(&color_blend)
            .dynamic_state(&dynamic)
            .layout(self.pipe_layout)
            .render_pass(render_pass)
            .subpass(0);

        let pipeline = unsafe {
            let res = device.create_graphics_pipelines(
                vk::PipelineCache::null(),
                std::slice::from_ref(&pipe_info),
                None,
            );
            device.destroy_shader_module(vs, None);
            device.destroy_shader_module(fs, None);
            match res.ok().and_then(|mut v| {
                if v.is_empty() {
                    None
                } else {
                    Some(v.remove(0))
                }
            }) {
                Some(p) => p,
                None => {
                    device.destroy_render_pass(render_pass, None);
                    return None;
                }
            }
        };

        self.pipelines_by_fmt.insert(
            format,
            FormatPipeline {
                render_pass,
                pipeline,
            },
        );
        Some((render_pass, pipeline))
    }

    fn alloc_egui_texture(
        &mut self,
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        options: egui::TextureOptions,
    ) -> Option<EguiTexture> {
        let sampler = self.get_or_create_sampler(device, options)?;
        let img_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .extent(vk::Extent3D {
                width: width.max(1),
                height: height.max(1),
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { device.create_image(&img_info, None).ok()? };
        let req = unsafe { device.get_image_memory_requirements(image) };
        let mem_idx = find_memory_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| find_memory_type(mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::empty()))?;
        let alloc = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(mem_idx);
        let memory = match unsafe { device.allocate_memory(&alloc, None) } {
            Ok(m) => m,
            Err(_) => {
                unsafe { device.destroy_image(image, None) };
                return None;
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
            .format(vk::Format::R8G8B8A8_UNORM)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        let view = match unsafe { device.create_image_view(&view_info, None) } {
            Ok(v) => v,
            Err(_) => {
                unsafe {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                }
                return None;
            }
        };
        let ds_alloc = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(self.desc_pool)
            .set_layouts(std::slice::from_ref(&self.set_layout));
        let desc_set = match unsafe { device.allocate_descriptor_sets(&ds_alloc) } {
            Ok(mut v) if !v.is_empty() => v.remove(0),
            _ => {
                unsafe {
                    device.destroy_image_view(view, None);
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                }
                return None;
            }
        };
        let d_img = vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let write = vk::WriteDescriptorSet::default()
            .dst_set(desc_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&d_img));
        unsafe { device.update_descriptor_sets(std::slice::from_ref(&write), &[]) };
        Some(EguiTexture {
            image,
            memory,
            view,
            desc_set,
            width,
            height,
        })
    }

    pub(super) fn render_and_submit(
        &mut self,
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        queue: vk::Queue,
        queue_family: u32,
        swapchain_raw: u64,
        image_index: u32,
        wait_semaphores: &[vk::Semaphore],
        pixels_per_point: f32,
        clipped_primitives: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
    ) -> Option<vk::Semaphore> {
        let sc = self.swapchains.get(&swapchain_raw)?;
        let sc_format = sc.format;
        let sc_extent = sc.extent;
        let sc_pre_transform = sc.pre_transform;
        let image_count = sc.images.len();
        if (image_index as usize) >= image_count {
            return None;
        }

        let (render_pass, pipeline) = self.get_or_create_format_pipeline(device, sc_format)?;

        // Allocate samplers ahead of acquiring swapchain mutable borrow cleanly if needed
        let has_partial_tex = textures_delta.set.iter().any(|(_, d)| d.pos.is_some());
        if has_partial_tex {
            if let Some(sc_mut) = self.swapchains.get_mut(&swapchain_raw) {
                sc_mut.wait_all_submitted(device);
            }
        }

        // Prepare texture descriptors and collect byte slices to stage
        let mut uploads: Vec<PendingTexUpload> = Vec::with_capacity(textures_delta.set.len());
        let mut staged_bytes: Vec<u8> = Vec::new();
        let mut newly_retired: Vec<RetiredTexture> = Vec::new();

        for (tex_id, delta) in &textures_delta.set {
            let egui::ImageData::Color(image) = &delta.image;
            let w = image.width() as u32;
            let h = image.height() as u32;
            if w == 0 || h == 0 || image.pixels.len() != (w * h) as usize {
                continue;
            }
            let raw_bytes = unsafe {
                std::slice::from_raw_parts(
                    image.pixels.as_ptr() as *const u8,
                    image.pixels.len() * 4,
                )
            };

            let align = self.buffer_copy_offset_align;
            let aligned_offset = ((staged_bytes.len() + align - 1) & !(align - 1)) as vk::DeviceSize;
            staged_bytes.resize(aligned_offset as usize, 0);
            staged_bytes.extend_from_slice(raw_bytes);

            if let Some([x, y]) = delta.pos {
                let can_patch = self
                    .textures
                    .get(tex_id)
                    .map(|t| x as u32 + w <= t.width && y as u32 + h <= t.height)
                    .unwrap_or(false);
                if can_patch {
                    uploads.push(PendingTexUpload {
                        tex_id: *tex_id,
                        pos: Some([x, y]),
                        width: w,
                        height: h,
                        staging_offset: aligned_offset,
                        is_new_image: false,
                    });
                } else {
                    warn!("Vulkan egui: skipped out-of-bounds partial texture update");
                }
            } else {
                let Some(new_tex) =
                    self.alloc_egui_texture(device, mem_props, w, h, delta.options)
                else {
                    continue;
                };
                if let Some(old) = self.textures.insert(*tex_id, new_tex) {
                    newly_retired.push(old.into_retired());
                }
                uploads.push(PendingTexUpload {
                    tex_id: *tex_id,
                    pos: None,
                    width: w,
                    height: h,
                    staging_offset: aligned_offset,
                    is_new_image: true,
                });
            }
        }

        // Build draw lists & packed vertex/index data
        let (logical_w, logical_h) = logical_extent_for_transform(sc_extent, sc_pre_transform);
        let mut vertices_all: Vec<egui::epaint::Vertex> = Vec::new();
        let mut indices_all: Vec<u32> = Vec::new();
        let mut draws: Vec<PreparedDraw> = Vec::with_capacity(clipped_primitives.len());

        for cp in clipped_primitives {
            let egui::epaint::Primitive::Mesh(mesh) = &cp.primitive else {
                continue;
            };
            if mesh.vertices.is_empty() || mesh.indices.is_empty() {
                continue;
            }
            if !self.textures.contains_key(&mesh.texture_id) {
                continue;
            }
            let Some(scissor) = transform_scissor(
                cp.clip_rect,
                pixels_per_point,
                logical_w,
                logical_h,
                sc_extent.width,
                sc_extent.height,
                sc_pre_transform,
            ) else {
                continue;
            };

            let vertex_offset = vertices_all.len() as u32;
            let first_index = indices_all.len() as u32;
            vertices_all.extend_from_slice(&mesh.vertices);
            indices_all.extend_from_slice(&mesh.indices);
            draws.push(PreparedDraw {
                vertex_offset,
                first_index,
                index_count: mesh.indices.len() as u32,
                texture_id: mesh.texture_id,
                scissor,
            });
        }

        let sc = self.swapchains.get_mut(&swapchain_raw)?;
        if !sc.ensure_framebuffers(device, render_pass) {
            for r in newly_retired {
                r.destroy(device, self.desc_pool);
            }
            return None;
        }

        if sc.frames.len() < FRAMES_IN_FLIGHT {
            while sc.frames.len() < FRAMES_IN_FLIGHT {
                let slot = EguiFrameSlot::new(device, queue_family)?;
                sc.frames.push(slot);
            }
        }

        let slot_idx = sc.next_frame % sc.frames.len();
        sc.next_frame = (sc.next_frame + 1) % sc.frames.len();

        if sc.frames[slot_idx].queue_family != queue_family {
            let old = sc.frames.remove(slot_idx);
            old.destroy(device, self.desc_pool);
            let replacement = EguiFrameSlot::new(device, queue_family)?;
            sc.frames.insert(slot_idx, replacement);
        }

        let slot = &mut sc.frames[slot_idx];
        if !slot.wait_and_drain(device, self.desc_pool) {
            for r in newly_retired {
                r.destroy(device, self.desc_pool);
            }
            return None;
        }
        slot.garbage_textures.extend(newly_retired);

        for &free_id in &textures_delta.free {
            if let Some(old) = self.textures.remove(&free_id) {
                slot.garbage_textures.push(old.into_retired());
            }
        }

        // If nothing to upload and nothing to draw, nothing more to submit cleanly
        if uploads.is_empty() && draws.is_empty() {
            return None;
        }

        let staging_buf_handle = if !staged_bytes.is_empty() {
            let buf = EguiHostBuffer::ensure(
                &mut slot.staging,
                device,
                mem_props,
                staged_bytes.len() as vk::DeviceSize,
                vk::BufferUsageFlags::TRANSFER_SRC,
            )?;
            unsafe {
                std::ptr::copy_nonoverlapping(staged_bytes.as_ptr(), buf.mapped, staged_bytes.len());
            }
            Some(buf.buffer)
        } else {
            None
        };

        let (vb_handle, ib_handle) = if !draws.is_empty() {
            let vb_bytes = vertices_all.len() * size_of::<egui::epaint::Vertex>();
            let ib_bytes = indices_all.len() * size_of::<u32>();
            let vb = EguiHostBuffer::ensure(
                &mut slot.vb,
                device,
                mem_props,
                vb_bytes as vk::DeviceSize,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            unsafe {
                std::ptr::copy_nonoverlapping(
                    vertices_all.as_ptr() as *const u8,
                    vb.mapped,
                    vb_bytes,
                );
            }
            let vb_h = vb.buffer;

            let ib = EguiHostBuffer::ensure(
                &mut slot.ib,
                device,
                mem_props,
                ib_bytes as vk::DeviceSize,
                vk::BufferUsageFlags::INDEX_BUFFER,
            )?;
            unsafe {
                std::ptr::copy_nonoverlapping(
                    indices_all.as_ptr() as *const u8,
                    ib.mapped,
                    ib_bytes,
                );
            }
            (Some(vb_h), Some(ib.buffer))
        } else {
            (None, None)
        };

        let cmd = slot.cmd_buf;
        unsafe {
            if device.reset_fences(std::slice::from_ref(&slot.fence)).is_err() {
                return None;
            }
            if device
                .reset_command_pool(slot.cmd_pool, vk::CommandPoolResetFlags::empty())
                .is_err()
            {
                return None;
            }
            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            if device.begin_command_buffer(cmd, &begin_info).is_err() {
                return None;
            }

            if let Some(st_buf) = staging_buf_handle {
                for up in &uploads {
                    let Some(tex) = self.textures.get(&up.tex_id) else {
                        continue;
                    };
                    let old_layout = if up.is_new_image {
                        vk::ImageLayout::UNDEFINED
                    } else {
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                    };
                    let src_stage = if up.is_new_image {
                        vk::PipelineStageFlags::TOP_OF_PIPE
                    } else {
                        vk::PipelineStageFlags::FRAGMENT_SHADER
                    };
                    let src_access = if up.is_new_image {
                        vk::AccessFlags::empty()
                    } else {
                        vk::AccessFlags::SHADER_READ
                    };
                    let to_dst = vk::ImageMemoryBarrier::default()
                        .old_layout(old_layout)
                        .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(tex.image)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        })
                        .src_access_mask(src_access)
                        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
                    device.cmd_pipeline_barrier(
                        cmd,
                        src_stage,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::DependencyFlags::empty(),
                        &[],
                        &[],
                        std::slice::from_ref(&to_dst),
                    );

                    let [ox, oy] = up.pos.unwrap_or([0, 0]);
                    let region = vk::BufferImageCopy::default()
                        .buffer_offset(up.staging_offset)
                        .buffer_row_length(0)
                        .buffer_image_height(0)
                        .image_subresource(vk::ImageSubresourceLayers {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            mip_level: 0,
                            base_array_layer: 0,
                            layer_count: 1,
                        })
                        .image_offset(vk::Offset3D {
                            x: ox as i32,
                            y: oy as i32,
                            z: 0,
                        })
                        .image_extent(vk::Extent3D {
                            width: up.width,
                            height: up.height,
                            depth: 1,
                        });
                    device.cmd_copy_buffer_to_image(
                        cmd,
                        st_buf,
                        tex.image,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        std::slice::from_ref(&region),
                    );

                    let to_read = vk::ImageMemoryBarrier::default()
                        .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                        .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .image(tex.image)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        })
                        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                        .dst_access_mask(vk::AccessFlags::SHADER_READ);
                    device.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::DependencyFlags::empty(),
                        &[],
                        &[],
                        std::slice::from_ref(&to_read),
                    );
                }
            }

            if !draws.is_empty() {
                if let (Some(vb_h), Some(ib_h)) = (vb_handle, ib_handle) {
                    let fb = sc.framebuffers[image_index as usize];
                    let rp_begin = vk::RenderPassBeginInfo::default()
                        .render_pass(render_pass)
                        .framebuffer(fb)
                        .render_area(vk::Rect2D {
                            offset: vk::Offset2D { x: 0, y: 0 },
                            extent: sc_extent,
                        });
                    device.cmd_begin_render_pass(cmd, &rp_begin, vk::SubpassContents::INLINE);
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    let vp = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: sc_extent.width as f32,
                        height: sc_extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&vp));

                    let push = EguiPush {
                        screen_size: [
                            logical_w as f32 / pixels_per_point,
                            logical_h as f32 / pixels_per_point,
                        ],
                        pre_transform: sc_pre_transform,
                        output_linear: if is_srgb_format(sc_format) { 1.0 } else { 0.0 },
                    };
                    device.cmd_push_constants(
                        cmd,
                        self.pipe_layout,
                        vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                        0,
                        push_as_bytes(&push),
                    );

                    device.cmd_bind_vertex_buffers(cmd, 0, &[vb_h], &[0]);
                    device.cmd_bind_index_buffer(cmd, ib_h, 0, vk::IndexType::UINT32);

                    let mut last_tex: Option<egui::TextureId> = None;
                    for d in &draws {
                        if last_tex != Some(d.texture_id) {
                            if let Some(tex) = self.textures.get(&d.texture_id) {
                                device.cmd_bind_descriptor_sets(
                                    cmd,
                                    vk::PipelineBindPoint::GRAPHICS,
                                    self.pipe_layout,
                                    0,
                                    std::slice::from_ref(&tex.desc_set),
                                    &[],
                                );
                                last_tex = Some(d.texture_id);
                            } else {
                                continue;
                            }
                        }
                        device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&d.scissor));
                        device.cmd_draw_indexed(
                            cmd,
                            d.index_count,
                            1,
                            d.first_index,
                            d.vertex_offset as i32,
                            0,
                        );
                    }

                    device.cmd_end_render_pass(cmd);
                }
            }

            if device.end_command_buffer(cmd).is_err() {
                return None;
            }

            let wait_stages: Vec<vk::PipelineStageFlags> = vec![
                vk::PipelineStageFlags::ALL_COMMANDS;
                wait_semaphores.len()
            ];
            let mut submit = vk::SubmitInfo::default()
                .command_buffers(std::slice::from_ref(&cmd))
                .signal_semaphores(std::slice::from_ref(&slot.render_complete_sem));
            if !wait_semaphores.is_empty() {
                submit = submit
                    .wait_semaphores(wait_semaphores)
                    .wait_dst_stage_mask(&wait_stages);
            }
            if device
                .queue_submit(queue, std::slice::from_ref(&submit), slot.fence)
                .is_err()
            {
                return None;
            }
            slot.submitted = true;
            Some(slot.render_complete_sem)
        }
    }

    pub(super) fn destroy_swapchain(&mut self, device: &ash::Device, swapchain_raw: u64) {
        if let Some(sc) = self.swapchains.remove(&swapchain_raw) {
            sc.destroy(device, self.desc_pool);
        }
    }

    pub(super) fn destroy(&mut self, device: &ash::Device) {
        for (_, sc) in self.swapchains.drain() {
            sc.destroy(device, self.desc_pool);
        }
        for (_, tex) in self.textures.drain() {
            tex.into_retired().destroy(device, self.desc_pool);
        }
        unsafe {
            for (_, fp) in self.pipelines_by_fmt.drain() {
                device.destroy_pipeline(fp.pipeline, None);
                device.destroy_render_pass(fp.render_pass, None);
            }
            for (_, smp) in self.samplers.drain() {
                device.destroy_sampler(smp, None);
            }
            device.destroy_pipeline_layout(self.pipe_layout, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_descriptor_pool(self.desc_pool, None);
        }
    }
}

fn transform_scissor(
    clip_rect: egui::Rect,
    ppp: f32,
    logical_w: u32,
    logical_h: u32,
    phys_w: u32,
    phys_h: u32,
    pre_transform: i32,
) -> Option<vk::Rect2D> {
    let lw = logical_w as f32;
    let lh = logical_h as f32;
    let min_x = (clip_rect.min.x * ppp).floor().clamp(0.0, lw) as i32;
    let min_y = (clip_rect.min.y * ppp).floor().clamp(0.0, lh) as i32;
    let max_x = (clip_rect.max.x * ppp).ceil().clamp(0.0, lw) as i32;
    let max_y = (clip_rect.max.y * ppp).ceil().clamp(0.0, lh) as i32;
    if max_x <= min_x || max_y <= min_y {
        return None;
    }

    let (rx, ry, rw, rh) = match pre_transform {
        1 => (
            (logical_h as i32 - max_y).max(0),
            min_x,
            max_y - min_y,
            max_x - min_x,
        ),
        2 => (
            (logical_w as i32 - max_x).max(0),
            (logical_h as i32 - max_y).max(0),
            max_x - min_x,
            max_y - min_y,
        ),
        3 => (
            min_y,
            (logical_w as i32 - max_x).max(0),
            max_y - min_y,
            max_x - min_x,
        ),
        _ => (min_x, min_y, max_x - min_x, max_y - min_y),
    };

    let pw = phys_w as i32;
    let ph = phys_h as i32;
    let x = rx.clamp(0, pw);
    let y = ry.clamp(0, ph);
    let w = rw.min(pw - x);
    let h = rh.min(ph - y);
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(vk::Rect2D {
        offset: vk::Offset2D { x, y },
        extent: vk::Extent2D {
            width: w as u32,
            height: h as u32,
        },
    })
}
