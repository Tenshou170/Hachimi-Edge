use super::collapsible_section;
use crate::core::gui::config::ConfigEditor;
#[allow(unused_imports)]
use crate::core::gui::utils::grid_control_w;
#[allow(unused_imports)]
use egui_material3::*;
use rust_i18n::t;
use crate::core::capabilities::{self, Capability};
use crate::il2cpp::hook::umamusume::CameraData::ShadowResolution;
use crate::il2cpp::hook::umamusume::CascadeShadow::ShadowCascadeCount;
use crate::il2cpp::hook::umamusume::GraphicSettings::{GraphicsQuality, MsaaQuality};
use crate::il2cpp::hook::umamusume::StoryTimelineBg3DClipData::ShadowType3d;
use crate::il2cpp::hook::Unity_RenderPipelines_Universal_Runtime::SoftShadowQuality;
use crate::il2cpp::hook::UnityEngine_CoreModule::Texture::AnisoLevel;

#[allow(unused_variables)]
pub fn render(editor: &ConfigEditor, config: &mut crate::core::hachimi::Config, ui: &mut egui::Ui) {
    // ── Performance & Resolution ──────────────────────────────────────────────
    collapsible_section(
        ui,
        "graphics_section_performance",
        t!("config_editor.graphics_section_performance"),
        false,
        |ui| {
            ConfigEditor::list_tile_option_slider(ui, &t!("config_editor.target_fps"), &mut config.target_fps, 30..=240, 1.0, 0);

            // Unfocused FPS cap — independent of the focused Target FPS option.
            #[cfg(target_os = "windows")]
            {
                ConfigEditor::list_tile_option_slider(
                    ui, &t!("config_editor.target_fps_unfocused"), &mut config.windows.target_fps_unfocused, 1..=240, 1.0, 0
                );
            }
            ConfigEditor::list_tile_slider(ui, t!("config_editor.virtual_resolution_multiplier"), &mut config.virtual_res_mult, 1.0..=4.0, 0.1, 1);
            ConfigEditor::list_tile_slider(ui, t!("config_editor.render_scale"), &mut config.render_scale, 0.1..=4.0, 0.05, 2);
            ConfigEditor::list_tile_slider(ui, t!("config_editor.ui_scale"), &mut config.ui_scale, 0.1..=10.0, 0.05, 2);
            ConfigEditor::list_tile_slider(ui, t!("config_editor.ui_animation_scale"), &mut config.ui_animation_scale, 0.1..=10.0, 0.1, 1);
            ConfigEditor::list_tile_combo(ui, t!("config_editor.graphics_quality"), "graphics_quality", &mut config.graphics_quality, &[
                (GraphicsQuality::Default, &t!("default")),
                (GraphicsQuality::Toon1280, "Toon1280"), (GraphicsQuality::Toon1280x2, "Toon1280x2"),
                (GraphicsQuality::Toon1280x4, "Toon1280x4"), (GraphicsQuality::ToonFull, "ToonFull"),
                (GraphicsQuality::Max, "Max"),
            ]);
        },
    );

    // ── Anti-Aliasing & Post-Processing ───────────────────────────────────────
    collapsible_section(
        ui,
        "graphics_section_aa_postfx",
        t!("config_editor.graphics_section_aa_postfx"),
        false,
        |ui| {
            ConfigEditor::list_tile_combo(ui, t!("config_editor.msaa"), "msaa", &mut config.msaa, &[
                (MsaaQuality::Disabled, &t!("default")),
                (MsaaQuality::_2x, "2x"), (MsaaQuality::_4x, "4x"), (MsaaQuality::_8x, "8x"),
            ]);
            {
                use crate::core::hachimi::SmaaQuality;
                #[cfg(target_os = "windows")]
                let (smaa, smaa_temporal) = (&mut config.windows.smaa, &mut config.windows.smaa_temporal);
                #[cfg(target_os = "android")]
                let (smaa, smaa_temporal) = (&mut config.android.smaa, &mut config.android.smaa_temporal);

                #[cfg(any(target_os = "windows", target_os = "android"))]
                {
                    ConfigEditor::list_tile_combo(ui, t!("config_editor.smaa"), "smaa", smaa, &[
                        (SmaaQuality::Off, &t!("off")),
                        (SmaaQuality::Fxaa, "FXAA 3.11"),
                        (SmaaQuality::Low, "SMAA Low"),
                        (SmaaQuality::Medium, "SMAA Medium"),
                        (SmaaQuality::High, "SMAA High"),
                        (SmaaQuality::Ultra, "SMAA Ultra"),
                    ]);
                    if *smaa == SmaaQuality::Off {
                        *smaa_temporal = false;
                    }
                    ui.add_enabled_ui(*smaa != SmaaQuality::Off, |ui| {
                        ConfigEditor::list_tile_switch(ui, t!("config_editor.smaa_temporal"), smaa_temporal, true);
                    });
                }
            }
            #[cfg(any(target_os = "windows", target_os = "android"))]
            {
                #[cfg(target_os = "windows")]
                let custom_bloom = &mut config.windows.custom_bloom;
                #[cfg(target_os = "android")]
                let custom_bloom = &mut config.android.custom_bloom;
                ConfigEditor::list_tile_switch(ui, t!("config_editor.custom_bloom"), custom_bloom, true);

                use crate::core::hachimi::FinalPostPreset;
                let fp = &mut config.final_post;
                if fp.preset == FinalPostPreset::Off && fp.enabled {
                    fp.preset = FinalPostPreset::Custom;
                }
                ConfigEditor::list_tile_combo_tip(
                    ui,
                    t!("config_editor.final_post_preset"),
                    "final_post_preset",
                    &mut fp.preset,
                    &[
                        (FinalPostPreset::Off, &t!("off")),
                        (FinalPostPreset::GameColors, &t!("config_editor.final_post_preset_game")),
                        (FinalPostPreset::EnhancedColors, &t!("config_editor.final_post_preset_enhanced")),
                        (FinalPostPreset::Custom, &t!("config_editor.final_post_preset_custom")),
                    ],
                    &t!("config_editor.final_post_preset_tip"),
                );
                fp.enabled = fp.preset != FinalPostPreset::Off;
                if fp.preset == FinalPostPreset::Custom {
                    collapsible_section(
                        ui,
                        "final_post_custom_settings",
                        t!("config_editor.final_post_custom_settings"),
                        false,
                        |ui| {
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_cas"),
                                &mut fp.cas_sharpness,
                                0.0..=1.0,
                                0.05,
                                2,
                                &t!("config_editor.final_post_cas_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_deband"),
                                &mut fp.deband_strength,
                                0.0..=2.0,
                                0.1,
                                1,
                                &t!("config_editor.final_post_deband_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_exposure"),
                                &mut fp.exposure,
                                -1.0..=1.0,
                                0.05,
                                2,
                                &t!("config_editor.final_post_exposure_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_contrast"),
                                &mut fp.contrast,
                                0.5..=1.5,
                                0.01,
                                2,
                                &t!("config_editor.final_post_contrast_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_saturation"),
                                &mut fp.saturation,
                                0.0..=2.0,
                                0.01,
                                2,
                                &t!("config_editor.final_post_saturation_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_vibrance"),
                                &mut fp.vibrance,
                                -1.0..=1.0,
                                0.01,
                                2,
                                &t!("config_editor.final_post_vibrance_tip"),
                            );
                            ConfigEditor::list_tile_slider_tip(
                                ui,
                                t!("config_editor.final_post_highlight_rolloff"),
                                &mut fp.highlight_rolloff,
                                0.0..=1.0,
                                0.05,
                                2,
                                &t!("config_editor.final_post_highlight_rolloff_tip"),
                            );
                        },
                    );
                }
            }
            ConfigEditor::list_tile_combo(ui, t!("config_editor.aniso_level"), "aniso_level", &mut config.aniso_level, &[
                (AnisoLevel::Default, &t!("default")),
                (AnisoLevel::_2x, "2x"), (AnisoLevel::_4x, "4x"),
                (AnisoLevel::_8x, "8x"), (AnisoLevel::_16x, "16x"),
            ]);
            ConfigEditor::list_tile_slider_tip(ui, t!("config_editor.mipmap_bias"), &mut config.mipmap_bias, -2.0..=2.0, 0.1, 1, &t!("config_editor.mipmap_bias_tip"));
            ConfigEditor::list_tile_slider_tip(ui, t!("config_editor.mirror_res_scale"), &mut config.mirror_res_scale, 0.25..=2.0, 0.25, 2, &t!("config_editor.mirror_res_scale_tip"));
        },
    );

    // ── Shadows ───────────────────────────────────────────────────────────────
    if capabilities::has(Capability::UrpShadowPipeline) || capabilities::has(Capability::StoryShadowType) {
        collapsible_section(
            ui,
            "graphics_section_shadows",
            t!("config_editor.graphics_section_shadows"),
            false,
            |ui| {
                // Shadow controls only exist on clients that ship the Gallop RenderPipeline
                // stack (see capabilities::Capability::UrpShadowPipeline). Elsewhere they
                // would be controls that silently do nothing.
                if capabilities::has(Capability::UrpShadowPipeline) {
                    ConfigEditor::list_tile_combo_tip(ui, t!("config_editor.shadow_resolution"), "shadow_resolution", &mut config.shadow_resolution, &[
                        (ShadowResolution::Default, &t!("default")),
                        (ShadowResolution::_256, "256x"), (ShadowResolution::_512, "512x"),
                        (ShadowResolution::_1024, "1K"), (ShadowResolution::_2048, "2K"), (ShadowResolution::_4096, "4K"),
                    ], &t!("config_editor.shadow_resolution_tip"));

                    ConfigEditor::list_tile_combo_tip(ui, t!("config_editor.shadow_cascade_count"), "shadow_cascade_count", &mut config.shadow_cascade_count, &[
                        (ShadowCascadeCount::Default, &t!("default")),
                        (ShadowCascadeCount::_1, "1"),
                        (ShadowCascadeCount::_2, "2"),
                        (ShadowCascadeCount::_4, "4"),
                    ], &t!("config_editor.shadow_cascade_count_tip"));
                    ConfigEditor::list_tile_option_slider_tip(ui, &t!("config_editor.shadow_cascade_split"), &mut config.shadow_cascade_split, 0.05..=0.5, 0.01, 2, &t!("config_editor.shadow_cascade_split_tip"));
                    ConfigEditor::list_tile_switch_tip(ui, t!("config_editor.force_additional_light_shadows"), &mut config.force_additional_light_shadows, true, &t!("config_editor.force_additional_light_shadows_tip"));

                    let mut shadow_dist_opt = (config.shadow_distance > 0.0)
                        .then_some(config.shadow_distance.clamp(16.0, 200.0));
                    ConfigEditor::list_tile_option_slider_tip(
                        ui,
                        &t!("config_editor.shadow_distance"),
                        &mut shadow_dist_opt,
                        16.0..=200.0,
                        1.0,
                        0,
                        &t!("config_editor.shadow_distance_tip"),
                    );
                    config.shadow_distance = shadow_dist_opt.unwrap_or(0.0);
                    ConfigEditor::list_tile_switch_tip(ui, t!("config_editor.soft_shadows"), &mut config.soft_shadows, true, &t!("config_editor.soft_shadows_tip"));
                    ConfigEditor::list_tile_combo_tip(ui, t!("config_editor.soft_shadow_quality"), "soft_shadow_quality", &mut config.soft_shadow_quality, &[
                        (SoftShadowQuality::UsePipelineSettings, &t!("default")),
                        (SoftShadowQuality::Low, &t!("low")),
                        (SoftShadowQuality::Medium, &t!("medium")),
                        (SoftShadowQuality::High, &t!("high")),
                    ], &t!("config_editor.soft_shadow_quality_tip"));
                    // Bias values are finicky — 0.1 steps with one decimal (0.4, not 0.45).
                    ConfigEditor::list_tile_option_slider_tip(ui, &t!("config_editor.shadow_depth_bias"), &mut config.shadow_depth_bias, 0.0..=5.0, 0.1, 1, &t!("config_editor.shadow_depth_bias_tip"));
                    ConfigEditor::list_tile_option_slider_tip(ui, &t!("config_editor.shadow_normal_bias"), &mut config.shadow_normal_bias, 0.0..=10.0, 0.1, 1, &t!("config_editor.shadow_normal_bias_tip"));
                    ConfigEditor::list_tile_switch_tip(ui, t!("config_editor.force_chara_shadows"), &mut config.force_chara_shadows, true, &t!("config_editor.force_chara_shadows_tip"));
                }

                if capabilities::has(Capability::StoryShadowType) {
                    ConfigEditor::list_tile_combo_tip(ui, t!("config_editor.story_shadow_type"), "story_shadow_type", &mut config.story_shadow_type, &[
                        (ShadowType3d::Default, &t!("default")),
                        (ShadowType3d::None, "None"),
                        (ShadowType3d::CircleShadow, &t!("circle")),
                        (ShadowType3d::HardShadow, &t!("hard")),
                        (ShadowType3d::SoftShadow, &t!("soft")),
                    ], &t!("config_editor.story_shadow_type_tip"));
                }
            },
        );
    }

    // ── Display & Window ──────────────────────────────────────────────────────
    collapsible_section(
        ui,
        "graphics_section_display",
        t!("config_editor.graphics_section_display"),
        false,
        |ui| {
            #[cfg(target_os = "windows")]
            {
                use crate::windows::hachimi_impl::{FullScreenMode, ResolutionScaling};
                ConfigEditor::list_tile_combo(ui, t!("config_editor.vsync"), "vsync", &mut config.windows.vsync_count, &[
                    (-1, &t!("default")), (0, &t!("off")), (1, &t!("on")), (2, "1/2"), (3, "1/3"), (4, "1/4"),
                ]);
                ConfigEditor::list_tile_switch(ui, t!("config_editor.auto_full_screen"), &mut config.windows.auto_full_screen, true);
                ConfigEditor::list_tile_combo(ui, t!("config_editor.full_screen_mode"), "full_screen_mode", &mut config.windows.full_screen_mode, &[
                    (FullScreenMode::ExclusiveFullScreen, &t!("config_editor.full_screen_mode_exclusive")),
                    (FullScreenMode::FullScreenWindow,    &t!("config_editor.full_screen_mode_borderless")),
                ]);
                ConfigEditor::list_tile_switch(ui, t!("config_editor.block_minimize_in_full_screen"), &mut config.windows.block_minimize_in_full_screen, true);
                ConfigEditor::list_tile_combo(ui, t!("config_editor.resolution_scaling"), "resolution_scaling", &mut config.windows.resolution_scaling, &[
                    (ResolutionScaling::Default,         &t!("config_editor.resolution_scaling_default")),
                    (ResolutionScaling::ScaleToScreenSize, &t!("config_editor.resolution_scaling_ssize")),
                    (ResolutionScaling::ScaleToWindowSize, &t!("config_editor.resolution_scaling_wsize")),
                ]);
                ConfigEditor::list_tile_switch(ui, t!("config_editor.window_always_on_top"), &mut config.windows.window_always_on_top, true);

                if capabilities::has(Capability::FreeformWindow) {
                    ConfigEditor::list_tile_switch(ui, t!("config_editor.freeform_window"), &mut config.windows.freeform_window, true);
                    ConfigEditor::list_tile_switch(ui, t!("config_editor.freeform_ui_scale_auto"), &mut config.windows.freeform_ui_scale_auto, true);
                    if config.windows.freeform_ui_scale_auto {
                        ConfigEditor::list_tile_slider(ui, t!("config_editor.freeform_ui_scale_auto_ratio"),
                            &mut config.windows.freeform_ui_scale_auto_ratio, 0.25..=3.0, 0.05, 2);
                    }
                }

                ConfigEditor::list_tile_switch(ui, t!("config_editor.ui_loading_show_orientation_guide"),
                    &mut config.windows.ui_loading_show_orientation_guide, true);

                if !ConfigEditor::row_filtered(&t!("config_editor.full_screen_res")) {
                    let is_landscape = ui.ctx().input(|i| i.viewport_rect().width() > i.viewport_rect().height());
                    let label_text = if is_landscape {
                        format!("{} ({})", t!("config_editor.full_screen_res"), t!("config_editor.landscape"))
                    } else {
                        format!("{} ({})", t!("config_editor.full_screen_res"), t!("config_editor.portrait"))
                    };
                    ui.add(egui::Label::new(label_text).wrap());

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        let scale = crate::core::gui::utils::get_scale(ui.ctx());
                        let number_w = 48.0 * scale;

                        if is_landscape {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(number_w, 32.0), egui::Sense::hover());
                            let _ = ui.put(
                                rect,
                                MaterialNumberField::filled(&mut config.windows.full_screen_res.width)
                                    .range(0..=7680)
                                    .decimals(0),
                            );
                            ui.label("W px");
                            let (rect2, _) = ui.allocate_exact_size(egui::vec2(number_w, 32.0), egui::Sense::hover());
                            let _ = ui.put(
                                rect2,
                                MaterialNumberField::filled(&mut config.windows.full_screen_res.height)
                                    .range(0..=4320)
                                    .decimals(0),
                            );
                            ui.label("H px");
                        } else {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(number_w, 32.0), egui::Sense::hover());
                            let _ = ui.put(
                                rect,
                                MaterialNumberField::filled(&mut config.windows.full_screen_res.height)
                                    .range(0..=4320)
                                    .decimals(0),
                            );
                            ui.label("H px");
                            let (rect2, _) = ui.allocate_exact_size(egui::vec2(number_w, 32.0), egui::Sense::hover());
                            let _ = ui.put(
                                rect2,
                                MaterialNumberField::filled(&mut config.windows.full_screen_res.width)
                                    .range(0..=7680)
                                    .decimals(0),
                            );
                            ui.label("W px");
                        }
                    });
                    ConfigEditor::space(ui, 4.0);
                }
            }

            #[cfg(target_os = "android")]
            {
                ConfigEditor::list_tile_combo(ui, t!("config_editor.force_orientation_mode"), "force_orientation_mode", &mut config.android.force_orientation_mode, &[
                    (crate::il2cpp::types::ScreenOrientation_Unknown, t!("disabled").as_ref()),
                    (crate::il2cpp::types::ScreenOrientation_LandscapeLeft, t!("config_editor.landscape").as_ref()),
                    (crate::il2cpp::types::ScreenOrientation_Portrait, t!("config_editor.portrait").as_ref()),
                ]);
            }
        },
    );
}
