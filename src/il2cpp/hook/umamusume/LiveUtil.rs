use crate::{
    core::Hachimi,
    il2cpp::{symbols::get_method_addr_opt, types::*},
};

type GetSingCharaIdListFn = extern "C" fn(
    songId: i32,
    songPartNumber: i32,
    allCharaIdArray: *mut Il2CppArray,
    vocalCharaIdArray: *mut Il2CppArray,
    shuffledCharaDataList: *mut Il2CppObject,
) -> *mut Il2CppObject;

fn apply_vocal_overrides(array: *mut Il2CppArray, chara_vo_ids: &[i32; 6]) {
    if array.is_null() {
        return;
    }
    unsafe {
        let len = (*array).max_length as usize;
        if len == 0 || len > 64 {
            return;
        }
        let data_ptr = array.add(1) as *mut i32;
        let slice = std::slice::from_raw_parts_mut(data_ptr, len);
        for (slot, &new_id) in slice.iter_mut().zip(chara_vo_ids.iter()) {
            if new_id != 0 {
                *slot = new_id;
            }
        }
    }
}

extern "C" fn GetSingCharaIdList(
    songId: i32,
    songPartNumber: i32,
    allCharaIdArray: *mut Il2CppArray,
    vocalCharaIdArray: *mut Il2CppArray,
    shuffledCharaDataList: *mut Il2CppObject,
) -> *mut Il2CppObject {
    if songId > 0 {
        let config = Hachimi::instance().config.load();
        let chara_vo_ids = config
            .live_vocals_swap_presets
            .get(&songId)
            .unwrap_or(&config.live_vocals_swap);

        if chara_vo_ids.iter().any(|&id| id != 0) {
            apply_vocal_overrides(vocalCharaIdArray, chara_vo_ids);
            apply_vocal_overrides(allCharaIdArray, chara_vo_ids);
        }
    }

    get_orig_fn!(GetSingCharaIdList, GetSingCharaIdListFn)(
        songId,
        songPartNumber,
        allCharaIdArray,
        vocalCharaIdArray,
        shuffledCharaDataList,
    )
}

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, "Gallop", LiveUtil);

    let Some(addr) = get_method_addr_opt(LiveUtil, c"GetSingCharaIdList", 5) else {
        warn!("LiveUtil::GetSingCharaIdList/5 not found; live vocals swap disabled");
        return;
    };
    new_hook!(addr, GetSingCharaIdList);
}

