use crate::{
    core::{game::Region, Hachimi},
    il2cpp::{
        ext::{Il2CppObjectExt, Il2CppStringExt, StringExt},
        hook::UnityEngine_CoreModule::Transform,
        symbols::get_method_addr,
        types::*,
    },
};

fn is_target_input_field(this: *mut Il2CppObject) -> bool {
    let mut tf = unsafe { (*this).transform() };
    for _ in 0..5 {
        if tf.is_null() {
            return false;
        }
        let name = unsafe { (*tf).name() };
        if name.contains("DialogTrainerSkillAutoActivateSetting") {
            return true;
        }
        tf = Transform::get_parent(tf);
    }
    false
}

type SetTextFn = extern "C" fn(this: *mut Il2CppObject, value: *mut Il2CppString, send_callback: bool);
extern "C" fn SetText(this: *mut Il2CppObject, value: *mut Il2CppString, send_callback: bool) {
    let orig_fn = get_orig_fn!(SetText, SetTextFn);
    if !this.is_null() && !value.is_null() {
        let utf16 = unsafe { (*value).as_utf16str() };
        if utf16.as_slice().contains(&36) && is_target_input_field(this) {
            let evaluated = Hachimi::instance().template_parser.eval(&utf16.to_string());
            return orig_fn(this, evaluated.to_il2cpp_string(), send_callback);
        }
    }
    orig_fn(this, value, send_callback);
}

pub fn init(UnityEngine_UI: *const Il2CppImage) {
    if Hachimi::instance().game.region != Region::Japan {
        return;
    }

    get_class_or_return!(UnityEngine_UI, "UnityEngine.UI", InputField);

    let SetText_addr = get_method_addr(InputField, c"SetText", 2);
    if SetText_addr != 0 {
        new_hook!(SetText_addr, SetText);
    }
}
