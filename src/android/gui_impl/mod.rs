pub(crate) mod bloom;
pub(crate) mod render_hook;
pub(crate) mod smaa;
pub(crate) mod vulkan;
pub(crate) mod vulkan_egui;
pub mod input_hook;
pub mod keymap;

pub fn init() {
    use crate::il2cpp::hook::UnityEngine_CoreModule::SystemInfo;

    let gfx_type = SystemInfo::graphics_device_type();
    match gfx_type {
        Some(SystemInfo::GRAPHICS_DEVICE_TYPE_VULKAN) => {
            log::info!("Graphics device type: Vulkan — enabling Vulkan GUI hook");
            vulkan::init();
            render_hook::init();
        }
        Some(other) => {
            log::info!("Graphics device type: {} — disabling Vulkan GUI hook", other);
            vulkan::disable();
            render_hook::init();
        }
        None => {
            render_hook::init();
            vulkan::init();
        }
    }
    input_hook::init();
}