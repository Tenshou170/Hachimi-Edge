use crate::il2cpp::{
    symbols::get_method_addr,
    types::*,
};

use super::RaceResultScene;

type OnDestroyFn = extern "C" fn(this: *mut Il2CppObject);
extern "C" fn OnDestroy(this: *mut Il2CppObject) {
    RaceResultScene::clear_active();
    get_orig_fn!(OnDestroy, OnDestroyFn)(this);
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, "Gallop", RaceEffectManager);

    let OnDestroy_addr = get_method_addr(RaceEffectManager, c"OnDestroy", 0);
    new_hook!(OnDestroy_addr, OnDestroy);
}
