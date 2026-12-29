use crate::{
    core::Hachimi,
    il2cpp::{symbols::get_method_addr, types::*},
};

use super::Director;

type LiveVoidFrameFn =
    extern "C" fn(this: *mut Il2CppObject, sheet: *mut Il2CppObject, current_frame: i32);

extern "C" fn AlterUpdate_CameraFov(
    this: *mut Il2CppObject,
    sheet: *mut Il2CppObject,
    current_frame: i32,
) {
    let trainer_live_landscape =
        Director::is_trainer_live() && Hachimi::instance().config.load().trainer_live_landscape;
    if trainer_live_landscape {
        return;
    }
    get_orig_fn!(AlterUpdate_CameraFov, LiveVoidFrameFn)(this, sheet, current_frame);
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, "Gallop.Live.Cutt", LiveTimelineControl);

    let alter_update_camera_fov_addr =
        get_method_addr(LiveTimelineControl, c"AlterUpdate_CameraFov", 2);
    new_hook!(alter_update_camera_fov_addr, AlterUpdate_CameraFov);
}
