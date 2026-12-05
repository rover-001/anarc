use super::*;

impl Engine {
    pub(crate) fn set_panel_registry(&mut self, registry: crate::plugin::PanelRegistryHandle) {
        self.panel_packages = registry;
    }

    pub fn new() -> Self {
        let (ui_update_wake, ui_update_receiver) = async_channel::bounded(1);
        let (agent_tx, agent_receiver) = async_channel::bounded(32);
        crate::agent::plugin::register_engine_agent_channel(agent_tx, ui_update_wake.clone());
        let events = Arc::new(Mutex::new(super::EngineEvents {
            downloads: crate::persist::load_downloads(),
            ..Default::default()
        }));
        Self {
            browsers: HashMap::new(),
            resize_state: HashMap::new(),
            pressed_mouse_buttons: HashMap::new(),
            pending_browsers: HashMap::new(),
            canceled_browsers: HashSet::new(),
            contexts: HashMap::new(),
            initialized: false,
            args: Args::new(),
            app: None,
            visible: Vec::new(),
            lifecycle: TabLifecycle::default(),
            events,
            retired_images: Vec::new(),
            ui_update_wake,
            ui_update_receiver,
            windowless_frame_rate: crate::engine::detect_system_refresh_rate()
                .unwrap_or(60)
                .clamp(60, 240),
            close_state: Arc::new((Mutex::new(0), Condvar::new())),
            shutdown_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            shield: crate::shield::ShieldState::start(),
            https_state: Arc::new(Mutex::new(HttpsFirstState::default())),
            panel_packages: crate::plugin::new_panel_registry(),
            popup_serial: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            devtools: Arc::new(Mutex::new(devtools::DevToolsManager::new())),
            agent_state: Arc::new(Mutex::new(crate::agent::plugin::AgentState::default())),
            agent_receiver,
            private_cache_root: None,
        }
    }

    /// Called only after the GPUI window has painted its initial frame.
    pub fn initialize(&mut self, private_window: bool) -> Result<(), String> {
        if self.initialized {
            return Ok(());
        }
        crate::agent::plugin::note_window_painted();
        let mut app = LumenCefApp::new();
        let subprocess = cef::execute_process(
            Some(self.args.as_main_args()),
            Some(&mut app),
            std::ptr::null_mut(),
        );
        if subprocess >= 0 {
            return Err(format!("CEF subprocess exited with code {subprocess}"));
        }

        // Chromium locks the CEF root per process, even with off-the-record tabs.
        let private_cache_root = if private_window {
            Some(
                tempfile::Builder::new()
                    .prefix("anarc-incognito-")
                    .tempdir()
                    .map_err(|error| {
                        format!("cannot create private CEF cache directory: {error}")
                    })?,
            )
        } else {
            None
        };
        let cache_root = match &private_cache_root {
            Some(cache) => cache.path().to_path_buf(),
            None => {
                let cache = std::path::absolute(crate::paths::cef_root_dir())
                    .map_err(|error| format!("cannot resolve CEF cache directory: {error}"))?;
                std::fs::create_dir_all(&cache)
                    .map_err(|error| format!("cannot create CEF cache directory: {error}"))?;
                cache
            }
        };
        ensure_widevine_cdm_seeded(&cache_root);

        let current_exe =
            std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("anarc"));
        let exe_dir = current_exe
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."));

        // Locate CEF runtime resources (resources.pak, locales/)
        // Priority:
        // 1. Next to the current executable (target/debug, target/release, or unified installation)
        // 2. Directory in LD_LIBRARY_PATH (e.g. $PREFIX/anarc-cef)
        // 3. Directory in PATH (Windows DLLs/resources)
        // 4. Fallback to executable directory
        let default_cef_dir = crate::paths::data_dir()
            .parent()
            .map(|p| p.join("anarc-cef"))
            .filter(|p| p.join("resources.pak").exists());

        let cef_resources_dir = if exe_dir.join("resources.pak").exists() {
            exe_dir.to_path_buf()
        } else if let Some(ref p) = default_cef_dir {
            p.clone()
        } else if let Ok(ld_path) = std::env::var("LD_LIBRARY_PATH") {
            ld_path
                .split(':')
                .map(std::path::PathBuf::from)
                .find(|p| p.join("resources.pak").exists())
                .unwrap_or_else(|| exe_dir.to_path_buf())
        } else if let Ok(path) = std::env::var("PATH") {
            let sep = if cfg!(windows) { ';' } else { ':' };
            path.split(sep)
                .map(std::path::PathBuf::from)
                .find(|p| p.join("resources.pak").exists())
                .unwrap_or_else(|| exe_dir.to_path_buf())
        } else {
            exe_dir.to_path_buf()
        };
        let locales_dir = cef_resources_dir.join("locales");

        let settings = Settings {
            no_sandbox: 1,
            external_message_pump: 0,
            multi_threaded_message_loop: 1,
            windowless_rendering_enabled: 1,
            // Opt-in CDP access. Disabled in normal runs.
            remote_debugging_port: std::env::var("ANARC_REMOTE_DEBUGGING_PORT")
                .ok()
                .and_then(|port| port.parse::<u16>().ok())
                .filter(|port| *port >= 1024)
                .map_or(0, i32::from),
            browser_subprocess_path: CefString::from(current_exe.to_string_lossy().as_ref()),
            resources_dir_path: CefString::from(cef_resources_dir.to_string_lossy().as_ref()),
            locales_dir_path: CefString::from(locales_dir.to_string_lossy().as_ref()),
            locale: CefString::from("en-US"),
            user_agent: CefString::from(crate::engine::default_user_agent()),
            root_cache_path: CefString::from(cache_root.to_string_lossy().as_ref()),
            ..Default::default()
        };
        let initialized = cef::initialize(
            Some(self.args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        );
        if initialized == 0 {
            return Err(
                "CEF initialization failed; check CEF resources and shared libraries".into(),
            );
        }
        self.app = Some(app);
        self.private_cache_root = private_cache_root;
        self.initialized = true;
        Ok(())
    }
    pub fn set_windowless_frame_rate(&mut self, frame_rate: i32) {
        let frame_rate = frame_rate.clamp(1, OSR_MAX_FRAME_RATE);
        if self.windowless_frame_rate == frame_rate {
            return;
        }
        self.windowless_frame_rate = frame_rate;
        for entry in self.browsers.values() {
            if let Some(host) = entry.browser.host() {
                host.set_windowless_frame_rate(self.windowless_frame_rate);
            }
        }
    }
    pub fn take_created_browsers(&mut self) -> bool {
        let (created, popup_states) = self
            .events
            .lock()
            .ok()
            .map(|mut events| {
                (
                    std::mem::take(&mut events.created),
                    std::mem::take(&mut events.pending_popup_states),
                )
            })
            .unwrap_or_default();
        // Windows the page opened itself are already on their way; registering
        // their state first keeps `ensure_browser` from starting a duplicate.
        for (id, state) in popup_states {
            self.pending_browsers.insert(id, state);
        }
        let mut changed = false;
        for (id, browser) in created {
            if self.canceled_browsers.remove(&id) {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
                self.pending_browsers.remove(&id);
                changed = true;
                continue;
            }
            if let Some(state) = self.pending_browsers.remove(&id) {
                if let Some(host) = browser.host() {
                    host.set_windowless_frame_rate(self.windowless_frame_rate);
                }
                let dimensions = state.lock().ok().map(|state| (state.width, state.height));
                if let Some((width, height)) = dimensions {
                    self.resize_state
                        .insert(id.clone(), (Instant::now(), width, height));
                }
                if let Ok(guard) = state.lock()
                    && let Some(zoom) = guard.target_zoom_level
                    && let Some(host) = browser.host()
                {
                    host.set_zoom_level(zoom.clamp(-5.0, 5.0));
                    host.invalidate(cef::PaintElementType::VIEW);
                }
                let (pending_url, initial_url) = state
                    .lock()
                    .ok()
                    .map(|guard| (guard.current_url.clone(), guard.initial_url.clone()))
                    .unwrap_or_default();
                if let Some(ref url) = pending_url
                    && url != "about:blank"
                    && url != "lumen://welcome"
                    && url != &initial_url
                    && let Some(frame) = browser.main_frame()
                {
                    frame.load_url(Some(&CefString::from(url.as_str())));
                }
                let space_id = state
                    .lock()
                    .ok()
                    .map(|guard| guard.space_id.clone())
                    .unwrap_or_default();
                self.browsers.insert(
                    id.clone(),
                    BrowserEntry {
                        browser,
                        state,
                        space_id,
                    },
                );
                self.lifecycle.opened(&id, Instant::now());
                changed = true;
            }
        }
        changed
    }
    pub fn ui_update_receiver(&self) -> async_channel::Receiver<()> {
        self.ui_update_receiver.clone()
    }
    pub fn ui_update_wake(&self) -> async_channel::Sender<()> {
        self.ui_update_wake.clone()
    }
    pub fn collect_browser_updates<'a>(
        &self,
        visible_tabs: &'a [String],
    ) -> (smallvec::SmallVec<[&'a str; 3]>, bool) {
        let mut dirty_tabs = smallvec::SmallVec::new();
        let mut root_dirty = false;
        for (id, entry) in &self.browsers {
            if let Ok(mut state) = entry.state.lock() {
                root_dirty |= std::mem::take(&mut state.root_dirty);
                if state.dirty
                    && let Some(tab_id) = visible_tabs.iter().find(|tab_id| *tab_id == id)
                {
                    dirty_tabs.push(tab_id.as_str());
                }
            }
        }
        (dirty_tabs, root_dirty)
    }

    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    pub(crate) fn flush_profile_cookies(&self) {
        for (key, context) in &self.contexts {
            if key != super::browser::INCOGNITO_CONTEXT_KEY
                && let Some(manager) = context.cookie_manager(None)
            {
                manager.flush_store(None);
            }
        }
    }

    pub(crate) fn register_panel_package(
        &mut self,
        package: crate::plugin::PanelPackage,
    ) -> Result<(), String> {
        let mut packages = self
            .panel_packages
            .lock()
            .map_err(|_| "panel package registry is unavailable".to_owned())?;
        if packages.contains_key(&package.id) {
            return Err(format!("panel is already registered: {}", package.id));
        }
        packages.insert(package.id.clone(), package);
        Ok(())
    }

    pub(crate) fn unregister_panel_package(&mut self, id: &str) -> bool {
        self.panel_packages
            .lock()
            .ok()
            .is_some_and(|mut packages| packages.remove(id).is_some())
    }
}

#[cfg(target_os = "linux")]
fn ensure_widevine_cdm_seeded(cache_root: &std::path::Path) {
    let mut candidates = Vec::new();
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    if let Some(config_dir) = config_dir {
        candidates.push(config_dir.join("chromium/WidevineCdm"));
        candidates.push(config_dir.join("google-chrome/WidevineCdm"));
        candidates.push(config_dir.join("BraveSoftware/Brave-Browser/WidevineCdm"));
    }
    candidates.push(std::path::PathBuf::from("/opt/google/chrome/WidevineCdm"));
    candidates.push(std::path::PathBuf::from("/usr/lib/chromium/WidevineCdm"));
    candidates.push(std::path::PathBuf::from(
        "/usr/lib/chromium-browser/WidevineCdm",
    ));
    seed_widevine_cdm_from_candidates(cache_root, &candidates);
}

#[cfg(target_os = "linux")]
fn seed_widevine_cdm_from_candidates(
    cache_root: &std::path::Path,
    candidates: &[std::path::PathBuf],
) {
    let cdm_dir = cache_root.join("WidevineCdm");
    let hint_file = cdm_dir.join("latest-component-updated-widevine-cdm");

    if let Ok(contents) = std::fs::read_to_string(&hint_file)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&contents)
        && let Some(path) = json.get("Path").and_then(|v| v.as_str())
        && std::path::Path::new(path)
            .join("_platform_specific/linux_x64/libwidevinecdm.so")
            .is_file()
    {
        return;
    }

    let found_dir = candidates.iter().find_map(|base| {
        if base
            .join("_platform_specific/linux_x64/libwidevinecdm.so")
            .is_file()
        {
            return Some(base.clone());
        }
        let entries = std::fs::read_dir(base).ok()?;
        let mut versioned: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.join("_platform_specific/linux_x64/libwidevinecdm.so")
                        .is_file()
            })
            .collect();
        versioned.sort();
        versioned.pop()
    });

    if let Some(target_dir) = found_dir
        && std::fs::create_dir_all(&cdm_dir).is_ok()
    {
        let payload = serde_json::json!({ "Path": target_dir.to_string_lossy() });
        let _ = std::fs::write(&hint_file, payload.to_string());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod widevine_tests {
    use super::seed_widevine_cdm_from_candidates;

    #[test]
    fn seeds_hint_file_from_versioned_widevine_candidate() {
        let root = std::env::temp_dir().join(format!("anarc-widevine-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache_root = root.join("cef");
        let candidate_base = root.join("chromium/WidevineCdm");
        let cdm_version_dir = candidate_base.join("4.10.3112.0");
        let lib_dir = cdm_version_dir.join("_platform_specific/linux_x64");
        std::fs::create_dir_all(&lib_dir).unwrap();
        std::fs::write(lib_dir.join("libwidevinecdm.so"), b"stub").unwrap();

        seed_widevine_cdm_from_candidates(&cache_root, &[candidate_base]);

        let hint = std::fs::read_to_string(
            cache_root.join("WidevineCdm/latest-component-updated-widevine-cdm"),
        )
        .unwrap();
        let json: serde_json::Value = serde_json::from_str(&hint).unwrap();
        assert_eq!(
            json.get("Path").and_then(|v| v.as_str()),
            Some(cdm_version_dir.to_string_lossy().as_ref())
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(not(target_os = "linux"))]
fn ensure_widevine_cdm_seeded(_cache_root: &std::path::Path) {}
