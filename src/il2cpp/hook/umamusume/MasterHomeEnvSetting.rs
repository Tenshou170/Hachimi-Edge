use crate::il2cpp::{symbols::get_method_addr, types::*};
use super::{GameDefine::BgSeason, TimeUtil};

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

    // Seasonal/event themes (e.g. Christmas, anniversary) may only define home_env_setting
    // rows for the active season. If a season override misses, retry with the game's original
    // season from TimeUtil::GetSeasonForHome instead of returning null and crashing.
    let orig_season = TimeUtil::last_orig_season();
    if orig_season != BgSeason::None as i32 && season != orig_season {
        let fallback = orig_fn(this, home_set_id, home_event_type, orig_season, weather, timezone);
        if !fallback.is_null() {
            debug!(
                "home_env_setting miss for (set={}, event={}, season={}, weather={}, tz={}); fell back to season={}",
                home_set_id, home_event_type, season, weather, timezone, orig_season
            );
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
