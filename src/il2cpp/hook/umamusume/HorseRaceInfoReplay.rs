use std::{
    collections::HashMap,
    sync::Mutex,
};

use once_cell::sync::Lazy;

use crate::{
    core::Hachimi,
    il2cpp::{
        symbols::get_method_addr,
        types::*,
    },
    core::free_camera,
};

use super::{HorseData, HorseRaceInfo};

static RACE_INFO_GATE_NO: Lazy<Mutex<HashMap<usize, i32>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

pub fn clear_gate_no_cache() {
    RACE_INFO_GATE_NO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

type HorseRaceInfoReplayCtorFn = extern "C" fn(
    this: *mut Il2CppObject,
    data: *mut Il2CppObject,
    reader: *mut Il2CppObject,
);
extern "C" fn ctor(
    this: *mut Il2CppObject,
    data: *mut Il2CppObject,
    reader: *mut Il2CppObject,
) {
    get_orig_fn!(ctor, HorseRaceInfoReplayCtorFn)(this, data, reader);

    if data.is_null() {
        return;
    }

    let gate_no = HorseData::get_GateNo(data);
    RACE_INFO_GATE_NO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(this as usize, gate_no - 1);
}

fn sync_race_target(this: *mut Il2CppObject) {
    if this.is_null() || !Hachimi::instance().config.load().free_camera.enabled {
        return;
    }

    let gate_no = RACE_INFO_GATE_NO
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&(this as usize))
        .copied()
        .unwrap_or(-1);
    if gate_no < 0 {
        return;
    }

    let pos = HorseRaceInfo::get__position(this);
    let rot = HorseRaceInfo::get__rotationOnLane(this);
    free_camera::update_race_target(gate_no, pos, rot);
}

type UpdateFn = extern "C" fn(this: *mut Il2CppObject, delta_time: f32) -> bool;
extern "C" fn Update(this: *mut Il2CppObject, delta_time: f32) -> bool {
    let result = get_orig_fn!(Update, UpdateFn)(this, delta_time);
    sync_race_target(this);
    result
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, HorseRaceInfoReplay);

    let ctor_addr = get_method_addr(HorseRaceInfoReplay, c".ctor", 2);
    new_hook!(ctor_addr, ctor);

    let Update_addr = get_method_addr(HorseRaceInfoReplay, c"Update", 1);
    new_hook!(Update_addr, Update);
}
