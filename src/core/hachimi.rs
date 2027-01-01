use arc_swap::ArcSwap;
use fnv::{FnvHashMap, FnvHashSet};
use once_cell::sync::OnceCell;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process,
    sync::{
        atomic::{self, AtomicBool, AtomicI32},
        Arc, Mutex,
    },
};
use textwrap::wrap_algorithms::Penalties;

use crate::{
    core::{plugin_api::Plugin, updater},
    gui_impl, hachimi_impl,
    il2cpp::{
        self,
        hook::umamusume::CySpringController::SpringUpdateMode,
        sql::{CharacterData, LiveData},
    },
};

use super::{
    game::{Game, Region},
    ipc, plurals, template, template_filters, tl_repo, utils, Error, Interceptor,
};

pub const REPO_PATH: &str = "Tenshou170/MateChimi";
pub const GITHUB_API: &str = "https://api.github.com/repos";
pub const WEBSITE_URL: &str = "https://hachimi.noccu.art";
/// Deeplink into HachiDroid, the primary supported patcher app.
pub const HACHIDROID_UPDATER_DEEPLINK: &str = "hachidroid://update-hachimi";
/// Fallback deeplink for devices still running UmaPatcher-Edge.
pub const UMAPATCHER_UPDATER_DEEPLINK: &str = "umapatcher-edge://update-hachimi";

pub static CONFIG_LOAD_ERROR: AtomicBool = AtomicBool::new(false);

fn default_config_field_order() -> Vec<String> {
    let value = serde_json::to_value(&Config::default())
        .expect("default Config must serialize to JSON");
    let obj = value
        .as_object()
        .expect("default Config JSON must be an object");
    obj.keys().cloned().collect()
}

/// Returns the canonical default value for every top-level key in Config.
/// Used by sanitize_config_raw to fill in missing keys so they are always
/// present in the written file and serde `default = "..."` is never used as
/// the source of truth for fields that the user may have explicitly changed.
fn default_config_values() -> serde_json::Map<String, serde_json::Value> {
    serde_json::to_value(&Config::default())
        .expect("default Config must serialize to JSON")
        .as_object()
        .expect("default Config JSON must be an object")
        .clone()
}

#[cfg(test)]
fn caption_config_fields() -> Vec<String> {
    let value = serde_json::to_value(&CaptionConfig::default())
        .expect("default CaptionConfig must serialize to JSON");
    let obj = value
        .as_object()
        .expect("default CaptionConfig JSON must be an object");
    obj.keys().cloned().collect()
}

fn config_legacy_alias_map() -> FnvHashMap<&'static str, &'static str> {
    FnvHashMap::from_iter([("caption_log_enable", "caption_show_log_enable")])
}
pub struct Hachimi {
    // Hooking stuff
    pub interceptor: Interceptor,
    pub hooking_finished: AtomicBool,
    pub plugins: Mutex<Vec<Plugin>>,
    pub plugin_init_callbacks: Mutex<Vec<(usize, usize)>>,
    #[cfg(target_os = "windows")]
    pub present_callbacks: Mutex<Vec<(usize, usize)>>,

    // Localized data
    pub localized_data: ArcSwap<LocalizedData>,
    pub tl_updater: Arc<tl_repo::Updater>,

    // Translation repo registry
    pub tl_repo_manager: Mutex<tl_repo::RepoList>,

    // Character data
    pub chara_data: ArcSwap<CharacterData>,
    pub live_data: ArcSwap<LiveData>,

    // Shared properties
    pub game: Game,
    pub config: ArcSwap<Config>,
    pub template_parser: template::Parser,

    /// -1 = default
    pub target_fps: AtomicI32,

    /// Windows only: FPS cap when window loses focus. -1 = disabled.
    #[cfg(target_os = "windows")]
    pub target_fps_unfocused: AtomicI32,

    #[cfg(target_os = "windows")]
    pub vsync_count: AtomicI32,

    #[cfg(target_os = "windows")]
    pub window_always_on_top: AtomicBool,

    #[cfg(target_os = "windows")]
    pub discord_rpc: AtomicBool,

    pub updater: Arc<updater::Updater>,
}

static INSTANCE: OnceCell<Arc<Hachimi>> = OnceCell::new();

impl Hachimi {
    pub fn init() -> bool {
        if INSTANCE.get().is_some() {
            warn!("Hachimi should be initialized only once");
            return true;
        }

        let instance = match Self::new() {
            Ok(v) => v,
            Err(e) => {
                super::log::init(false, false); // early init to log error
                error!("Init failed: {}", e);
                return false;
            }
        };

        let config = instance.config.load();
        if config.disable_gui_once {
            let mut config = config.as_ref().clone();
            config.disable_gui_once = false;
            _ = instance.save_config(&config);

            config.disable_gui = true;
            instance.config.store(Arc::new(config));
        }

        super::log::init(config.debug_mode, config.enable_file_logging);

        info!("Hachimi {}", env!("HACHIMI_DISPLAY_VERSION"));
        info!("Game region: {}", instance.game.region);
        instance.load_localized_data();

        INSTANCE.set(Arc::new(instance)).is_ok()
    }

    pub fn instance() -> Arc<Hachimi> {
        INSTANCE
            .get()
            .unwrap_or_else(|| {
                error!("FATAL: Attempted to get Hachimi instance before initialization");
                process::exit(1);
            })
            .clone()
    }

    pub fn is_initialized() -> bool {
        INSTANCE.get().is_some()
    }

    fn new() -> Result<Hachimi, Error> {
        let game = Game::init();
        let config_path = game.data_dir.join("config.json");
        Self::sanitize_config(&config_path);
        let config = Self::load_config(&game.data_dir, &game.region)?;

        config.language.set_locale();

        Ok(Hachimi {
            interceptor: Interceptor::default(),
            hooking_finished: AtomicBool::new(false),
            plugins: Mutex::default(),
            plugin_init_callbacks: Mutex::default(),
            #[cfg(target_os = "windows")]
            present_callbacks: Mutex::default(),

            // Don't load localized data initially since it might fail, logging the error is not possible here
            localized_data: ArcSwap::default(),
            tl_updater: Arc::default(),
            tl_repo_manager: Mutex::new(tl_repo::RepoList::default()),

            // Same with these
            chara_data: ArcSwap::default(),
            live_data: ArcSwap::default(),

            game,
            template_parser: template::Parser::new(&template_filters::LIST),

            target_fps: AtomicI32::new(config.target_fps.map(|v| v.clamp(30, 240)).unwrap_or(-1)),

            #[cfg(target_os = "windows")]
            target_fps_unfocused: AtomicI32::new(config.windows.target_fps_unfocused.map(|v| v.clamp(1, 240)).unwrap_or(-1)),

            #[cfg(target_os = "windows")]
            vsync_count: AtomicI32::new(config.windows.vsync_count),

            #[cfg(target_os = "windows")]
            window_always_on_top: AtomicBool::new(config.windows.window_always_on_top),

            #[cfg(target_os = "windows")]
            discord_rpc: AtomicBool::new(config.windows.discord_rpc),

            updater: Arc::default(),

            config: ArcSwap::new(Arc::new(config)),
        })
    }

    // region param is unused?
    fn finalize_loaded_config(config: &mut Config) {
        config.ui_theme_json = None;
        if config.ui_theme_seed == egui::Color32::from_rgb(100, 150, 240) {
            config.ui_theme_seed = Config::default_ui_theme_seed();
        }
        config.render_scale = if config.render_scale.is_finite() {
            config.render_scale.clamp(0.1, 4.0)
        } else {
            1.0
        };
    }

    fn load_config(data_dir: &Path, _region: &Region) -> Result<Config, Error> {
        let config_path = data_dir.join("config.json");
        if fs::metadata(&config_path).is_ok() {
            let json = fs::read_to_string(&config_path)?;
            match serde_json::from_str::<Config>(&json) {
                Ok(mut config) => {
                    Self::finalize_loaded_config(&mut config);
                    Ok(config)
                }
                Err(e) => {
                    error!("Failed to parse config: {}", e);

                    let original_text = json.clone();
                    if Self::sanitize_config_raw(&original_text, &config_path).is_ok() {
                        let sanitized_json = fs::read_to_string(&config_path)?;
                        if let Ok(mut config) = serde_json::from_str::<Config>(&sanitized_json) {
                            Self::finalize_loaded_config(&mut config);
                            return Ok(config);
                        }
                    }

                    // Preserve only genuinely malformed input as a corrupt backup.
                    // If the file is syntactically valid JSON, we should prefer repairing it
                    // in-place rather than masking it as corruption.
                    let is_syntactically_valid = serde_json::from_str::<serde_json::Value>(&original_text).is_ok();
                    if !is_syntactically_valid {
                        CONFIG_LOAD_ERROR.store(true, std::sync::atomic::Ordering::Release);

                        let backup_path = {
                            use std::time::{SystemTime, UNIX_EPOCH};
                            let now = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            config_path.with_extension(format!("corrupt.{}.json", now))
                        };
                        if let Err(e2) = fs::write(&backup_path, &original_text) {
                            error!("Failed to write corrupted config to {:?}: {}", backup_path, e2);
                        } else {
                            info!("Moved corrupted config to {:?}", backup_path);
                        }
                        let _ = fs::remove_file(&config_path);
                    }

                    Ok(Config::default())
                }
            }
        } else {
            Ok(Config::default())
        }
    }

    fn sanitize_config_raw(raw: &str, config_path: &Path) -> Result<(), Error> {
        let value: serde_json::Value = serde_json::from_str(raw)?;
        let obj = match value.as_object() {
            Some(o) => o,
            None => return Ok(()),
        };

        let canonical_fields = default_config_field_order();
        let canonical_set: FnvHashSet<&str> = canonical_fields.iter().map(String::as_str).collect();
        let canonical_defaults = default_config_values();

        let mut new_obj = serde_json::Map::new();

        #[cfg(target_os = "windows")]
        let platform_obj = obj.get("windows").and_then(serde_json::Value::as_object);
        #[cfg(target_os = "android")]
        let platform_obj = obj.get("android").and_then(serde_json::Value::as_object);

        for key in canonical_fields.iter() {
            if key == "ui_theme_json" {
                continue;
            }

            let value = if key == "config_schema_version" {
                Some(serde_json::Value::Number(2.into()))
            } else {
                // Prefer the user's saved value, falling back to the legacy
                // nested platform object, then to the canonical default.
                // Writing the default explicitly prevents serde's
                // `default = "fn"` from silently overriding a key the user
                // explicitly set to a non-default value in a prior session.
                obj.get(key).cloned()
                    .or_else(|| platform_obj.and_then(|nested| nested.get(key).cloned()))
                    .or_else(|| canonical_defaults.get(key).cloned())
            };

            if let Some(value) = value {
                new_obj.insert(key.clone(), value);
            }
        }

        let legacy_aliases = config_legacy_alias_map();
        for (legacy_key, canonical_key) in legacy_aliases {
            if new_obj.contains_key(canonical_key) || !canonical_set.contains(canonical_key) {
                continue;
            }

            let value = obj.get(legacy_key).cloned().or_else(|| {
                platform_obj.and_then(|nested| nested.get(legacy_key).cloned())
            });

            if let Some(value) = value {
                new_obj.insert(canonical_key.to_string(), value);
            }
        }

        // Migrate legacy ui_translucent_windows (bool) → ui_translucency_mode (enum string).
        // Only runs when the old key exists and the new key hasn't been set yet.
        if !new_obj.contains_key("ui_translucency_mode") {
            let legacy_bool = obj.get("ui_translucent_windows")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if legacy_bool {
                new_obj.insert(
                    "ui_translucency_mode".to_string(),
                    serde_json::Value::String("Full".to_string()),
                );
            }
        }

        let new_value = serde_json::Value::Object(new_obj);
        utils::write_json_file(&new_value, config_path)
    }

    /// Retain only the current canonical config schema, transform known legacy aliases,
    /// flatten supported platform-specific sections into the top-level config, and drop deprecated
    /// or fork-specific keys that do not belong to the shared config shape.
    fn sanitize_config(config_path: &Path) {
        // 1. File must exist
        if !config_path.exists() {
            return;
        }

        // 2. Read raw JSON
        let raw = match fs::read_to_string(config_path) {
            Ok(s) => s,
            Err(e) => {
                error!("sanitize_config: failed to read {:?}: {}", config_path, e);
                return;
            }
        };

        if let Err(e) = Self::sanitize_config_raw(&raw, config_path) {
            error!("sanitize_config: failed to sanitize {:?}: {}", config_path, e);
        }
    }

    pub fn reload_config(&self) {
        let new_config = match Self::load_config(&self.game.data_dir, &self.game.region) {
            Ok(v) => v,
            Err(e) => {
                error!("Failed to reload config: {}", e);
                return;
            }
        };

        new_config.language.set_locale();

        // Keep atomic mirror fields in sync with the freshly loaded config.
        #[cfg(target_os = "windows")]
        {
            self.target_fps.store(
                new_config.target_fps.map(|v| v.clamp(30, 240)).unwrap_or(-1),
                std::sync::atomic::Ordering::Relaxed,
            );
            self.target_fps_unfocused.store(
                new_config.windows.target_fps_unfocused.map(|v| v.clamp(1, 240)).unwrap_or(-1),
                std::sync::atomic::Ordering::Relaxed,
            );
            self.window_always_on_top.store(
                new_config.windows.window_always_on_top,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.discord_rpc.store(
                new_config.windows.discord_rpc,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.vsync_count.store(
                new_config.windows.vsync_count,
                std::sync::atomic::Ordering::Relaxed,
            );
        }

        #[cfg(target_os = "android")]
        crate::android::hachimi_impl::set_keep_screen_on(new_config.android.keep_screen_on);

        self.config.store(Arc::new(new_config));
        crate::core::captions::Captions::reposition_scheduled();
    }

    pub fn save_config(&self, config: &Config) -> Result<(), Error> {
        fs::create_dir_all(&self.game.data_dir)?;
        let config_path = self.get_data_path("config.json");
        utils::write_json_file(config, &config_path)?;

        Ok(())
    }

    pub fn save_and_reload_config(&self, config: Config) -> Result<(), Error> {
        let old_tl_repo_id = self.config.load().selected_tl_repo_id;
        self.save_config(&config)?;

        config.language.set_locale();

        // Sync the derived atomic mirror fields so runtime code (e.g.
        // re_apply_topmost after an orientation change) always reads the
        // latest values without needing to lock the ArcSwap<Config>.
        #[cfg(target_os = "windows")]
        {
            self.target_fps.store(
                config.target_fps.map(|v| v.clamp(30, 240)).unwrap_or(-1),
                std::sync::atomic::Ordering::Relaxed,
            );
            self.target_fps_unfocused.store(
                config.windows.target_fps_unfocused.map(|v| v.clamp(1, 240)).unwrap_or(-1),
                std::sync::atomic::Ordering::Relaxed,
            );
            self.window_always_on_top.store(
                config.windows.window_always_on_top,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.discord_rpc.store(
                config.windows.discord_rpc,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.vsync_count.store(
                config.windows.vsync_count,
                std::sync::atomic::Ordering::Relaxed,
            );
        }

        #[cfg(target_os = "android")]
        crate::android::hachimi_impl::set_keep_screen_on(config.android.keep_screen_on);

        self.config.store(Arc::new(config));

        // Switching the active TL repo needs a fresh localized data load so the
        // runtime picks up the new repo's files.
        if self.config.load().selected_tl_repo_id != old_tl_repo_id {
            self.load_localized_data();
            crate::core::gui::request_notification(crate::core::gui::NotificationRequest::TLRepoChanged);
        }

        crate::core::captions::Captions::reposition_scheduled();
        Ok(())
    }

    /// Resolves the data dir for a registered repo. Repo id 1 uses the canonical
    /// `localized_data` dir. If `localized_data_1` exists from a previous install,
    /// it is migrated to `localized_data`.
    pub fn get_repo_dir(&self, id: u32) -> PathBuf {
        if id == 1 {
            let canonical = self.game.data_dir.join("localized_data");
            let bugged = self.game.data_dir.join("localized_data_1");
            if !canonical.exists() && bugged.is_dir() {
                info!("Migrating 'localized_data_1' folder to canonical 'localized_data'");
                if let Err(e) = fs::rename(&bugged, &canonical) {
                    warn!("Failed to rename 'localized_data_1' to 'localized_data': {e}");
                    return bugged;
                }
            }
            return canonical;
        }
        self.game.data_dir.join(format!("localized_data_{id}"))
    }

    /// The dir of the currently-selected repo, if one is registered.
    pub fn get_active_tl_dir(&self) -> Option<PathBuf> {
        let id = self.config.load().selected_tl_repo_id?;
        Some(self.get_repo_dir(id))
    }

    /// Ensures the repo registry (.tl_repos) is loaded and `selected_tl_repo_id`
    /// is consistent with `translation_repo_index`. Migrates legacy installs
    /// (a pre-existing `localized_data` folder becomes repo id 1).
    pub fn ensure_tl_repo_registry(&self) -> Result<(), Error> {
        let repos_path = self.get_data_path(".tl_repos");
        let old_data_dir = self.game.data_dir.join("localized_data");
        let bugged_data_dir = self.game.data_dir.join("localized_data_1");

        if !old_data_dir.exists() && bugged_data_dir.is_dir() {
            info!("Migrating 'localized_data_1' folder to canonical 'localized_data'");
            if let Err(e) = fs::rename(&bugged_data_dir, &old_data_dir) {
                warn!("Failed to rename 'localized_data_1' to 'localized_data': {e}");
            }
        }
        let canonical_cache = self.get_data_path(".tl_repo_cache");
        let bugged_cache = self.get_data_path(".tl_repo_cache_1");

        if !canonical_cache.exists() && bugged_cache.exists() {
            info!("Migrating '.tl_repo_cache_1' to canonical '.tl_repo_cache'");
            if let Err(e) = fs::rename(&bugged_cache, &canonical_cache) {
                warn!("Failed to rename '.tl_repo_cache_1' to '.tl_repo_cache': {e}");
            }
        }

        // Everything is decided under the manager lock, but save_and_reload_config
        // must never be called while holding it: it re-enters load_localized_data
        // -> ensure_tl_repo_registry, and std::sync::Mutex is not reentrant.
        let mut resolve_to: Option<u32> = None;
        let mut manager_dirty = false;
        {
            let mut manager = self.tl_repo_manager.lock().unwrap();

            if !repos_path.exists() && old_data_dir.is_dir() {
                info!("Found legacy 'localized_data' folder and no .tl_repos; migrating...");
                let config = self.config.load();
                if let Some(index) = &config.translation_repo_index {
                    let id = manager.add(index.clone());
                    manager.save(&repos_path)?;
                    resolve_to = Some(id);
                } else {
                    manager.save(&repos_path)?;
                }
            }

            *manager = if repos_path.exists() {
                tl_repo::RepoList::load(&repos_path).unwrap_or_else(|e| {
                    warn!("Failed to load .tl_repos ({e}); starting fresh");
                    tl_repo::RepoList::default()
                })
            } else {
                tl_repo::RepoList::default()
            };

            let config = self.config.load();
            let index = config.translation_repo_index.clone();
            let current_id = config.selected_tl_repo_id;

            match current_id {
                Some(id) => {
                    if manager.find_by_id(id) != index.as_deref() {
                        warn!("TL repo ID {id} does not match index {index:?}; re-resolving");

                        let mut cleared = (**config).clone();
                        cleared.selected_tl_repo_id = None;
                        self.save_config(&cleared)?;
                        self.config.store(Arc::new(cleared));

                        match index {
                            Some(idx) => {
                                resolve_to = Some(match manager.find_by_index(&idx) {
                                    Some(existing) => existing,
                                    None => {
                                        let nid = manager.add(idx);
                                        manager_dirty = true;
                                        nid
                                    }
                                });
                            }
                            None => {
                                // Registered repo with no index URL anymore; if its
                                // data folder is gone, drop the stale data until
                                // the next update restores it.
                                let data_dir = self.get_repo_dir(id);
                                if !data_dir.is_dir() {
                                    warn!(
                                        "TL repo data folder '{}' is missing, clearing localized data until next update...",
                                        data_dir.display()
                                    );
                                    self.localized_data
                                        .store(Arc::new(LocalizedData::default()));
                                    crate::core::gui::request_notification(
                                        crate::core::gui::NotificationRequest::TLFolderMissing,
                                    );
                                }
                            }
                        }
                    }
                }
                None => {
                    if let Some(idx) = index {
                        resolve_to = Some(match manager.find_by_index(&idx) {
                            Some(existing) => existing,
                            None => {
                                let nid = manager.add(idx);
                                manager_dirty = true;
                                nid
                            }
                        });
                    }
                }
            }

            if manager_dirty {
                manager.save(&repos_path)?;
            }
        }

        if let Some(id) = resolve_to {
            let config = self.config.load();
            let mut new_config = (**config).clone();
            new_config.selected_tl_repo_id = Some(id);
            self.save_and_reload_config(new_config)?;
        }

        Ok(())
    }

    pub fn load_localized_data(&self) {
        // Both download kinds wipe files on disk mid-run and start by clearing
        // the in-memory data; loading now would return an empty dataset and
        // make "Reload localized data" look broken until the download ends.
        if self.tl_updater.progress().is_some()
            || self.tl_updater.mod_progress().is_some()
            || self.tl_updater.is_downloading()
        {
            warn!("Update in progress, not loading localized data");
            return;
        }

        if let Err(e) = self.ensure_tl_repo_registry() {
            error!("Failed to ensure translation repo registry: {}", e);
            return;
        }

        let config = self.config.load();
        let ld_path = self.get_active_tl_dir().or_else(|| {
            config
                .localized_data_dir
                .as_ref()
                .map(|p| self.game.data_dir.join(p))
        });
        let new_data = match LocalizedData::new(&config, ld_path) {
            Ok(v) => v,
            Err(e) => {
                error!("Failed to load localized data: {}", e);
                return;
            }
        };
        self.localized_data.store(Arc::new(new_data));
    }

    pub fn init_character_data(&self) {
        if self.chara_data.load().chara_ids.is_empty() {
            std::thread::Builder::new()
                .name("chara_data_loader".into())
                .spawn(|| {
                    let thread = crate::il2cpp::symbols::attach_current_thread();
                    let data = CharacterData::load_from_db();
                    Hachimi::instance().chara_data.store(Arc::new(data));
                    info!("Character database loaded successfully.");
                    if let Some(t) = thread {
                        crate::il2cpp::symbols::detach_current_thread(t);
                    }
                })
                .ok();
        }
    }

    pub fn init_live_data(&self) {
        if self.live_data.load().live_ids.is_empty() {
            std::thread::Builder::new()
                .name("live_data_loader".into())
                .spawn(|| {
                    let thread = crate::il2cpp::symbols::attach_current_thread();
                    let data = LiveData::load_from_db();
                    Hachimi::instance().live_data.store(Arc::new(data));
                    info!("Live database loaded successfully.");
                    if let Some(t) = thread {
                        crate::il2cpp::symbols::detach_current_thread(t);
                    }
                })
                .ok();
        }
    }

    pub fn on_dlopen(&self, filename: &str, handle: usize) -> bool {
        let filename_lower = filename.to_lowercase();
        #[cfg(target_os = "windows")]
        if filename_lower.contains("libnative.dll") {
            crate::il2cpp::sql::hook_sqlite(&self.interceptor, handle);
        }
        #[cfg(target_os = "android")]
        if filename_lower.contains("libnative.so") {
            crate::il2cpp::sql::hook_sqlite(&self.interceptor, handle);
        }

        if hachimi_impl::is_criware_lib(filename) {
            self.on_hooking_finished();
            return true;
        }

        // Prevent double initialization
        if self.hooking_finished.load(atomic::Ordering::Relaxed) {
            return false;
        }

        if hachimi_impl::is_il2cpp_lib(filename) {
            info!("Got il2cpp handle");
            il2cpp::symbols::set_handle(handle);
            // Hooking must NOT start here. At dlopen time il2cpp_init has not run yet
            // and no assemblies are loaded, so il2cpp_domain_get()/class lookups fault
            // inside the runtime (SEGV in libil2cpp/GameAssembly). This is what the
            // previous region-gated early init did on Global Android builds, where
            // GameAssembly loads before cri_ware_unity. Hooking is finished from
            // on_dlopen of the criware library instead, after the runtime is up.
            false
        } else {
            false
        }
    }

    pub fn on_hooking_finished(&self) {
        // Ensure only one thread performs the one-time initialization. If another
        // thread already set the flag, return early.
        if self.hooking_finished.compare_exchange(false, true, atomic::Ordering::AcqRel, atomic::Ordering::Relaxed).is_err() {
            return;
        }

        info!("GameAssembly finished loading");
        il2cpp::symbols::init();
        il2cpp::hook::init();

        // One line instead of dozens of scattered warnings: what this client's
        // assemblies do not provide, and therefore which features are hidden.
        info!("Client capabilities unavailable: [{}]", crate::core::capabilities::unavailable_list());
        crate::il2cpp::hook::umamusume::GameSystem::on_game_initialized();

        let config = self.config.load();
        if !config.disable_gui {
            gui_impl::init();
        }

        if config.enable_ipc {
            ipc::start_http(config.ipc_listen_all);
        }

        hachimi_impl::on_hooking_finished(self);

        Hachimi::instance().start_bg_update_thread();
        Hachimi::instance().run_auto_update_check();

        if let Ok(plugins_guard) = self.plugins.lock() {
            for plugin in plugins_guard.iter() {
                info!("Initializing plugin: {}", plugin.name);
                let res = plugin.init();
                if !res.is_ok() {
                    info!("Plugin init failed");
                }
            }
        }
    }

    pub fn get_data_path<P: AsRef<Path>>(&self, rel_path: P) -> PathBuf {
        self.game.data_dir.join(rel_path)
    }

    pub fn get_localized_data_dirs(&self) -> Vec<String> {
        let mut dirs = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.game.data_dir) {
            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_dir() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.starts_with("localized_data") {
                            dirs.push(name);
                        }
                    }
                }
            }
        }
        if !dirs.contains(&"localized_data".to_string()) {
            dirs.push("localized_data".to_string());
        }
        dirs.sort();
        dirs
    }

    pub fn run_auto_update_check(&self) {
        if !self.config.load().disable_auto_update_check {
            std::thread::Builder::new()
                .name("deferred_update_check".into())
                .spawn(|| {
                    let hachimi = Hachimi::instance();
                    // Wait for the GUI to initialize so update dialogs/notifications aren't dropped
                    // on slower Android/Vulkan startups.
                    if !hachimi.config.load().disable_gui {
                        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                        while crate::core::Gui::instance().is_none() {
                            if std::time::Instant::now() >= deadline {
                                warn!("Auto update check skipped: GUI did not initialize in time");
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                    }

                    std::thread::sleep(std::time::Duration::from_secs(2));
                    if hachimi.config.load().disable_auto_update_check {
                        return;
                    }
                    // Check for hachimi updates first, then translations
                    // Don't auto check for tl updates if a newer mod version is available
                    hachimi.updater.clone().check_for_updates(true, |new_update| {
                        let hachimi = Hachimi::instance();
                        let config = hachimi.config.load();
                        if !new_update && !config.translator_mode {
                            hachimi.tl_updater.clone().check_for_updates_transient();
                        }
                    });
                })
                .ok();
        }
    }

    pub fn start_bg_update_thread(self: Arc<Self>) {
        std::thread::Builder::new()
            .name("bg_update_thread".into())
            .spawn(move || {
                let mut elapsed: u64 = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(5));

                    let config = self.config.load();
                    if config.bg_update_mode == BgUpdateMode::Disabled
                        || config.bg_update_interval_sec == 0
                        || config.translator_mode
                    {
                        elapsed = 0;
                        continue;
                    }

                    if self.tl_updater.has_pending_update()
                        || self.tl_updater.has_pending_mod_update()
                        || self.tl_updater.is_downloading()
                    {
                        elapsed = 0;
                        continue;
                    }

                    elapsed += 5;

                    if elapsed >= config.bg_update_interval_sec {
                        elapsed = 0;
                        let silent = config.bg_update_mode == BgUpdateMode::Silent;
                        info!(
                            "Running background translation update check (Silent: {})...",
                            silent
                        );
                        self.tl_updater.clone().check_for_updates(false, silent);
                    }
                }
            })
            .expect("Failed to spawn background update thread");
    }
}

fn default_serde_instance<'a, T: Deserialize<'a>>() -> Option<T> {
    let empty_data = std::iter::empty::<((), ())>();
    let empty_deserializer =
        serde::de::value::MapDeserializer::<_, serde::de::value::Error>::new(empty_data);
    T::deserialize(empty_deserializer).ok()
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum BgUpdateMode {
    Disabled,
    Periodic,
    Silent,
}
impl Default for BgUpdateMode {
    fn default() -> Self {
        Self::Disabled
    }
}

/// Light or Dark overlay theme.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum UiThemeMode {
    Dark,
    Light,
}
impl Default for UiThemeMode {
    fn default() -> Self {
        Self::Dark
    }
}

/// MD3 contrast level.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum UiContrastLevel {
    Normal,
    Medium,
    High,
}
impl Default for UiContrastLevel {
    fn default() -> Self {
        Self::Normal
    }
}

/// How the color scheme is derived.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum UiColorSchemeMode {
    /// Full MD3 tonal palette generated from ui_theme_seed (default).
    Auto,
    /// Use ui_manual_colors overrides for individual MD3 roles.
    Manual,
}
impl Default for UiColorSchemeMode {
    fn default() -> Self {
        Self::Auto
    }
}

/// Controls which surfaces receive the background-transparency effect.
///
/// - `None`    — all windows are fully opaque (default).
/// - `Overlay` — only floating overlay cards (splash card, update-progress card,
///               live seekbar, dropdown lists) become translucent.  Modal windows
///               (Config Editor, Theme Editor, etc.) remain opaque.
/// - `Full`    — every surface (overlays + modal windows) becomes translucent.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum UiTranslucencyMode {
    None,
    Overlay,
    Full,
}
impl Default for UiTranslucencyMode {
    fn default() -> Self {
        Self::None
    }
}

/// Controls which UI elements are affected by the corner radius setting.
///
/// - `All`     — all elements (windows, cards, and buttons) follow corner radius.
/// - `Cards`   — windows and floating cards follow corner radius; buttons remain pill-shaped.
/// - `Windows` — only modal windows and dialogs follow corner radius.
#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiRoundingMode {
    All,
    Cards,
    Windows,
}
impl Default for UiRoundingMode {
    fn default() -> Self {
        Self::All
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct RaceDirectorWindowState {
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
    #[serde(default)]
    pub size: Option<[f32; 2]>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct RaceDirectorConfig {
    pub enabled: bool,
    pub show_tower: bool,
    pub show_followed: bool,
    pub show_winprob: bool,
    // Off by default, unlike the other panels - this shows the actual precomputed
    // result outright (see race_director::predicted_rows), not a paced probability.
    // Opt-in since that's a genuine spoiler.
    pub show_predicted: bool,
    pub opacity: f32,
    pub window_tower: RaceDirectorWindowState,
    pub window_followed: RaceDirectorWindowState,
    pub window_winprob: RaceDirectorWindowState,
    pub window_predicted: RaceDirectorWindowState,
}

impl Default for RaceDirectorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_tower: true,
            show_followed: true,
            show_winprob: true,
            show_predicted: false,
            opacity: 0.85,
            window_tower: RaceDirectorWindowState::default(),
            window_followed: RaceDirectorWindowState::default(),
            window_winprob: RaceDirectorWindowState::default(),
            window_predicted: RaceDirectorWindowState::default(),
        }
    }
}

#[derive(Deserialize, Serialize, Clone)]
pub struct CaptionConfig {
    #[serde(default)]
    pub caption_enable: bool,
    #[serde(default, alias = "caption_log_enable")]
    pub caption_show_log_enable: bool,
    #[serde(default)]
    pub caption_format_log_enable: bool,
    #[serde(default)]
    pub caption_fallback_enable: bool,
    #[serde(default = "CaptionConfig::default_lines_char_count")]
    pub caption_lines_char_count: i32,
    #[serde(default = "CaptionConfig::default_font_size")]
    pub caption_font_size: i32,
    #[serde(default = "CaptionConfig::default_color")]
    pub caption_color: String,
    #[serde(default = "CaptionConfig::default_outline_size")]
    pub caption_outline_size: String,
    #[serde(default = "CaptionConfig::default_outline_color")]
    pub caption_outline_color: String,
    #[serde(default = "CaptionConfig::default_bg_alpha")]
    pub caption_bg_alpha: f32,
    #[serde(default = "CaptionConfig::default_pos_x")]
    pub caption_pos_x: f32,
    #[serde(default = "CaptionConfig::default_pos_y")]
    pub caption_pos_y: f32,
}

impl Default for CaptionConfig {
    fn default() -> Self {
        Self {
            caption_enable: false,
            caption_show_log_enable: false,
            caption_format_log_enable: false,
            caption_fallback_enable: false,
            caption_lines_char_count: CaptionConfig::default_lines_char_count(),
            caption_font_size: 50,
            caption_color: "White".to_owned(),
            caption_outline_size: "L".to_owned(),
            caption_outline_color: "Brown".to_owned(),
            caption_bg_alpha: 0.0,
            caption_pos_x: 0.0,
            caption_pos_y: -3.0,
        }
    }
}

impl CaptionConfig {
    fn default_font_size() -> i32 {
        50
    }
    fn default_lines_char_count() -> i32 {
        26
    }
    fn default_color() -> String {
        "White".to_owned()
    }
    fn default_outline_size() -> String {
        "L".to_owned()
    }
    fn default_outline_color() -> String {
        "Brown".to_owned()
    }
    fn default_bg_alpha() -> f32 {
        0.0
    }
    fn default_pos_x() -> f32 {
        0.0
    }
    fn default_pos_y() -> f32 {
        -3.0
    }
}

#[derive(Deserialize, Serialize, Copy, Clone, Default, Eq, PartialEq, Hash)]
pub enum SmaaQuality {
    #[default] Off,
    Fxaa,
    Low,
    Medium,
    High,
    Ultra,
}

#[derive(Copy, Clone, Default, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub enum FinalPostPreset {
    #[default]
    Off,
    GameColors,
    EnhancedColors,
    Custom,
}

#[derive(Copy, Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct FinalPostConfig {
    pub preset: FinalPostPreset,
    pub enabled: bool,
    pub cas_sharpness: f32,
    pub deband_strength: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub highlight_rolloff: f32,
}

impl Default for FinalPostConfig {
    fn default() -> Self {
        Self {
            preset: FinalPostPreset::Off,
            enabled: false,
            cas_sharpness: 0.35,
            deband_strength: 1.0,
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            vibrance: 0.0,
            highlight_rolloff: 0.0,
        }
    }
}

impl FinalPostConfig {
    #[inline]
    pub fn effective_preset(&self) -> FinalPostPreset {
        if self.preset == FinalPostPreset::Off && self.enabled {
            FinalPostPreset::Custom
        } else {
            self.preset
        }
    }

    #[inline]
    fn effective_params(&self) -> (f32, f32, f32, f32, f32, f32, f32) {
        match self.effective_preset() {
            FinalPostPreset::Off => (0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0),
            FinalPostPreset::GameColors => (0.35, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0),
            FinalPostPreset::EnhancedColors => (0.25, 1.0, 0.0, 1.08, 1.0, 0.20, 0.25),
            FinalPostPreset::Custom => (
                self.cas_sharpness,
                self.deband_strength,
                self.exposure,
                self.contrast,
                self.saturation,
                self.vibrance,
                self.highlight_rolloff,
            ),
        }
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        if self.effective_preset() == FinalPostPreset::Off {
            return false;
        }
        let (cas, deband, exposure, contrast, saturation, vibrance, rolloff) =
            self.effective_params();
        cas > 0.001
            || deband > 0.001
            || exposure.abs() > 0.001
            || (contrast - 1.0).abs() > 0.001
            || (saturation - 1.0).abs() > 0.001
            || vibrance.abs() > 0.001
            || rolloff > 0.001
    }

    #[inline]
    pub fn params0(&self) -> [f32; 4] {
        let (cas, deband, exposure, contrast, _, _, _) = self.effective_params();
        [
            cas.clamp(0.0, 1.0),
            deband.clamp(0.0, 2.0),
            exposure.clamp(-1.0, 1.0),
            contrast.clamp(0.5, 1.5),
        ]
    }

    #[inline]
    pub fn params1(&self) -> [f32; 4] {
        let (_, _, _, _, saturation, vibrance, rolloff) = self.effective_params();
        [
            saturation.clamp(0.0, 2.0),
            vibrance.clamp(-1.0, 1.0),
            rolloff.clamp(0.0, 1.0),
            0.0,
        ]
    }
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Config {
    // Schema
    #[serde(default = "Config::default_config_schema_version")]
    pub config_schema_version: u32,

    // General
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub disable_gui: bool,
    #[serde(default)]
    pub disable_gui_once: bool,
    #[serde(default = "Config::default_gui_scale")]
    pub gui_scale: f32,
    #[serde(default)]
    pub custom_title_name: Option<String>,
    pub localized_data_dir: Option<String>,
    pub translation_repo_index: Option<String>,
    #[serde(default)]
    pub selected_tl_repo_id: Option<u32>,
    #[serde(default)]
    pub translation_repo_index_mod: Option<String>,
    #[serde(default)]
    pub disable_mod_downloads: bool,

    // Theme settings
    #[serde(default = "Config::default_ui_theme_seed")]
    pub ui_theme_seed: egui::Color32,
    /// Runtime-only theme cache. Do not persist generated JSON in saved config.
    #[serde(default, skip_serializing)]
    pub ui_theme_json: Option<serde_json::Value>,
    #[serde(default = "Config::default_ui_theme_mode")]
    pub ui_theme_mode: UiThemeMode,
    #[serde(default)]
    pub ui_contrast_level: UiContrastLevel,
    #[serde(default)]
    pub ui_color_scheme_mode: UiColorSchemeMode,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub ui_manual_colors: std::collections::HashMap<String, [u8; 3]>,
    #[serde(default = "Config::default_ui_surface_alpha")]
    pub ui_surface_alpha: u8,
    #[serde(default = "Config::default_ui_window_rounding")]
    pub ui_window_rounding: f32,
    #[serde(default = "Config::default_ui_rounding_mode")]
    pub ui_rounding_mode: UiRoundingMode,
    /// Translucency scope.  The old `ui_translucent_windows: true` serialises
    /// as `"ui_translucency_mode": "Full"` going forward; existing configs that
    /// only have the legacy bool key are migrated by the custom deserialiser below.
    #[serde(default, alias = "ui_translucency_mode")]
    pub ui_translucency_mode: UiTranslucencyMode,
    #[serde(default = "Config::default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "Config::default_ui_animation_scale")]
    pub ui_animation_scale: f32,

    // Graphics
    pub target_fps: Option<i32>,
    #[serde(default = "Config::default_virtual_res_mult")]
    pub virtual_res_mult: f32,
    #[serde(default = "Config::default_render_scale")]
    pub render_scale: f32,
    #[serde(default)]
    pub msaa: crate::il2cpp::hook::umamusume::GraphicSettings::MsaaQuality,
    #[serde(default)]
    pub aniso_level: crate::il2cpp::hook::UnityEngine_CoreModule::Texture::AnisoLevel,
    #[serde(default)]
    pub mipmap_bias: f32,
    #[serde(default = "Config::default_one_f32")]
    pub mirror_res_scale: f32,
    #[serde(default)]
    pub final_post: FinalPostConfig,
    #[serde(default)]
    pub shadow_resolution: crate::il2cpp::hook::umamusume::CameraData::ShadowResolution,
    #[serde(default)]
    pub shadow_cascade_count: crate::il2cpp::hook::umamusume::CascadeShadow::ShadowCascadeCount,
    #[serde(default)]
    pub shadow_cascade_split: Option<f32>,
    #[serde(default)]
    pub force_additional_light_shadows: bool,
    #[serde(default)]
    pub graphics_quality: crate::il2cpp::hook::umamusume::GraphicSettings::GraphicsQuality,
    #[serde(default)]
    pub shadow_distance: f32,
    #[serde(default)]
    pub soft_shadows: bool,
    #[serde(default)]
    pub soft_shadow_quality: crate::il2cpp::hook::Unity_RenderPipelines_Universal_Runtime::UniversalRenderPipelineAsset::SoftShadowQuality,
    #[serde(default)]
    pub shadow_depth_bias: Option<f32>,
    #[serde(default)]
    pub shadow_normal_bias: Option<f32>,
    #[serde(default)]
    pub force_chara_shadows: bool,
    #[serde(default)]
    pub story_shadow_type: crate::il2cpp::hook::umamusume::StoryTimelineBg3DClipData::ShadowType3d,

    // Gameplay
    pub physics_update_mode: Option<SpringUpdateMode>,
    #[serde(default)]
    pub cyspring_mono_uncap_frame_scale: bool,
    #[serde(default)]
    pub cyspring_disable_native: bool,
    #[serde(default = "Config::default_one_f32")]
    pub cyspring_stiffness_force_rate_scale: f32,
    #[serde(default = "Config::default_one_f32")]
    pub cyspring_drag_force_rate_scale: f32,
    #[serde(default = "Config::default_story_choice_auto_select_delay")]
    pub story_choice_auto_select_delay: f32,
    #[serde(default = "Config::default_story_tcps_multiplier")]
    pub story_tcps_multiplier: f32,
    #[serde(default)]
    pub force_allow_dynamic_camera: bool,
    #[serde(default)]
    pub live_theater_allow_same_chara: bool,
    #[serde(default)]
    pub homescreen_bgseason: crate::il2cpp::hook::umamusume::TimeUtil::BgSeason,
    #[serde(default)]
    pub disable_skill_name_translation: bool,
    #[serde(default)]
    pub disable_tap_effect: bool,
    #[serde(default = "Config::default_live_vocals_swap")]
    pub live_vocals_swap: [i32; 6],
    #[serde(default)]
    pub live_vocals_swap_presets: std::collections::BTreeMap<i32, [i32; 6]>,
    #[serde(default)]
    pub hide_ingame_ui_hotkey: bool,
    #[serde(default)]
    pub live_slider_always_show: bool,
    #[serde(default)]
    pub live_playback_loop: bool,
    #[serde(default)]
    pub trainer_live_landscape: bool,
    #[serde(default)]
    pub champions_live_show_text: bool,
    #[serde(default = "Config::default_champions_live_resource_id")]
    pub champions_live_resource_id: i32,
    #[serde(default = "Config::default_champions_live_year")]
    pub champions_live_year: i32,
    #[serde(default)]
    pub hide_now_loading: bool,
    #[serde(default = "Config::default_true")]
    pub race_playback_slider: bool,
    #[serde(default = "Config::default_true")]
    pub race_playback_slider_always: bool,
    #[serde(default = "Config::default_true")]
    pub race_playback_button: bool,
    #[serde(default = "Config::default_true")]
    pub race_playback_key_enable: bool,
    #[serde(default)]
    pub race_director: RaceDirectorConfig,
    #[serde(default)]
    pub disabled_hooks: FnvHashSet<String>,
    #[serde(flatten)]
    pub caption: CaptionConfig,

    // Advanced / networking / debug
    #[serde(default)]
    pub enable_file_logging: bool,
    #[serde(default)]
    pub enable_ipc: bool,
    #[serde(default)]
    pub ipc_listen_all: bool,
    #[serde(default)]
    pub ipv4_only: bool,
    #[serde(default = "Config::default_meta_index_url")]
    pub meta_index_url: String,
    #[serde(default)]
    pub translator_mode: bool,
    #[serde(default)]
    pub apply_atlas_workaround: bool,
    #[serde(default)]
    pub disable_outdated_asset_notif: bool,
    #[serde(default)]
    pub replace_to_builtin_font: bool,
    #[serde(default)]
    pub skip_first_time_setup: bool,
    #[serde(default)]
    pub lazy_translation_updates: bool,
    #[serde(default)]
    pub disable_auto_update_check: bool,
    #[serde(default)]
    pub bg_update_mode: BgUpdateMode,
    #[serde(default = "Config::default_bg_update_interval_sec")]
    pub bg_update_interval_sec: u64,
    #[serde(default)]
    pub disable_translations: bool,
    #[serde(default)]
    pub sugoi_url: Option<String>,
    #[serde(default)]
    pub auto_translate_stories: bool,
    #[serde(default)]
    pub auto_translate_localize: bool,
    #[serde(default)]
    pub unlock_live_chara: bool,
    #[serde(default)]
    pub msgpack_notifier: bool,
    #[serde(default)]
    pub msgpack_notifier_request: bool,
    #[serde(default = "Config::default_msgpack_notifier_host")]
    pub msgpack_notifier_host: String,
    #[serde(default = "Config::default_msgpack_notifier_connection_timeout_ms")]
    pub msgpack_notifier_connection_timeout_ms: u64,
    #[serde(default)]
    pub msgpack_notifier_print_error: bool,
    #[serde(default)]
    pub dump_msgpack: bool,
    #[serde(default)]
    pub dump_msgpack_request: bool,
    #[serde(default)]
    pub notification_tp: bool,
    #[serde(default)]
    pub notification_rp: bool,
    #[serde(default)]
    pub notification_jobs: bool,
    #[serde(default)]
    pub debug_mode: bool,
    #[serde(default)]
    pub text_debug: bool,
    #[serde(default)]
    pub text_log: bool,
    #[serde(default)]
    pub text_property_dump: bool,
    #[serde(default)]
    pub text_localize_dump: bool,
    #[serde(default)]
    pub text_position_debug: bool,
    #[serde(default)]
    pub text_path_debug: bool,
    #[serde(default = "Config::default_open_browser_url")]
    pub open_browser_url: String,

    #[cfg(target_os = "windows")]
    #[serde(flatten)]
    pub windows: hachimi_impl::Config,

    #[cfg(target_os = "android")]
    #[serde(flatten)]
    pub android: hachimi_impl::Config,
}

impl Config {
    pub fn default_true() -> bool {
        true
    }
    pub fn default_one_f32() -> f32 {
        1.0
    }
    fn default_open_browser_url() -> String {
        "https://rekodesuwa.com".to_owned()
    }
    fn default_virtual_res_mult() -> f32 {
        1.0
    }
    fn default_msgpack_notifier_host() -> String {
        "http://localhost:4693".to_owned()
    }
    fn default_msgpack_notifier_connection_timeout_ms() -> u64 {
        1000
    }
    fn default_ui_scale() -> f32 {
        1.0
    }
    fn default_render_scale() -> f32 {
        1.0
    }
    fn default_gui_scale() -> f32 {
        1.0
    }
    fn default_story_choice_auto_select_delay() -> f32 {
        1.2
    }
    fn default_story_tcps_multiplier() -> f32 {
        3.0
    }
    fn default_meta_index_url() -> String {
        "https://rekodesuwa.com/tl-en/meta.json".to_owned()
    }
    fn default_ui_animation_scale() -> f32 {
        1.0
    }
    fn default_champions_live_resource_id() -> i32 {
        15
    }
    fn default_champions_live_year() -> i32 {
        2025
    }
    pub fn default_ui_theme_seed() -> egui::Color32 {
        egui::Color32::from_rgb(255, 185, 81)
    }
    fn default_ui_theme_mode() -> UiThemeMode {
        UiThemeMode::Dark
    }
    pub fn default_ui_surface_alpha() -> u8 {
        255
    }
    pub fn default_ui_window_rounding() -> f32 {
        10.0
    }
    pub fn default_ui_rounding_mode() -> UiRoundingMode {
        UiRoundingMode::All
    }
    fn default_config_schema_version() -> u32 {
        2
    }
    fn default_bg_update_interval_sec() -> u64 {
        3600
    }
    fn default_live_vocals_swap() -> [i32; 6] {
        [0; 6]
    }
}

impl Default for Config {
    fn default() -> Self {
        default_serde_instance().expect("default instance")
    }
}

#[derive(Deserialize, Default, Clone)]
pub struct OsOption<T> {
    #[cfg(target_os = "android")]
    android: Option<T>,

    #[cfg(target_os = "windows")]
    windows: Option<T>,
}

impl<T> OsOption<T> {
    pub fn as_ref(&self) -> Option<&T> {
        #[cfg(target_os = "android")]
        return self.android.as_ref();

        #[cfg(target_os = "windows")]
        return self.windows.as_ref();
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[allow(non_camel_case_types)]
pub enum Language {
    #[serde(rename = "en")]
    English,

    #[serde(rename = "ja")]
    Japanese,

    #[serde(rename = "zh-tw")]
    TChinese,

    #[serde(rename = "zh-cn")]
    SChinese,

    #[serde(rename = "vi")]
    Vietnamese,

    #[serde(rename = "id")]
    Indonesian,

    #[serde(rename = "es")]
    Spanish,

    #[serde(rename = "pt-br")]
    BPortuguese,

    #[serde(rename = "fil")]
    Filipino,

    #[serde(rename = "ru")]
    Russian,

    #[serde(rename = "ko")]
    Korean,
}

impl Default for Language {
    fn default() -> Self {
        let locale = sys_locale::get_locale()
            .as_deref()
            .unwrap_or("en")
            .to_lowercase();
        if locale.contains("zh-hk") || locale.contains("zh-tw") || locale.contains("zh-hant") {
            Self::TChinese
        } else if locale.contains("zh") {
            Self::SChinese
        } else if locale.starts_with("ja") {
            Self::Japanese
        } else if locale.starts_with("vi") {
            Self::Vietnamese
        } else if locale.starts_with("id") {
            Self::Indonesian
        } else if locale.starts_with("es") {
            Self::Spanish
        } else if locale.starts_with("pt-br") {
            Self::BPortuguese
        } else if locale.starts_with("fil") {
            Self::Filipino
        } else if locale.starts_with("ru") {
            Self::Russian
        } else if locale.starts_with("ko") {
            Self::Korean
        } else {
            Self::English
        }
    }
}

impl Language {
    pub const CHOICES: &[(Self, &'static str)] = &[
        Self::English.choice(),
        Self::Japanese.choice(),
        Self::TChinese.choice(),
        Self::SChinese.choice(),
        Self::Vietnamese.choice(),
        Self::Indonesian.choice(),
        Self::Spanish.choice(),
        Self::BPortuguese.choice(),
        Self::Filipino.choice(),
        Self::Russian.choice(),
        Self::Korean.choice(),
    ];

    pub fn set_locale(&self) {
        rust_i18n::set_locale(self.locale_str());
    }

    pub const fn locale_str(&self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Japanese => "ja",
            Language::TChinese => "zh-tw",
            Language::SChinese => "zh-cn",
            Language::Vietnamese => "vi",
            Language::Indonesian => "id",
            Language::Spanish => "es",
            Language::BPortuguese => "pt-br",
            Language::Filipino => "fil",
            Language::Russian => "ru",
            Language::Korean => "ko",
        }
    }

    pub const fn name(&self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Japanese => "日本語",
            Language::TChinese => "繁體中文",
            Language::SChinese => "简体中文",
            Language::Vietnamese => "Tiếng Việt",
            Language::Indonesian => "Bahasa Indonesia",
            Language::Spanish => "Español (ES)",
            Language::BPortuguese => "Português (Brasil)",
            Language::Filipino => "Filipino",
            Language::Russian => "Русский",
            Language::Korean => "한국어",
        }
    }

    pub const fn choice(self) -> (Self, &'static str) {
        (self, self.name())
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct CommonOverrides {
    pub font_size: Option<i32>,
    pub line_spacing: Option<f32>,
    pub horizontal_overflow: Option<i32>,
    pub vertical_overflow: Option<i32>,
    pub best_fit: Option<bool>,
    pub min_size: Option<i32>,
    pub max_size: Option<i32>,
    pub update_bounds: Option<bool>,
    pub generate_out_of_bounds: Option<bool>,
    pub align_by_geometry: Option<bool>,
    pub extents_x: Option<f32>,
    pub extents_y: Option<f32>,
    pub rich_text: Option<bool>,
    pub scale_factor: Option<f32>,
    pub font_style: Option<i32>,
    pub text_anchor: Option<i32>,
    pub pivot_x: Option<f32>,
    pub pivot_y: Option<f32>,
    pub anchor_min_x: Option<f32>,
    pub anchor_min_y: Option<f32>,
    pub anchor_max_x: Option<f32>,
    pub anchor_max_y: Option<f32>,
    pub offset_min_x: Option<f32>,
    pub offset_min_y: Option<f32>,
    pub offset_max_x: Option<f32>,
    pub offset_max_y: Option<f32>,
    pub sizedelta_x: Option<f32>,
    pub sizedelta_y: Option<f32>,
    pub anchored_position_x: Option<f32>,
    pub anchored_position_y: Option<f32>,
    pub position_offset_x: Option<f32>,
    pub position_offset_y: Option<f32>,
    pub text_override: Option<String>,
    pub content_size_fitter: Option<bool>,
    pub auto_narrow: Option<bool>,
}

impl CommonOverrides {
    pub fn has_transform_overrides(&self) -> bool {
        self.pivot_x.is_some()
            || self.pivot_y.is_some()
            || self.anchored_position_x.is_some()
            || self.anchored_position_y.is_some()
            || self.position_offset_x.is_some()
            || self.position_offset_y.is_some()
            || self.sizedelta_x.is_some()
            || self.sizedelta_y.is_some()
            || self.anchor_min_x.is_some()
            || self.anchor_min_y.is_some()
            || self.anchor_max_x.is_some()
            || self.anchor_max_y.is_some()
            || self.offset_min_x.is_some()
            || self.offset_min_y.is_some()
            || self.offset_max_x.is_some()
            || self.offset_max_y.is_some()
            || self.font_size.is_some()
            || self.content_size_fitter.is_some()
    }
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct SiblingOverride {
    pub name: String,
    pub target_ancestor: Option<u32>,
    #[serde(flatten)]
    pub properties: CommonOverrides,
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct TextPropertyOverrides {
    #[serde(flatten)]
    pub common: CommonOverrides,
    pub position_target_ancestor: Option<u32>,

    pub sibling_name: Option<String>,
    pub sibling_offset_x: Option<f32>,
    pub sibling_offset_y: Option<f32>,
    pub sibling_target_ancestor: Option<u32>,

    pub siblings: Option<Vec<SiblingOverride>>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct TextSettings {
    #[serde(default = "TextSettings::default_font_scale")]
    pub font_scale: f32,
    #[serde(default)]
    pub auto_narrow: bool,
    #[serde(default)]
    pub font_overrides: FnvHashMap<String, i32>,
    #[serde(default)]
    pub text_properties_overrides: FnvHashMap<String, TextPropertyOverrides>,
}

impl TextSettings {
    fn default_font_scale() -> f32 {
        1.0
    }
}

impl Default for TextSettings {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            auto_narrow: false,
            font_overrides: Default::default(),
            text_properties_overrides: Default::default(),
        }
    }
}

#[derive(Deserialize, Clone)]
pub struct GachaButtonOverrides {
    #[serde(default)]
    pub auto_adjust_layout: bool,
    pub gacha_button_default: Option<UITextConfig>,
    pub gacha_button_daily: Option<UITextConfig>,
    pub gacha_button_free: Option<UITextConfig>,
    pub gacha_button_paid: Option<UITextConfig>,
}

#[derive(Deserialize, Clone)]
pub struct ButtonOverrides {
    #[serde(default)]
    pub disable_top_text: bool,
    #[serde(alias = "character_home_top_card_root_button")]
    pub root_trainee_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_card_root_button")]
    pub root_support_card_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_trained_chara_root_button")]
    pub root_veteran_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_trained_chara_root_short_button")]
    pub root_veteran_short_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_succession_only_chara_root_button")]
    pub root_legacies_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_character_card_catalog_button")]
    pub trainee_list_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_card_lv_up_button")]
    pub trainee_potential_lvl_up_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_hint_lv_up_button")]
    pub trainee_hint_lvl_up_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_card_limit_break_button")]
    pub trainee_star_unlock_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_piece_exchange_button")]
    pub trainee_star_piece_storage_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_edit_button")]
    pub support_card_deck_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_sell_button")]
    pub support_card_storage_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_list_button")]
    pub support_card_list_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_lv_up_button")]
    pub support_lvl_up_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_support_limit_break_button")]
    pub support_uncap_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_trained_list_button")]
    pub veteran_list_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_new_team_edit_button")]
    pub veteran_edit_team_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_transfer_button")]
    pub veteran_transfer_requests_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_succession_only_start_button")]
    pub legacies_scout_button: Option<UITextConfig>,
    #[serde(alias = "character_home_top_succession_only_list_button")]
    pub legacies_list_button: Option<UITextConfig>,
}

#[derive(Default)]
pub struct LocalizedData {
    pub config: LocalizedDataConfig,
    pub text_settings: ArcSwap<TextSettings>,
    path: Option<PathBuf>,

    pub localize_dict: FnvHashMap<String, String>,
    pub hashed_dict: FnvHashMap<u64, String>,
    pub text_data_dict: FnvHashMap<i32, FnvHashMap<i32, String>>, // {"category": {"index": "text"}}
    pub character_system_text_dict: FnvHashMap<i32, FnvHashMap<i32, String>>, // {"character_id": {"voice_id": "text"}}
    pub race_jikkyo_comment_dict: FnvHashMap<i32, String>,                    // {"id": "text"}
    pub race_jikkyo_message_dict: FnvHashMap<i32, String>,                    // {"id": "text"}
    assets_path: Option<PathBuf>,

    pub plural_form: plurals::Resolver,
    pub ordinal_form: plurals::Resolver,

    pub wrapper_penalties: Penalties,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct CustomRubyBlock {
    pub block_index: i32,
    pub rubies: Vec<CustomRubyDef>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct CustomRubyDef {
    pub char_x: f32,
    pub char_y: f32,
    pub ruby_text: String,
}


impl LocalizedData {
    fn new(config: &Config, ld_path: Option<PathBuf>) -> Result<LocalizedData, Error> {
        if config.disable_translations {
            return Ok(LocalizedData::default());
        }

        let path = ld_path;
        let config: LocalizedDataConfig = if let Some(ref p) = path {
            // Create .nomedia
            #[cfg(target_os = "android")]
            {
                _ = fs::OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .open(p.join(".nomedia"));
            }

            let ld_config_path = p.join("config.json");
            if fs::metadata(&ld_config_path).is_ok() {
                let json = fs::read_to_string(&ld_config_path)?;
                serde_json::from_str(&json)?
            } else {
                warn!("Localized data config not found");
                LocalizedDataConfig::default()
            }
        } else {
            LocalizedDataConfig::default()
        };

        let plural_form = Self::parse_plural_form_or_default(&config.plural_form)?;
        let ordinal_form = Self::parse_plural_form_or_default(&config.ordinal_form)?;

        let wrapper_penalties = Self::parse_wrap_penalties_or_default(&config.wrapper_penalties);

        Ok(LocalizedData {
            localize_dict: Self::load_dict_static(&path, config.localize_dict.as_ref())
                .unwrap_or_default(),
            hashed_dict: Self::load_dict_static(&path, config.hashed_dict.as_ref())
                .unwrap_or_default(),
            text_data_dict: Self::load_dict_static(&path, config.text_data_dict.as_ref())
                .unwrap_or_default(),
            character_system_text_dict: Self::load_dict_static(
                &path,
                config.character_system_text_dict.as_ref(),
            )
            .unwrap_or_default(),
            race_jikkyo_comment_dict: Self::load_dict_static(
                &path,
                config.race_jikkyo_comment_dict.as_ref(),
            )
            .unwrap_or_default(),
            race_jikkyo_message_dict: Self::load_dict_static(
                &path,
                config.race_jikkyo_message_dict.as_ref(),
            )
            .unwrap_or_default(),
            assets_path: path
                .as_ref()
                .map(|p| config.assets_dir.as_ref().map(|dir| p.join(dir)))
                .unwrap_or_default(),

            plural_form,
            ordinal_form,

            text_settings: {
                let settings: TextSettings =
                    Self::load_dict_static(&path, config.text_config.as_ref()).unwrap_or_default();
                info!(
                    "Loaded {} text overrides.",
                    settings.text_properties_overrides.len()
                );
                ArcSwap::new(Arc::new(settings))
            },

            wrapper_penalties,

            config,
            path,
        })
    }

    fn load_dict_static_ex<T: DeserializeOwned, P: AsRef<Path>>(
        ld_path_opt: &Option<PathBuf>,
        rel_path_opt: Option<P>,
        silent_fs_error: bool,
    ) -> Option<T> {
        let Some(ld_path) = ld_path_opt else {
            return None;
        };
        let Some(rel_path) = rel_path_opt else {
            return None;
        };

        let path = ld_path.join(rel_path);
        let json = match fs::read_to_string(&path) {
            Ok(v) => v,
            Err(e) => {
                if !silent_fs_error {
                    error!("Failed to read '{}': {}", path.display(), e);
                }
                return None;
            }
        };

        let dict = match serde_json::from_str::<T>(&json) {
            Ok(v) => v,
            Err(e) => {
                error!("Failed to parse '{}': {}", path.display(), e);
                return None;
            }
        };

        Some(dict)
    }

    fn load_dict_static<T: DeserializeOwned, P: AsRef<Path>>(
        ld_path_opt: &Option<PathBuf>,
        rel_path_opt: Option<P>,
    ) -> Option<T> {
        Self::load_dict_static_ex(ld_path_opt, rel_path_opt, false)
    }

    pub fn load_dict<T: DeserializeOwned, P: AsRef<Path>>(
        &self,
        rel_path_opt: Option<P>,
    ) -> Option<T> {
        Self::load_dict_static(&self.path, rel_path_opt)
    }

    pub fn load_assets_dict<T: DeserializeOwned, P: AsRef<Path>>(
        &self,
        rel_path_opt: Option<P>,
    ) -> Option<T> {
        Self::load_dict_static_ex(&self.assets_path, rel_path_opt, true)
    }

    fn parse_plural_form_or_default(opt: &Option<String>) -> Result<plurals::Resolver, Error> {
        if let Some(plural_form) = opt {
            Ok(plurals::Resolver::Expr(plurals::Ast::parse(plural_form)?))
        } else {
            Ok(plurals::Resolver::Function(|_| 0))
        }
    }

    fn parse_wrap_penalties_or_default(opt: &Option<PenaltiesConfig>) -> Penalties {
        let Some(cfg) = opt else {
            return Penalties::new();
        };
        Penalties {
            nline_penalty: cfg.nline_penalty,
            overflow_penalty: cfg.overflow_penalty,
            short_last_line_fraction: cfg.short_last_line_fraction,
            short_last_line_penalty: cfg.short_last_line_penalty,
            hyphen_penalty: cfg.hyphen_penalty,
        }
    }

    pub fn get_assets_path<P: AsRef<Path>>(&self, rel_path: P) -> Option<PathBuf> {
        self.assets_path.as_ref().map(|p| p.join(rel_path))
    }

    pub fn get_data_path<P: AsRef<Path>>(&self, rel_path: P) -> Option<PathBuf> {
        self.path.as_ref().map(|p| p.join(rel_path))
    }

    pub fn load_asset_metadata<P: AsRef<Path>>(&self, rel_path: P) -> AssetMetadata {
        let mut path = rel_path.as_ref().to_owned();
        path.set_extension("json");
        self.load_assets_dict(Some(path))
            .unwrap_or_else(|| AssetInfo::<()>::default())
            .metadata()
    }

    pub fn load_asset_info<P: AsRef<Path>, T: DeserializeOwned>(
        &self,
        rel_path: P,
    ) -> AssetInfo<T> {
        let mut path = rel_path.as_ref().to_owned();
        path.set_extension("json");
        self.load_assets_dict(Some(path))
            .unwrap_or_else(|| AssetInfo::default())
    }

    pub fn load_custom_story_ruby(&self, ast_ruby_name: &str) -> Option<Vec<CustomRubyBlock>> {
        let filename = ast_ruby_name.split('/').next_back().unwrap_or(ast_ruby_name);

        let filename_no_ext = filename.strip_suffix(".asset").unwrap_or(filename);

        let id_str = filename_no_ext.strip_prefix("ast_ruby_")?;

        if id_str.len() < 6 {
            return None;
        }

        let category_id = &id_str[0..2];
        let story_id = &id_str[2..6];

        let path = format!(
            "story/data/{}/{}/{}.json",
            category_id, story_id, filename_no_ext
        );

        self.load_assets_dict(Some(path))
    }
}

#[derive(Deserialize, Clone)]
pub struct LocalizedDataConfig {
    pub localize_dict: Option<String>,
    pub hashed_dict: Option<String>,
    pub text_data_dict: Option<String>,
    pub character_system_text_dict: Option<String>,
    pub race_jikkyo_comment_dict: Option<String>,
    pub race_jikkyo_message_dict: Option<String>,
    pub assets_dir: Option<String>,
    pub text_config: Option<String>,
    #[serde(default)]
    pub extra_asset_bundle: OsOption<String>,
    #[serde(default)]
    pub extra_asset_bundles: Option<Vec<String>>,
    pub replacement_font_name: Option<String>,

    pub plural_form: Option<String>,
    pub ordinal_form: Option<String>,
    #[serde(default)]
    pub ordinal_types: Vec<String>,
    #[serde(default)]
    pub months: Vec<String>,
    pub month_text_format: Option<String>,
    pub year_month_text_format: Option<String>,

    #[serde(default)]
    pub use_text_wrapper: bool,
    // Predefined line widths are counts of CJK characters.
    // 1 CJK char = 2 columns, so setting this value to 2 replicates the default behaviour.
    pub line_width_multiplier: Option<f32>,
    #[serde(default)]
    pub systext_cue_lines: FnvHashMap<String, i32>,
    pub wrapper_penalties: Option<PenaltiesConfig>,

    #[serde(default)]
    pub auto_adjust_story_clip_length: bool,
    pub story_line_count_offset: Option<i32>,
    pub story_choice_multi_line: Option<UITextConfig>,
    pub story_event_title: Option<UITextConfig>,
    pub skill_list_item_desc_font_size_multiplier: Option<f32>,
    pub text_frame_line_spacing_multiplier: Option<f32>,
    pub text_frame_font_size_multiplier: Option<f32>,
    #[serde(default)]
    pub skill_formatting: SkillFormatting,
    #[serde(default)]
    pub text_common_allow_overflow: bool,
    #[serde(default)]
    pub text_common_best_fit: bool,
    #[serde(default)]
    pub now_loading_comic_title_ellipsis: bool,
    #[serde(default)]
    pub race_entry_landscape_disable_tategaki: bool,

    #[serde(default)]
    pub remove_ruby: bool,
    pub character_note_top_gallery_button: Option<UITextConfig>,
    pub character_note_top_talk_gallery_button: Option<UITextConfig>,

    #[serde(alias = "buttons_override")]
    pub home_buttons_override: Option<ButtonOverrides>,
    pub gacha_buttons_override: Option<GachaButtonOverrides>,

    pub news_url: Option<String>,

    // RESERVED
    #[serde(default)]
    pub _debug: i32,
}

#[derive(Deserialize, Clone)]
pub struct UITextConfig {
    pub text: Option<String>,
    #[serde(alias = "text2")]
    pub text_top: Option<String>,
    pub font_size: Option<i32>,
    pub line_spacing: Option<f32>,
    pub horizontal_overflow: Option<i32>,
    pub vertical_overflow: Option<i32>,
    pub best_fit: Option<bool>,
    pub min_size: Option<i32>,
    pub max_size: Option<i32>,
    pub text_anchor: Option<i32>,
    pub content_size_fitter: Option<bool>,
    pub sizedelta_x: Option<f32>,
    pub sizedelta_y: Option<f32>,
    pub anchored_position_x: Option<f32>,
    pub anchored_position_y: Option<f32>,
    pub anchor_min_x: Option<f32>,
    pub anchor_min_y: Option<f32>,
    pub anchor_max_x: Option<f32>,
    pub anchor_max_y: Option<f32>,
    pub pivot_x: Option<f32>,
    pub pivot_y: Option<f32>,
    pub offset_min_x: Option<f32>,
    pub offset_min_y: Option<f32>,
    pub offset_max_x: Option<f32>,
    pub offset_max_y: Option<f32>,
    pub position_offset_x: Option<f32>,
    pub position_offset_y: Option<f32>,
    #[serde(alias = "position_offset_x2")]
    pub position_offset_x_top: Option<f32>,
    #[serde(alias = "position_offset_y2")]
    pub position_offset_y_top: Option<f32>,
}

impl Default for LocalizedDataConfig {
    fn default() -> Self {
        default_serde_instance().expect("default instance")
    }
}

#[derive(Deserialize)]
pub struct AssetInfo<T> {
    #[cfg(target_os = "android")]
    #[serde(default)]
    android: AssetMetadata,

    #[cfg(target_os = "windows")]
    #[serde(default)]
    windows: AssetMetadata,

    pub data: Option<T>,
}

// Can't derive(Default), see rust-lang/rust#26925
impl<T> Default for AssetInfo<T> {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "android")]
            android: Default::default(),

            #[cfg(target_os = "windows")]
            windows: Default::default(),

            data: None,
        }
    }
}

impl<T> AssetInfo<T> {
    pub fn metadata(self) -> AssetMetadata {
        #[cfg(target_os = "android")]
        return self.android;

        #[cfg(target_os = "windows")]
        return self.windows;
    }

    pub fn metadata_ref(&self) -> &AssetMetadata {
        #[cfg(target_os = "android")]
        return &self.android;

        #[cfg(target_os = "windows")]
        return &self.windows;
    }
}

#[derive(Deserialize, Clone, Default)]
pub struct AssetMetadata {
    pub bundle_name: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct PenaltiesConfig {
    nline_penalty: usize,
    overflow_penalty: usize,
    short_last_line_fraction: usize,
    short_last_line_penalty: usize,
    hyphen_penalty: usize,
}

#[derive(Deserialize, Clone)]
pub struct SkillFormatting {
    #[serde(default = "SkillFormatting::default_length")]
    pub name_length: i32,
    #[serde(default = "SkillFormatting::default_length")]
    pub desc_length: i32,
    #[serde(default = "SkillFormatting::default_lines")]
    pub name_short_lines: i32,

    #[serde(default = "SkillFormatting::default_mult")]
    pub name_short_mult: f32,
    #[serde(default = "SkillFormatting::default_mult")]
    pub name_sp_mult: f32,
}
impl SkillFormatting {
    fn default_length() -> i32 {
        18
    }
    fn default_lines() -> i32 {
        1
    }
    fn default_mult() -> f32 {
        1.0
    }
}

impl Default for SkillFormatting {
    fn default() -> Self {
        SkillFormatting {
            name_length: 13,
            desc_length: 18,
            name_short_lines: 1,
            name_short_mult: 1.0,
            name_sp_mult: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{caption_config_fields, default_config_field_order, CaptionConfig, Config, Hachimi, Region};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn default_config_field_order_contains_caption_fields() {
        let order = default_config_field_order();
        let caption_fields = caption_config_fields();

        for field in caption_fields {
            assert!(order.contains(&field), "caption field '{}' is missing from canonical order", field);
        }
    }

    #[test]
    fn caption_config_fields_match_struct_fields() {
        let fields = caption_config_fields();
        let mut expected = vec![
            "caption_enable".to_string(),
            "caption_show_log_enable".to_string(),
            "caption_format_log_enable".to_string(),
            "caption_fallback_enable".to_string(),
            "caption_lines_char_count".to_string(),
            "caption_font_size".to_string(),
            "caption_color".to_string(),
            "caption_outline_size".to_string(),
            "caption_outline_color".to_string(),
            "caption_bg_alpha".to_string(),
            "caption_pos_x".to_string(),
            "caption_pos_y".to_string(),
        ];
        let mut actual = fields.clone();
        expected.sort();
        actual.sort();

        assert_eq!(actual, expected, "caption config fields changed unexpectedly");
    }

    #[test]
    fn config_default_is_serializable() {
        let _ = serde_json::to_value(&Config::default()).expect("default Config must serialize");
    }

    #[test]
    fn caption_config_default_is_serializable() {
        let _ = serde_json::to_value(&CaptionConfig::default()).expect("default CaptionConfig must serialize");
    }

    #[test]
    fn sanitize_config_discards_unknown_and_deprecated_keys() {
        let mut data = serde_json::Map::new();
        data.insert("language".to_string(), serde_json::Value::String("en".to_string()));
        data.insert("config_schema_version".to_string(), serde_json::Value::Number(1.into()));
        data.insert("ui_theme_json".to_string(), serde_json::Value::String("{}".to_string()));
        data.insert("caption_log_enable".to_string(), serde_json::Value::Bool(true));
        data.insert("some_custom_key".to_string(), serde_json::Value::String("custom".to_string()));

        let json = serde_json::Value::Object(data);
        let temp_dir = std::env::temp_dir().join(format!("hachimi_sanitize_test_{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let config_path = temp_dir.join("config.json");
        fs::write(&config_path, serde_json::to_string(&json).expect("serialize test config")).expect("write temp config");

        Hachimi::sanitize_config(&config_path);

        let reloaded: serde_json::Value = serde_json::from_str(&fs::read_to_string(&config_path).expect("read sanitized config")).expect("parse sanitized config");
        let obj = reloaded.as_object().expect("sanitized config object");

        assert_eq!(obj.get("config_schema_version").and_then(|v| v.as_u64()), Some(2));
        assert!(!obj.contains_key("ui_theme_json"));
        assert_eq!(obj.get("caption_show_log_enable").and_then(|v| v.as_bool()), Some(true));
        assert!(!obj.contains_key("caption_log_enable"));
        assert!(!obj.contains_key("some_custom_key"));
    }

    #[test]
    fn sanitize_config_preserves_common_schema_from_legacy_aliases() {
        let mut data = serde_json::Map::new();
        data.insert("language".to_string(), serde_json::Value::String("en".to_string()));
        data.insert("target_fps".to_string(), serde_json::Value::Number(60.into()));
        data.insert("caption_log_enable".to_string(), serde_json::Value::Bool(true));
        data.insert("config_schema_version".to_string(), serde_json::Value::Number(1.into()));

        let json = serde_json::Value::Object(data);
        let temp_dir = std::env::temp_dir().join(format!("hachimi_alias_sanitize_test_{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let config_path = temp_dir.join("config.json");
        fs::write(&config_path, serde_json::to_string(&json).expect("serialize test config")).expect("write temp config");

        Hachimi::sanitize_config(&config_path);

        let reloaded: serde_json::Value = serde_json::from_str(&fs::read_to_string(&config_path).expect("read sanitized config")).expect("parse sanitized config");
        let obj = reloaded.as_object().expect("sanitized config object");

        assert_eq!(obj.get("target_fps").and_then(|v| v.as_i64()), Some(60));
        assert_eq!(obj.get("caption_show_log_enable").and_then(|v| v.as_bool()), Some(true));
        assert!(!obj.contains_key("caption_log_enable"));
    }

    #[test]
    fn sanitize_config_writes_canonical_field_order() {
        let test_json = r#"
        {
          "some_custom_key": "custom",
          "caption_log_enable": true,
          "language": "en",
          "config_schema_version": 1
        }
        "#;

        let temp_dir = std::env::temp_dir().join(format!(
            "hachimi_canonical_order_test_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let config_path = temp_dir.join("config.json");
        fs::write(&config_path, test_json).expect("write config for canonical-order test");

        Hachimi::sanitize_config(&config_path);

        let sanitized = fs::read_to_string(&config_path).expect("read sanitized config");
        let expected_order = default_config_field_order();

        let mut last_index = 0usize;
        for key in expected_order {
            let key_pattern = format!("\"{}\"", key);
            let index = sanitized.find(&key_pattern).expect("canonical field must appear in sanitized output");
            assert!(index >= last_index, "field '{}' appears out of canonical order", key);
            last_index = index + key_pattern.len();
        }
    }

    #[test]
    fn sanitize_config_rewrites_duplicate_fields() {
        // Duplicate keys can appear in configs written by older builds that had
        // `disable_translations` defined in both the top-level Config struct and the
        // flattened hachimi_impl::Config. The sanitizer must produce valid JSON
        // (one occurrence per key) regardless of the input.
        let test_json = r#"
        {
          "language": "en",
          "config_schema_version": 2,
          "disable_translations": false,
          "disable_translations": true
        }
        "#;

        let temp_dir = std::env::temp_dir().join(format!(
            "hachimi_duplicate_field_test_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let config_path = temp_dir.join("config.json");
        fs::write(&config_path, test_json).expect("write duplicate-key config");

        Hachimi::sanitize_config(&config_path);

        let sanitized = fs::read_to_string(&config_path).expect("read sanitized config");

        // Must parse cleanly and contain exactly one occurrence of disable_translations.
        let parsed: serde_json::Value = serde_json::from_str(&sanitized)
            .expect("sanitized config must be valid JSON");
        let obj = parsed.as_object().expect("must be a JSON object");
        let occurrences = sanitized.matches("\"disable_translations\"").count();
        assert_eq!(occurrences, 1, "sanitized config must deduplicate disable_translations");
        // serde_json::Value picks the last duplicate value when parsing — sanitizer
        // preserves that (true), so the canonical file should have true here.
        assert_eq!(obj.get("disable_translations").and_then(|v| v.as_bool()), Some(true));

        serde_json::from_str::<Config>(&sanitized)
            .expect("sanitized config must deserialize into Config");
    }

    #[test]
    fn load_config_sanitizes_duplicate_keys_on_parse_failure() {
        // When the JSON has duplicate keys, serde_json strict mode fails to
        // parse (or silently takes last value). The load path falls back to
        // sanitize_config_raw which deduplicates. The last occurrence wins
        // (serde_json Value behaviour), so this specific input yields true.
        let temp_dir = std::env::temp_dir().join(format!(
            "hachimi_load_sanitize_test_{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let config_path = temp_dir.join("config.json");
        fs::write(
            &config_path,
            r#"{ "language": "en", "config_schema_version": 2, "disable_translations": false, "disable_translations": true }"#,
        )
        .expect("write duplicate-key config");

        let config = Hachimi::load_config(&temp_dir, &Region::Unknown)
            .expect("load config should recover from duplicate keys");
        assert_eq!(config.config_schema_version, 2);
    }
}
