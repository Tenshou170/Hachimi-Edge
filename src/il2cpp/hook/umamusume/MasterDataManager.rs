use crate::{
    il2cpp::{
        symbols::{get_field_from_name, get_method_addr_opt, SingletonLike},
        types::*
    }
};

static mut CLASS: *mut Il2CppClass = 0 as _;
pub fn class() -> *mut Il2CppClass {
    unsafe { CLASS }
}

pub fn instance() -> *mut Il2CppObject {
    let Some(singleton) = SingletonLike::new(class()) else {
        return 0 as _;
    };
    singleton.instance()
}

def_field_object_accessors!(get get__masterSkillData, MASTER_SKILL_DATA_FIELD, Il2CppObject);
def_method_wrapper_fn!(get_masterHomeEventSchedule, GET_MASTERHOMEEVENTSCHEDULE_ADDR, *mut Il2CppObject, this: *mut Il2CppObject);

pub fn init(umamusume: *const Il2CppImage) {
    get_class_or_return!(umamusume, Gallop, MasterDataManager);

    unsafe {
        CLASS = MasterDataManager;

        MASTER_SKILL_DATA_FIELD = get_field_from_name(MasterDataManager, c"<masterSkillData>k__BackingField");
        GET_MASTERHOMEEVENTSCHEDULE_ADDR = get_method_addr_opt(MasterDataManager, c"get_masterHomeEventSchedule", 0).unwrap_or(0);
    }
}
