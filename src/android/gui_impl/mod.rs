pub(crate) mod bloom;
pub(crate) mod render_hook;
pub(crate) mod smaa;
pub(crate) mod vulkan;
pub(crate) mod vulkan_egui;
pub mod input_hook;
pub mod keymap;

pub fn init() {
    render_hook::init();
    vulkan::init();
    input_hook::init();
}