use crate::{
    core::{hachimi::UITextConfig, Hachimi},
    il2cpp::{
        ext::{Il2CppStringExt, StringExt},
        symbols::{get_field_from_name, get_field_from_name_opt, get_field_value, get_method_addr},
        types::*,
        hook::{
            UnityEngine_CoreModule::{Behaviour, Component, GameObject, Object, RectTransform},
            UnityEngine_UI::{ContentSizeFitter, Text as UIText},
        },
        api::{il2cpp_class_get_type, il2cpp_type_get_object},
    },
};

use super::{ButtonCommon, TextCommon};
use std::{collections::HashMap, ptr::null_mut, sync::Mutex};
use once_cell::sync::Lazy;

#[derive(Clone, Copy)]
struct StoredPosition {
    base: Vector2_t,
    applied: Vector2_t,
}

// Keep cached baselines across UI refreshes; Unity reuses these RectTransforms without resetting their positions.
static ORIGINAL_POSITIONS: Lazy<Mutex<HashMap<i32, StoredPosition>>> = Lazy::new(|| Mutex::new(HashMap::new()));

type UpdateViewFn = extern "C" fn(this: *mut Il2CppObject);

// enhance menu hook
extern "C" fn UpdateView(this: *mut Il2CppObject) {
    if this.is_null() {
        get_orig_fn!(UpdateView, UpdateViewFn)(this);
        return;
    }
    
    // validate context before proceeding
    if !is_valid_enhancement_context(this) {
        get_orig_fn!(UpdateView, UpdateViewFn)(this);
        return;
    }

    // call the UI first
    get_orig_fn!(UpdateView, UpdateViewFn)(this);
    
    // apply configs for enhance menu after calling UI
    apply_button_configs(this);
}

fn is_valid_enhancement_context(this: *mut Il2CppObject) -> bool {
    if this.is_null() || !Object::op_Implicit(this) {
        return false;
    }

    let card_button = get_cardRootButton(this);
    // op_Implicit also rejects destroyed Unity objects, which field getters can
    // still hand back during scene teardown (e.g. returning home from the
    // mission dialog while an asset unload is in flight).
    if card_button.is_null() || !Object::op_Implicit(card_button) {
        return false;
    }
    
    let game_object = Component::get_gameObject(card_button);
    if game_object.is_null() || !Object::op_Implicit(game_object) {
        return false;
    }
    
    let button_name = Object::get_name(game_object);
    if button_name.is_null() {
        return false;
    }
    
    let button_name_str = unsafe { (*button_name).as_utf16str().to_string() };
    let button_name_lower = button_name_str.to_lowercase();
    
    // skip unwanted contexts
    const EXCLUDED_CONTEXTS: &[&str] = &[
        "story", "race", "circle", "shop", 
        "gacha", "mission", "present"
    ];
    
    for &context in EXCLUDED_CONTEXTS {
        if button_name_lower.contains(context) {
            return false;
        }
    }
    
    true
}

fn apply_button_configs(this: *mut Il2CppObject) {
    let config = &Hachimi::instance().localized_data.load().config;
    let Some(overrides) = config.home_buttons_override.as_ref() else { return };

    macro_rules! apply { ($cfg:ident, $getter:ident) => {
        if let Some(c) = overrides.$cfg.as_ref() {
            let b = $getter(this);
            if !b.is_null() && Object::op_Implicit(b) { 
                apply_button_config(b, c, stringify!($cfg), overrides.disable_top_text);
            }
        }
    }}

    apply!(root_trainee_button, get_cardRootButton);
    apply!(root_support_card_button, get_supportCardRootButton);
    apply!(root_veteran_button, get_trainedCharaRootButton);
    apply!(trainee_list_button, get_characterCardCatalogButton);
    apply!(trainee_potential_lvl_up_button, get_cardLvUpButton);
    apply!(trainee_hint_lvl_up_button, get_hintLvUpButton);
    apply!(trainee_star_unlock_button, get_cardLimitBreakButton);
    apply!(trainee_star_piece_storage_button, get_pieceExchangeButton);
    apply!(support_card_deck_button, get_supportEditButton);
    apply!(support_card_storage_button, get_supportSellButton);
    apply!(support_card_list_button, get_supportListButton);
    apply!(support_lvl_up_button, get_supportLvUpButton);
    apply!(support_uncap_button, get_supportLimitBreakButton);
    apply!(veteran_list_button, get_trainedListButton);
    
    // handle layout differences safely: new team edit button (JP) vs legacy team edit button (GLB/TW)
    if let Some(c) = overrides.veteran_edit_team_button.as_ref() {
        let b = get_newTeamEditButton(this);
        if !b.is_null() && Object::op_Implicit(b) {
            apply_button_config(b, c, "veteran_edit_team_button", overrides.disable_top_text);
        } else {
            let b = get_teamEditButton(this);
            if !b.is_null() && Object::op_Implicit(b) {
                apply_button_config(b, c, "veteran_edit_team_button", overrides.disable_top_text);
            }
        }
    }
    
    apply!(root_veteran_short_button, get_trainedCharaRootShortButton);
    apply!(root_legacies_button, get_successionOnlyCharaRootButton);
    apply!(veteran_transfer_requests_button, get_transferButton);
    apply!(legacies_scout_button, get_successionOnlyStartButton);
    apply!(legacies_list_button, get_successionOnlyListButton);
}

fn apply_button_config(button: *mut Il2CppObject, config: &UITextConfig, config_name: &str, disable_top_text: bool) {
    // Skip buttons whose underlying object was destroyed mid-frame (scene
    // teardown); touching them crashes inside the engine.
    if button.is_null() || !Object::op_Implicit(button) {
        return;
    }

    let text_components = collect_text_components(button, config_name);
    if text_components.is_empty() {
        return;
    }

    if disable_top_text {
        let (disable_idx, main_idx) = if config_name == "legacies_scout_button" {
            (1, 0)
        } else {
            (0, 1)
        };

        if let Some(&disable_comp) = text_components.get(disable_idx) {
            if !disable_comp.is_null() {
                let go = Component::get_gameObject(disable_comp);
                if !go.is_null() {
                    GameObject::SetActive(go, false);
                }
            }
        }

        if let Some(&main_comp) = text_components.get(main_idx) {
            if !main_comp.is_null() {
                apply_text_config(main_comp, config, 0);
                apply_position_offset(main_comp, config, 0);
            }
        }
        return;
    }

    for (index, &text_component) in text_components.iter().enumerate() {
        if text_component.is_null() { continue; }
        apply_text_config(text_component, config, index);
        apply_position_offset(text_component, config, index);
    }
}

fn collect_text_components(button: *mut Il2CppObject, config_name: &str) -> Vec<*mut Il2CppObject> {
    let game_object = Component::get_gameObject(button);
    if game_object.is_null() {
        return Vec::new();
    }

    // we need to find some strings in some problematic buttons
    if config_name == "legacies_scout_button" {
        let text_class = UIText::class();
        if text_class.is_null() {
            return Vec::new();
        }
        let text_type_obj = il2cpp_type_get_object(il2cpp_class_get_type(text_class));
        if text_type_obj.is_null() {
            return Vec::new();
        }

        let mut custom_components = vec![std::ptr::null_mut(); 2];
        let text_objects = GameObject::GetComponentsInChildren(game_object, text_type_obj, true);
        if !text_objects.this.is_null() {
            let text_slice = unsafe { text_objects.as_slice() };
            for text_obj in text_slice {
                if text_obj.is_null() || !Object::op_Implicit(*text_obj) { continue; }
                let t_go = Component::get_gameObject(*text_obj);
                if t_go.is_null() { continue; }
                let name_ptr = Object::get_name(t_go);
                if name_ptr.is_null() { continue; }
                let name = unsafe { (*name_ptr).as_utf16str().to_string() };
                if name == "まとめて獲得" {
                    custom_components[0] = *text_obj; // text
                } else if name == "継承専用ウマ娘" {
                    custom_components[1] = *text_obj; // text_top
                }
            }
        }
        return custom_components;
    }

    let mut text_components = Vec::new();

    let target_text = ButtonCommon::get_TargetText(button);
    if !target_text.is_null() && Object::op_Implicit(target_text) {
        text_components.push(target_text);
    }
    
    let text_objects = GameObject::GetComponentsInChildren(game_object, TextCommon::type_object(), true);
    if text_objects.this.is_null() {
        return text_components;
    }
    
    let text_slice = unsafe { text_objects.as_slice() };
    for text_obj in text_slice.iter() {
        if !text_obj.is_null() && Object::op_Implicit(*text_obj) && !text_components.contains(text_obj) {
            text_components.push(*text_obj);
        }
    }
    
    text_components
}

fn apply_text_config(text_component: *mut Il2CppObject, config: &UITextConfig, index: usize) {
    if text_component.is_null() || !Object::op_Implicit(text_component) {
        return;
    }

    // index 0 and rest is 'text', index 1 is 'text_top'
    let text_to_apply = if index == 1 {
        config.text_top.as_ref()
    } else {
        config.text.as_ref()
    };

    if let Some(text) = text_to_apply {
        UIText::set_text(text_component, text.to_il2cpp_string());
    }

    if let Some(font_size) = config.font_size {
        UIText::set_fontSize(text_component, font_size);
    }

    if let Some(line_spacing) = config.line_spacing {
        UIText::set_lineSpacing(text_component, line_spacing);
    }

    if let Some(ho) = config.horizontal_overflow {
        UIText::set_horizontalOverflow(text_component, ho);
    }

    if let Some(vo) = config.vertical_overflow {
        UIText::set_verticalOverflow(text_component, vo);
    }

    if let Some(bf) = config.best_fit {
        UIText::set_resizeTextForBestFit(text_component, bf);
    }

    if let Some(min) = config.min_size {
        UIText::set_resizeTextMinSize(text_component, min);
    }

    if let Some(max) = config.max_size {
        UIText::set_resizeTextMaxSize(text_component, max);
    }

    if let Some(ta) = config.text_anchor {
        if (0..=8).contains(&ta) {
            UIText::set_alignment(text_component, unsafe { std::mem::transmute(ta) });
        }
    }

    if let Some(csf_enabled) = config.content_size_fitter {
        let go = Component::get_gameObject(text_component);
        if !go.is_null() && Object::op_Implicit(go) {
            let csf = GameObject::GetComponent(go, ContentSizeFitter::type_object());
            if !csf.is_null() && Object::op_Implicit(csf) {
                Behaviour::set_enabled(csf, csf_enabled);
            }
        }
    }
}

fn apply_position_offset(text_component: *mut Il2CppObject, config: &UITextConfig, index: usize) {
    let offset_x = if index == 1 { config.position_offset_x_top } else { config.position_offset_x };
    let offset_y = if index == 1 { config.position_offset_y_top } else { config.position_offset_y };

    let has_rect_overrides = config.sizedelta_x.is_some()
        || config.sizedelta_y.is_some()
        || config.pivot_x.is_some()
        || config.pivot_y.is_some()
        || config.anchor_min_x.is_some()
        || config.anchor_min_y.is_some()
        || config.anchor_max_x.is_some()
        || config.anchor_max_y.is_some()
        || config.offset_min_x.is_some()
        || config.offset_min_y.is_some()
        || config.offset_max_x.is_some()
        || config.offset_max_y.is_some()
        || config.anchored_position_x.is_some()
        || config.anchored_position_y.is_some()
        || offset_x.is_some()
        || offset_y.is_some();

    if !has_rect_overrides {
        return;
    }

    let Some(rect_transform) = get_rect_transform(text_component) else { return };
    if rect_transform.is_null() || !Object::op_Implicit(rect_transform) { return; }

    if config.sizedelta_x.is_some() || config.sizedelta_y.is_some() {
        let mut size_delta = RectTransform::get_sizeDelta(rect_transform);
        if let Some(x) = config.sizedelta_x { size_delta.x = x; }
        if let Some(y) = config.sizedelta_y { size_delta.y = y; }
        RectTransform::set_sizeDelta(rect_transform, size_delta);
    }

    if config.pivot_x.is_some() || config.pivot_y.is_some() {
        let mut pivot = RectTransform::get_pivot(rect_transform);
        if let Some(x) = config.pivot_x { pivot.x = x; }
        if let Some(y) = config.pivot_y { pivot.y = y; }
        RectTransform::set_pivot(rect_transform, pivot);
    }

    if config.anchor_min_x.is_some() || config.anchor_min_y.is_some() {
        let mut anchor_min = RectTransform::get_anchorMin(rect_transform);
        if let Some(x) = config.anchor_min_x { anchor_min.x = x; }
        if let Some(y) = config.anchor_min_y { anchor_min.y = y; }
        RectTransform::set_anchorMin(rect_transform, anchor_min);
    }

    if config.anchor_max_x.is_some() || config.anchor_max_y.is_some() {
        let mut anchor_max = RectTransform::get_anchorMax(rect_transform);
        if let Some(x) = config.anchor_max_x { anchor_max.x = x; }
        if let Some(y) = config.anchor_max_y { anchor_max.y = y; }
        RectTransform::set_anchorMax(rect_transform, anchor_max);
    }

    if config.offset_min_x.is_some() || config.offset_min_y.is_some() {
        let mut offset_min = RectTransform::get_offsetMin(rect_transform);
        if let Some(x) = config.offset_min_x { offset_min.x = x; }
        if let Some(y) = config.offset_min_y { offset_min.y = y; }
        RectTransform::set_offsetMin(rect_transform, offset_min);
    }

    if config.offset_max_x.is_some() || config.offset_max_y.is_some() {
        let mut offset_max = RectTransform::get_offsetMax(rect_transform);
        if let Some(x) = config.offset_max_x { offset_max.x = x; }
        if let Some(y) = config.offset_max_y { offset_max.y = y; }
        RectTransform::set_offsetMax(rect_transform, offset_max);
    }

    if config.anchored_position_x.is_some()
        || config.anchored_position_y.is_some()
        || offset_x.is_some()
        || offset_y.is_some()
    {
        let instance_id = Object::get_instanceID(rect_transform);
        let current_pos = RectTransform::get_anchoredPosition(rect_transform);

        let mut map = ORIGINAL_POSITIONS.lock().unwrap();
        let base_pos = match map.get(&instance_id) {
            Some(stored) => {
                if (current_pos.x - stored.applied.x).abs() < 0.1 && (current_pos.y - stored.applied.y).abs() < 0.1 {
                    stored.base
                } else {
                    current_pos
                }
            }
            None => current_pos,
        };

        let target_pos = Vector2_t {
            x: config.anchored_position_x.unwrap_or(base_pos.x) + offset_x.unwrap_or(0.0),
            y: config.anchored_position_y.unwrap_or(base_pos.y) + offset_y.unwrap_or(0.0),
        };

        map.insert(instance_id, StoredPosition {
            base: base_pos,
            applied: target_pos,
        });
        drop(map);

        if (current_pos.x - target_pos.x).abs() >= 0.01 || (current_pos.y - target_pos.y).abs() >= 0.01 {
            RectTransform::set_anchoredPosition(rect_transform, target_pos);
        }
    }
}

fn get_rect_transform(text_component: *mut Il2CppObject) -> Option<*mut Il2CppObject> {
    if text_component.is_null() || !Object::op_Implicit(text_component) {
        return None;
    }

    let rect_transform = Component::get_transform(text_component);
    if rect_transform.is_null() || !Object::op_Implicit(rect_transform) {
        None
    } else {
        Some(rect_transform)
    }
}


static mut CARD_ROOT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_CARD_ROOT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut TRAINED_CHARA_ROOT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut CHARACTER_CARD_CATALOG_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut CARD_LV_UP_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut HINT_LV_UP_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut CARD_LIMIT_BREAK_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut PIECE_EXCHANGE_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_EDIT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_SELL_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_LIST_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut TRAINED_LIST_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut NEW_TEAM_EDIT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_LV_UP_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUPPORT_LIMIT_BREAK_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut TEAM_EDIT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut TRANSFER_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut TRAINED_CHARA_ROOT_SHORT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUCCESSION_ONLY_CHARA_ROOT_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUCCESSION_ONLY_START_BUTTON_FIELD: *mut FieldInfo = null_mut();
static mut SUCCESSION_ONLY_LIST_BUTTON_FIELD: *mut FieldInfo = null_mut();

// public getter functions
pub fn get_cardRootButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { CARD_ROOT_BUTTON_FIELD })
}

pub fn get_supportCardRootButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_CARD_ROOT_BUTTON_FIELD })
}

pub fn get_trainedCharaRootButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { TRAINED_CHARA_ROOT_BUTTON_FIELD })
}

pub fn get_characterCardCatalogButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { CHARACTER_CARD_CATALOG_BUTTON_FIELD })
}

pub fn get_cardLvUpButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { CARD_LV_UP_BUTTON_FIELD })
}

pub fn get_hintLvUpButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { HINT_LV_UP_BUTTON_FIELD })
}

pub fn get_cardLimitBreakButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { CARD_LIMIT_BREAK_BUTTON_FIELD })
}

pub fn get_pieceExchangeButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { PIECE_EXCHANGE_BUTTON_FIELD })
}

pub fn get_supportEditButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_EDIT_BUTTON_FIELD })
}

pub fn get_supportSellButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_SELL_BUTTON_FIELD })
}

pub fn get_supportListButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_LIST_BUTTON_FIELD })
}

pub fn get_trainedListButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { TRAINED_LIST_BUTTON_FIELD })
}

pub fn get_supportLvUpButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_LV_UP_BUTTON_FIELD })
}

pub fn get_supportLimitBreakButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUPPORT_LIMIT_BREAK_BUTTON_FIELD })
}

pub fn get_newTeamEditButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { NEW_TEAM_EDIT_BUTTON_FIELD }) 
}

pub fn get_teamEditButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { TEAM_EDIT_BUTTON_FIELD })
}

pub fn get_transferButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { TRANSFER_BUTTON_FIELD }) 
}

pub fn get_trainedCharaRootShortButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { TRAINED_CHARA_ROOT_SHORT_BUTTON_FIELD }) 
}

pub fn get_successionOnlyCharaRootButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUCCESSION_ONLY_CHARA_ROOT_BUTTON_FIELD }) 
}

pub fn get_successionOnlyStartButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUCCESSION_ONLY_START_BUTTON_FIELD }) 
}

pub fn get_successionOnlyListButton(this: *mut Il2CppObject) -> *mut Il2CppObject {
    get_field_value(this, unsafe { SUCCESSION_ONLY_LIST_BUTTON_FIELD }) 
}


pub fn init(Plugins: *const Il2CppImage) {
    get_class_or_return!(Plugins, Gallop, CharacterHomeTopUI);

    let UpdateView_addr = get_method_addr(CharacterHomeTopUI, c"UpdateView", 0);
    new_hook!(UpdateView_addr, UpdateView);

    get_class_or_return!(Plugins, Gallop, CharacterHomeTopUI);

    unsafe {
        CARD_ROOT_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_cardRootButton");
        SUPPORT_CARD_ROOT_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_supportCardRootButton");
        TRAINED_CHARA_ROOT_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_trainedCharaRootButton");
        CHARACTER_CARD_CATALOG_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_characterCardCatalogButton");
        CARD_LV_UP_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_cardLvUpButton");
        HINT_LV_UP_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_hintLvUpButton");
        CARD_LIMIT_BREAK_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_cardLimitBreakButton");
        PIECE_EXCHANGE_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_pieceExchangeButton");
        SUPPORT_EDIT_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_supportEditButton");
        SUPPORT_SELL_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_supportSellButton");
        SUPPORT_LIST_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_supportListButton");
        TRAINED_LIST_BUTTON_FIELD = get_field_from_name(CharacterHomeTopUI, c"_trainedListButton");

        NEW_TEAM_EDIT_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_newTeamEditButton").unwrap_or(null_mut());
        TRANSFER_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_transferButton").unwrap_or(null_mut());
        TRAINED_CHARA_ROOT_SHORT_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_trainedCharaRootShortButton").unwrap_or(null_mut());
        SUCCESSION_ONLY_CHARA_ROOT_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_successionOnlyCharaRootButton").unwrap_or(null_mut());
        SUCCESSION_ONLY_START_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_successionOnlyStartButton").unwrap_or(null_mut());
        SUCCESSION_ONLY_LIST_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_successionOnlyListButton").unwrap_or(null_mut());
        TEAM_EDIT_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_teamEditButton").unwrap_or(null_mut());
        SUPPORT_LV_UP_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_supportLvUpButton").unwrap_or(null_mut());
        SUPPORT_LIMIT_BREAK_BUTTON_FIELD = get_field_from_name_opt(CharacterHomeTopUI, c"_supportLimitBreakButton").unwrap_or(null_mut());
    }
}
