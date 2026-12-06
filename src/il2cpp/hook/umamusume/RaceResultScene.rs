use std::sync::atomic::{AtomicBool, Ordering};

use crate::il2cpp::{symbols::get_method_addr_opt, types::*};

use super::RaceViewBase;

static RACE_RESULT_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    RACE_RESULT_ACTIVE.load(Ordering::Acquire)
}

pub fn clear_active() {
    RACE_RESULT_ACTIVE.store(false, Ordering::Release);
}

fn set_active() {
    if !RACE_RESULT_ACTIVE.swap(true, Ordering::AcqRel) {
        RaceViewBase::restore_race_disabled_heads(0, true);
    }
}

type NoArgsFn = extern "C" fn(this: *mut Il2CppObject);

extern "C" fn SetupCapture(this: *mut Il2CppObject) {
    set_active();
    get_orig_fn!(SetupCapture, NoArgsFn)(this);
}

extern "C" fn SetupTeamCapture(this: *mut Il2CppObject) {
    set_active();
    get_orig_fn!(SetupTeamCapture, NoArgsFn)(this);
}

extern "C" fn AlterUpdate(this: *mut Il2CppObject) {
    set_active();
    get_orig_fn!(AlterUpdate, NoArgsFn)(this);
}

extern "C" fn AlterLateUpdate(this: *mut Il2CppObject) {
    set_active();
    get_orig_fn!(AlterLateUpdate, NoArgsFn)(this);
}

extern "C" fn Release(this: *mut Il2CppObject) {
    clear_active();
    get_orig_fn!(Release, NoArgsFn)(this);
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, RaceResultScene);

    if let Some(addr) = get_method_addr_opt(RaceResultScene, c"SetupCapture", 0) {
        new_hook!(addr, SetupCapture);
    }

    if let Some(addr) = get_method_addr_opt(RaceResultScene, c"SetupTeamCapture", 0) {
        new_hook!(addr, SetupTeamCapture);
    }

    if let Some(addr) = get_method_addr_opt(RaceResultScene, c"AlterUpdate", 0) {
        new_hook!(addr, AlterUpdate);
    } else if let Some(addr) = get_method_addr_opt(RaceResultScene, c"AlterLateUpdate", 0) {
        new_hook!(addr, AlterLateUpdate);
    }

    if let Some(addr) = get_method_addr_opt(RaceResultScene, c"Release", 0) {
        new_hook!(addr, Release);
    }
}
