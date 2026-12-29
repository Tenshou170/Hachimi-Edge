use std::sync::atomic::{AtomicI32, Ordering};
use crate::{core::Hachimi, il2cpp::{symbols::{get_method_addr, get_method_addr_opt}, types::*}};
pub use super::GameDefine::BgSeason;
use super::{HomeDefine, MasterDataManager, MasterHomeEventSchedule};

static LAST_ORIG_SEASON: AtomicI32 = AtomicI32::new(BgSeason::None as i32);

pub fn last_orig_season() -> i32 {
    LAST_ORIG_SEASON.load(Ordering::Relaxed)
}

def_method_wrapper_fn!(GetServerTimeStamp, GET_SERVERTIMESTAMP_ADDR, i64,);

// public static BgSeason GetSeasonForHome(DateTime dateTime) { }
type GetSeasonForHomeFn = extern "C" fn(dateTime: *mut Il2CppObject) -> BgSeason;
extern "C" fn GetSeasonForHome(dateTime: *mut Il2CppObject) -> BgSeason {
    let orig = get_orig_fn!(GetSeasonForHome, GetSeasonForHomeFn)(dateTime);
    LAST_ORIG_SEASON.store(orig as i32, Ordering::Relaxed);
    let bg_season = Hachimi::instance().config.load().homescreen_bgseason;

    if bg_season <= BgSeason::None || bg_season > BgSeason::CherryBlossom {
        return orig;
    }

    let master_mgr = MasterDataManager::instance();
    if master_mgr.is_null() {
        return orig;
    }

    let master_home_event = MasterDataManager::get_masterHomeEventSchedule(master_mgr);
    if master_home_event.is_null() {
        return orig;
    }

    let home_event_id = MasterHomeEventSchedule::GetEventId(GetServerTimeStamp());
    debug!("home_event_id {}", home_event_id);
    if home_event_id != HomeDefine::DefaultHomeEventId {
        return orig;
    }

    bg_season
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, TimeUtil);

    unsafe {
        GET_SERVERTIMESTAMP_ADDR = get_method_addr_opt(TimeUtil, c"GetServerTimeStamp", 0).unwrap_or(0);
    }

    let GetSeasonForHome_addr = get_method_addr(TimeUtil, c"GetSeasonForHome", 1);
    new_hook!(GetSeasonForHome_addr, GetSeasonForHome);
}
