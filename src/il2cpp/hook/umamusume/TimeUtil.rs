use std::sync::atomic::{AtomicI32, Ordering};
use crate::{core::Hachimi, il2cpp::{symbols::get_method_addr, types::*}};
pub use super::GameDefine::BgSeason;

static LAST_ORIG_SEASON: AtomicI32 = AtomicI32::new(BgSeason::None as i32);

pub fn last_orig_season() -> i32 {
    LAST_ORIG_SEASON.load(Ordering::Relaxed)
}

// public static BgSeason GetSeasonForHome(DateTime dateTime) { }
type GetSeasonForHomeFn = extern "C" fn(dateTime: *mut Il2CppObject) -> BgSeason;
extern "C" fn GetSeasonForHome(dateTime: *mut Il2CppObject) -> BgSeason {
    let orig = get_orig_fn!(GetSeasonForHome, GetSeasonForHomeFn)(dateTime);
    LAST_ORIG_SEASON.store(orig as i32, Ordering::Relaxed);
    let bg_season = Hachimi::instance().config.load().homescreen_bgseason;

    if bg_season > BgSeason::None && bg_season <= BgSeason::CherryBlossom {
        bg_season
    } else {
        orig
    }
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, TimeUtil);
    
    let GetSeasonForHome_addr = get_method_addr(TimeUtil, c"GetSeasonForHome", 1);
    new_hook!(GetSeasonForHome_addr, GetSeasonForHome);
}
