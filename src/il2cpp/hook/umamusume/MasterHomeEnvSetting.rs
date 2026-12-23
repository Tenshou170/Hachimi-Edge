use std::sync::Mutex;
use fnv::FnvHashSet;
use once_cell::sync::Lazy;
use rust_i18n::t;

use crate::{
    core::Gui,
    il2cpp::{symbols::get_method_addr, types::*},
};
use super::{GameDefine::BgSeason, TimeUtil};

static NOTIFIED_FALLBACKS: Lazy<Mutex<FnvHashSet<(i32, i32, i32)>>> =
    Lazy::new(|| Mutex::new(FnvHashSet::default()));

fn notify_fallback_once(home_set_id: i32, home_event_type: i32, season: i32) {
    let key = (home_set_id, home_event_type, season);
    let already_notified = NOTIFIED_FALLBACKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&key);
    if already_notified {
        return;
    }

    if let Some(mutex) = Gui::instance() {
        if let Ok(mut gui) = mutex.try_lock() {
            gui.show_notification(&t!("notification.homescreen_bgseason_fallback"));
            NOTIFIED_FALLBACKS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key);
        }
    }
}

// public MasterHomeEnvSetting.HomeEnvSetting GetWithHomeSetIdAndHomeEventTypeAndSeasonAndWeatherAndTimezone(
//     int homeSetId, int homeEventType, int season, int weather, int timezone
// ) { }
type GetEnvSettingFn = extern "C" fn(
    this: *mut Il2CppObject,
    home_set_id: i32,
    home_event_type: i32,
    season: i32,
    weather: i32,
    timezone: i32,
) -> *mut Il2CppObject;

extern "C" fn GetWithHomeSetIdAndHomeEventTypeAndSeasonAndWeatherAndTimezone(
    this: *mut Il2CppObject,
    home_set_id: i32,
    home_event_type: i32,
    season: i32,
    weather: i32,
    timezone: i32,
) -> *mut Il2CppObject {
    let orig_fn = get_orig_fn!(
        GetWithHomeSetIdAndHomeEventTypeAndSeasonAndWeatherAndTimezone,
        GetEnvSettingFn
    );
    let res = orig_fn(this, home_set_id, home_event_type, season, weather, timezone);
    if !res.is_null() {
        return res;
    }

    // 1. Force the selected season override by retrying with the standard (non-event)
    //    home_event_type = 0 row if the active event theme (e.g. Christmas) lacks it.
    if home_event_type != 0 {
        let non_event = orig_fn(this, home_set_id, 0, season, weather, timezone);
        if !non_event.is_null() {
            debug!(
                "home_env_setting miss for (set={}, event={}, season={}, weather={}, tz={}); forced season using event=0",
                home_set_id, home_event_type, season, weather, timezone
            );
            return non_event;
        }
    }

    // 2. Final safeguard: fall back to the game's original season from
    //    TimeUtil::GetSeasonForHome so we never return null and crash, and report once.
    let orig_season = TimeUtil::last_orig_season();
    if orig_season != BgSeason::None as i32 && season != orig_season {
        let fallback = orig_fn(this, home_set_id, home_event_type, orig_season, weather, timezone);
        if !fallback.is_null() {
            warn!(
                "home_env_setting miss for (set={}, event={}, season={}, weather={}, tz={}); fell back to season={}",
                home_set_id, home_event_type, season, weather, timezone, orig_season
            );
            notify_fallback_once(home_set_id, home_event_type, season);
            return fallback;
        }
    }

    res
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, MasterHomeEnvSetting);

    let addr = get_method_addr(
        MasterHomeEnvSetting,
        c"GetWithHomeSetIdAndHomeEventTypeAndSeasonAndWeatherAndTimezone",
        5,
    );
    new_hook!(addr, GetWithHomeSetIdAndHomeEventTypeAndSeasonAndWeatherAndTimezone);
}
