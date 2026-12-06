pub mod render_hook;
pub mod input;
pub mod bloom;
mod d3d11_backup;
mod d3d11_painter;
pub(crate) mod smaa;

pub fn init() {
    render_hook::init();
}