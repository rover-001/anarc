use super::*;

// TEMPORARY benchmark hook.
static BENCH_OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(test))]
use super::actions::peek::peek_layout;

mod context_menus;
mod dialogs;
mod shell;
mod sidebar;
mod theme_picker;

impl Render for Anarc {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        _window.set_rem_size(px(16.0 * UI_SCALE));
        let auto_light = matches!(
            _window.appearance(),
            gpui_kit::WindowAppearance::Light | gpui_kit::WindowAppearance::VibrantLight
        );
        if let Some(modal) = self.space_modal.as_mut() {
            modal.theme_draft.theme_auto_light = auto_light;
        }
        for space in &mut self.spaces {
            if space.theme_auto_light != auto_light {
                space.theme_auto_light = auto_light;
            }
        }
        // TEMPORARY benchmark hook.
        if std::env::var_os("ANARC_BENCH_URL").is_some()
            && !BENCH_OPENED.swap(true, std::sync::atomic::Ordering::Relaxed)
            && let Ok(url) = std::env::var("ANARC_BENCH_URL")
        {
            let id = self.active_tab_id().to_owned();
            if let Some(tab) = self
                .active_space_mut()
                .tabs
                .iter_mut()
                .find(|tab| tab.id == id)
            {
                tab.url = url;
                tab.state = TabState::Discarded;
            }
        }

        #[cfg(not(test))]
        if !self.cef_task_started {
            self.cef_task_started = true;
            let interval = _window.refresh_interval(cx);
            let paint_cap = engine::frame_rate_for_refresh(interval);
            self.engine.set_windowless_frame_rate(paint_cap);
            cx.observe_window_display(_window, |this, window, cx| {
                let paint_cap = engine::frame_rate_for_refresh(window.refresh_interval(cx));
                this.engine.set_windowless_frame_rate(paint_cap);
            })
            .detach();
            // Frame promotion is driven by `paint_wake` whenever CEF delivers a
            // new OSR frame, avoiding 60Hz idle polling and 144Hz BeginFrame stalls.

            // Synthetic input for repeatable OSR benchmarks on Wayland, where X11
            // window automation cannot target this GPUI window.
            if std::env::var_os("ANARC_AUTOSCROLL").is_some_and(|value| value == "1") {
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(5))
                        .await;
                    let mut direction = -1;
                    let mut direction_started = Instant::now();
                    loop {
                        if direction_started.elapsed() >= std::time::Duration::from_secs(2) {
                            direction = -direction;
                            direction_started = Instant::now();
                        }
                        if this
                            .update(cx, |this, _| {
                                this.engine.send_mouse_wheel(
                                    this.active_tab_id(),
                                    300,
                                    300,
                                    0,
                                    50 * direction,
                                    &Default::default(),
                                    false,
                                );
                            })
                            .is_err()
                        {
                            break;
                        }
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(16))
                            .await;
                    }
                })
                .detach();
            }
            let ui_update_receiver = self.engine.ui_update_receiver();
            static CEF_INIT_DELAY_MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
            let cef_init_delay_ms = *CEF_INIT_DELAY_MS.get_or_init(|| {
                std::env::var("ANARC_CEF_INIT_DELAY_MS")
                    .ok()
                    .and_then(|value| value.trim().parse::<u64>().ok())
                    .unwrap_or(180)
                    .min(5000)
            });
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(cef_init_delay_ms))
                    .await;
                let config_dir = crate::paths::config_dir();
                let spaces_path = config_dir.join("spaces.json");
                let cookies_path = config_dir.join("shared-cookies.json");
                let session_path = config_dir.join("live-share-session.json");
                let mut had_peer_cursors = false;
                let mut last_periodic_housekeeping = Instant::now() - std::time::Duration::from_secs(1);
                loop {
                    // A queued wake can be coalesced into this update. A wake that
                    // arrives during the update stays queued for the next pass.
                    let _ = ui_update_receiver.try_recv();
                    let scheduled = this.update_in(cx, |this, window, cx| {
                        let was_initialized = this.engine.is_initialized();
                        if let Err(error) = this.engine.initialize() {
                            eprintln!("Anarc CEF startup failed: {error}");
                            this.process_agent_requests();
                            return None;
                        }
                        // Fast path: skip heavy event processing when no CEF events
                        // are pending. During scrolling, this avoids blocking the
                        // async loop on plugin events, popups, close requests, etc.
                        if this.engine.has_pending_events() {
                            for (event, payload) in this.engine.take_plugin_events() {
                                if event == "page.load_end"
                                    && let Some((tab_id, url)) = payload.split_once('\n')
                                {
                                    this.inject_pack_assets(tab_id, url);
                                    if this.engine.ad_blocker_enabled() {
                                        if let Some(script) =
                                            this.engine.shield_cosmetic_script(url)
                                        {
                                            this.engine.execute_script(tab_id, &script);
                                        }
                                        if crate::shield::is_youtube_url(url) {
                                            this.engine.execute_script(
                                                tab_id,
                                                crate::shield::youtube_ad_shield_script(),
                                            );
                                        }
                                    }

                                    // Session cookie sync for Live Share spaces
                                    let is_host_tab = this.spaces.iter().any(|s| {
                                        s.id != "shared-space"
                                            && !s.peer_ips.is_empty()
                                            && s.tabs.iter().any(|t| t.id == tab_id && !t.incognito)
                                    });
                                    if this.is_tab_incognito(tab_id) {
                                        // Private pages never join Live Share.
                                    } else if is_host_tab {
                                        this.sync_host_cookies_if_needed(false);
                                    } else if this.spaces.iter().any(|s| s.id == "shared-space" && s.tabs.iter().any(|t| t.id == tab_id && !t.incognito)) {
                                        let cookies_file = crate::paths::config_dir().join("shared-cookies.json");
                                        if cookies_file.is_file()
                                            && let Ok(content) = std::fs::read_to_string(&cookies_file)
                                                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                                                    let arr_opt = if val.is_array() {
                                                        Some(val)
                                                    } else {
                                                        val.get("cookies").cloned()
                                                    };
                                                    if let Some(arr) = arr_opt && let Some(c_arr) = arr.as_array() && !c_arr.is_empty() {
                                                        let cleaned: Vec<_> = c_arr.iter().filter_map(crate::engine::devtools::sanitize_cookie_for_cdp).collect();
                                                        if !cleaned.is_empty() {
                                                             let params = serde_json::json!({ "cookies": cleaned }).to_string();
                                                             let _ = this.engine.devtools(tab_id, "Network.setCookies", Some(&params));

                                                             let url_lower = url.to_ascii_lowercase();
                                                             let is_landing = url_lower.contains("workspace.google.com")
                                                                 || url_lower.contains("google.com/gmail/about")
                                                                 || url_lower.contains("accounts.google.")
                                                                 || url_lower.contains("/signin")
                                                                 || url_lower.contains("/login");
                                                             if is_landing {
                                                                 let target_url = this.spaces.iter()
                                                                     .find(|s| s.id == "shared-space")
                                                                     .and_then(|s| s.tabs.iter().find(|t| t.id == tab_id))
                                                                     .map(|t| t.pinned_url.as_deref().unwrap_or(&t.url).to_string());
                                                                 if let Some(target) = target_url
                                                                     && !target.is_empty() && target != url && !target.contains("workspace.google.com") {
                                                                         crate::agent::telemetry::telemetry().counters.note_auth_recovery();
                                                                        this.pending_auth_recovery.insert(
                                                                             tab_id.to_string(),
                                                                             (target, std::time::Instant::now() + std::time::Duration::from_millis(250)),
                                                                         );
                                                                     }
                                                             }
                                                        }
                                                    }
                                                }
                                    }
                                }
                                let mode = match event.as_str() {
                                    "address.suggest" => crate::plugin::EventMode::Parallel,
                                    "navigation.before" => crate::plugin::EventMode::Waterfall,
                                    "popup.before" => crate::plugin::EventMode::Bail,
                                    "download.before" => crate::plugin::EventMode::Waterfall,
                                    "context_menu.build" => crate::plugin::EventMode::Serial,
                                    "permission.request" => crate::plugin::EventMode::Bail,
                                    _ => crate::plugin::EventMode::Emit,
                                };
                                this.emit_plugin_text_with_mode(&event, mode, payload);
                            }
                            if this.engine.take_created_browsers() {
                                let active = this.active_tab_id().to_owned();
                                this.engine.set_visible(&active);
                                this.active_zoom_target = None;
                                if this.active_space().id == "shared-space"
                                    && !this.is_tab_incognito(&active)
                                {
                                    let cookies_file = crate::paths::config_dir().join("shared-cookies.json");
                                    if cookies_file.is_file()
                                        && let Ok(content) = std::fs::read_to_string(&cookies_file)
                                            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                                                let arr_opt = if val.is_array() {
                                                    Some(val)
                                                } else {
                                                    val.get("cookies").cloned()
                                                };
                                                if let Some(arr) = arr_opt && let Some(c_arr) = arr.as_array() && !c_arr.is_empty() {
                                                    let cleaned: Vec<_> = c_arr.iter().filter_map(crate::engine::devtools::sanitize_cookie_for_cdp).collect();
                                                    if !cleaned.is_empty() {
                                                        let params = serde_json::json!({ "cookies": cleaned }).to_string();
                                                        let _ = this.engine.devtools(&active, "Network.setCookies", Some(&params));
                                                    }
                                                }
                                            }
                                }
                                cx.notify();
                            }
                            if this.engine.take_downloads_dirty() {
                                cx.notify();
                            }
                            let popups = this.engine.take_popups();
                            let has_popups = !popups.is_empty();
                            for popup in popups {
                                match popup.browser_id {
                                    Some(browser_id) => this.show_popup_window(
                                        &popup.space_id,
                                        popup.url,
                                        browser_id,
                                    ),
                                    None => this.open_popup_tab(&popup.space_id, popup.url),
                                }
                            }
                            if has_popups {
                                cx.notify();
                            }
                            let context_menus = this.engine.take_context_menus();
                            let has_context_menus = !context_menus.is_empty();
                            for menu in context_menus {
                                let (mx, my) = match this.pending_web_context_menu_pos.take() {
                                    Some((pos_tab, sx, sy)) if pos_tab == menu.tab_id => (sx, sy),
                                    other => {
                                        this.pending_web_context_menu_pos = other;
                                        (menu.x as f32, menu.y as f32)
                                    }
                                };
                                this.open_web_context_menu(
                                    menu.tab_id,
                                    mx,
                                    my,
                                    menu.selection_text,
                                    menu.link_url,
                                    menu.image_url,
                                );
                            }
                            for (img_tab, img_url) in this.engine.take_context_menu_images() {
                                if let Some(menu) = this.web_context_menu.as_mut()
                                    && menu.tab_id == img_tab
                                    && menu.image_url.is_none()
                                {
                                    menu.image_url = Some(img_url.clone());
                                    if menu.download_url.is_none() {
                                        menu.download_url = Some(img_url);
                                    }
                                    cx.notify();
                                }
                            }
                            for clip_img in this.engine.take_clipboard_images() {
                                let img = gpui_kit::Image::from_bytes(
                                    gpui_kit::ImageFormat::Png,
                                    clip_img.bytes,
                                );
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&img));
                            }
                            if has_context_menus {
                                cx.notify();
                            }
                            let close_requests = this.engine.take_close_requests();
                            for tab_id in &close_requests {
                                if this.peek.as_ref().is_some_and(|peek| peek.id == *tab_id) {
                                    this.close_peek_from_page();
                                } else if this.close_stashed_peek_from_page(tab_id) {
                                } else {
                                    // CEF can request a window close when Ctrl+W is
                                    // handled by the web view. Keep pinned/favorite
                                    // tabs in the sidebar, matching the app shortcut.
                                    this.close_section_tab(tab_id);
                                }
                            }
                            if !close_requests.is_empty() {
                                cx.notify();
                            }
                            if let Some(request) = this.engine.take_live_share_space_request() {
                                this.choose_live_share_space(request, window, cx);
                            }
                            if let Some(space_id) = this.engine.take_live_share_switch_space() {
                                this.sync_external_spaces(cx);
                                this.activate_space_immediate(&space_id, cx);
                                cx.notify();
                            }
                            for (tab_id, fullscreen) in this.engine.take_fullscreen_changes() {
                                if fullscreen {
                                    this.fullscreen_tab = Some(tab_id);
                                } else if this.fullscreen_tab.as_deref()
                                    == Some(tab_id.as_str())
                                {
                                    this.fullscreen_tab = None;
                                }
                                cx.notify();
                            }
                        }
                        this.process_agent_requests();
                        let run_periodic = last_periodic_housekeeping.elapsed()
                            >= std::time::Duration::from_millis(250);
                        if run_periodic {
                            last_periodic_housekeeping = std::time::Instant::now();
                            if let Ok(meta) = std::fs::metadata(&spaces_path)
                                && let Ok(mtime) = meta.modified()
                                && let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH)
                            {
                                let mtime_ms = d.as_millis() as u64;
                                let last = this
                                    .last_spaces_mtime
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                if mtime_ms > last {
                                    this.last_spaces_mtime
                                        .store(mtime_ms, std::sync::atomic::Ordering::Relaxed);
                                    this.sync_external_spaces(cx);
                                }
                            }

                            if let Ok(meta) = std::fs::metadata(&cookies_path)
                                && let Ok(mtime) = meta.modified()
                                && let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH)
                            {
                                let mtime_ms = d.as_millis() as u64;
                                let last = this
                                    .last_shared_cookies_mtime
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                if mtime_ms > last {
                                    this.last_shared_cookies_mtime
                                        .store(mtime_ms, std::sync::atomic::Ordering::Relaxed);
                                    this.inject_shared_cookies_into_all_tabs();
                                }
                            }

                            // Live Share publishes session transitions as a tiny file.
                            // Export the host's full account/session snapshot the moment
                            // sharing starts, before any peer connects.
                            if let Ok(meta) = std::fs::metadata(&session_path)
                                && let Ok(mtime) = meta.modified()
                                && let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH)
                            {
                                let mtime_ms = d.as_millis() as u64;
                                let last = this
                                    .last_live_share_session_mtime
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                if mtime_ms > last {
                                    this.last_live_share_session_mtime
                                        .store(mtime_ms, std::sync::atomic::Ordering::Relaxed);
                                    if let Ok(content) = std::fs::read_to_string(&session_path)
                                        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content)
                                    {
                                        let generation = val.get("generation").and_then(|v| v.as_u64()).unwrap_or(0);
                                        let is_host = val.get("is_host").and_then(|v| v.as_bool()).unwrap_or(false);
                                        let space_id = val
                                            .get("space_id")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string();
                                        let new_session = generation != this.live_share_session_generation;
                                        this.live_share_session_generation = generation;
                                        this.live_share_is_host = is_host;
                                        this.live_share_space_id = space_id;
                                        if new_session && is_host {
                                            this.sync_host_cookies_if_needed(true);
                                        }
                                    }
                                }
                            }

                            if this.last_lifecycle_check.elapsed()
                                >= std::time::Duration::from_secs(5)
                            {
                                this.last_lifecycle_check = std::time::Instant::now();
                                this.reap_expired_tabs();
                            }
                        }

                        // Process delayed auth recoveries
                        let now = std::time::Instant::now();
                        let ready_recoveries: Vec<(String, String)> = this
                            .pending_auth_recovery
                            .iter()
                            .filter(|(_, (_, when))| *when <= now)
                            .map(|(tid, (dest, _))| (tid.clone(), dest.clone()))
                            .collect();
                        for (tid, dest) in ready_recoveries {
                            this.pending_auth_recovery.remove(&tid);
                            this.engine.navigate(&tid, &dest);
                        }

                        // Periodic cookie extraction for hosted Live Share space.
                        // Only hosts pay this cost; unchanged snapshots are skipped
                        // inside sync_host_cookies_if_needed.
                        if this.live_share_is_host
                            && this.last_cookie_sync.elapsed() >= std::time::Duration::from_secs(3)
                        {
                            this.last_cookie_sync = std::time::Instant::now();
                            this.sync_host_cookies_if_needed(false);
                        }
                        let (visible_ids, split_active, peek_id) = this.visible_browser_panes();
                        let (dirty_tabs, has_root_updates) =
                            this.engine.collect_browser_updates(&visible_ids);
                        if has_root_updates {
                            for tab_id in &visible_ids {
                                if let Some((title, url)) = this.engine.take_updates(tab_id)
                                {
                                    if peek_id.as_deref() == Some(tab_id.as_str()) {
                                        if let Some(peek) = this.peek.as_mut() {
                                            if let Some(title) =
                                                title.filter(|t| !t.is_empty())
                                            {
                                                peek.title = title;
                                            }
                                            if let Some(url) = url.filter(|u| !u.is_empty())
                                            {
                                                peek.url = url;
                                            }
                                        }
                                        continue;
                                    }
                                    if let Some(tab) = this
                                        .active_space_mut()
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == *tab_id)
                                    {
                                        if let Some(title) =
                                            title.filter(|title| !title.is_empty())
                                        {
                                            tab.title = title.clone();
                                            if tab.is_pinned() && tab.pinned_title.is_none() {
                                                tab.pinned_title = Some(title);
                                            }
                                        }
                                        if let Some(url) = url.filter(|url| !url.is_empty())
                                        {
                                            tab.url = url;
                                        }
                                    }
                                }
                            }
                            this.schedule_browser_state_save(cx);
                            cx.notify();
                        }
                        if run_periodic || has_root_updates {
                            this.update_discord_presence();
                        }
                        let has_peer_cursors = !crate::app::live_cursor::get_active_peer_cursors().is_empty();
                        if !was_initialized {
                            cx.notify();
                        } else if !dirty_tabs.is_empty() {
                            this.update_browser_panes(
                                &visible_ids,
                                &dirty_tabs,
                                split_active,
                                peek_id.as_deref(),
                                cx,
                            );
                            if has_peer_cursors || had_peer_cursors {
                                had_peer_cursors = has_peer_cursors;
                                this.web_viewport.update(cx, |_, cx| cx.notify());
                                if split_active {
                                    this.second_web_viewport.update(cx, |_, cx| cx.notify());
                                }
                            }
                        } else if has_peer_cursors || had_peer_cursors {
                            had_peer_cursors = has_peer_cursors;
                            this.web_viewport.update(cx, |_, cx| cx.notify());
                            if split_active {
                                this.second_web_viewport.update(cx, |_, cx| cx.notify());
                            }
                            cx.notify();
                        }
                        Some(())
                    });
                    if !matches!(scheduled, Ok(Some(()))) {
                        break;
                    }
                    futures_lite::future::or(
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(250)),
                        async {
                            let _ = ui_update_receiver.recv().await;
                        },
                    )
                    .await;
                }
            })
            .detach();
        }

        #[cfg(not(test))]
        {
            let current_active_id = self.active_space().active.clone().unwrap_or_default();
            if !current_active_id.is_empty()
                && let Some((new_title, new_url)) = self.engine.take_updates(&current_active_id)
            {
                let space = self.active_space_mut();
                if let Some(tab) = space.tabs.iter_mut().find(|t| t.id == current_active_id) {
                    if let Some(t) = new_title
                        && !t.is_empty()
                    {
                        tab.title = t.clone();
                        if tab.is_pinned() && tab.pinned_title.is_none() {
                            tab.pinned_title = Some(t);
                        }
                    }
                    if let Some(u) = new_url
                        && !u.is_empty()
                    {
                        tab.url = u;
                    }
                }
                self.schedule_browser_state_save(cx);
            }
        }

        for retired in self.engine.take_retired_images() {
            let _ = _window.drop_image(retired);
        }

        let displayed_id = self.displayed_tab_id().to_owned();
        let current_tab_url = self
            .displayed_tab()
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
        let active_address_tab = (
            self.active_space.clone(),
            displayed_id.clone(),
            current_tab_url.clone(),
        );
        let address_focused = _window.focused(cx) == Some(self.address.read(cx).focus_handle(cx));
        if !address_focused && self.show_suggestions {
            self.show_suggestions = false;
            self.selected_suggestion = None;
        }
        if self.address_active_tab.as_ref() != Some(&active_address_tab) {
            let active_url =
                if current_tab_url == "about:blank" || current_tab_url == "lumen://welcome" {
                    String::new()
                } else {
                    current_tab_url
                };
            let force_reset = self.reset_address_for_tab_change;
            if force_reset || !(self.address_editing && address_focused) {
                self.address.update(cx, |input, cx| {
                    input.set_value(&active_url, _window, cx);
                    if force_reset {
                        input.focus(_window, cx);
                    }
                });
                self.address_editing = false;
                self.show_suggestions = false;
                self.selected_suggestion = None;
            }
            self.address_active_tab = Some(active_address_tab);
            self.reset_address_for_tab_change = false;
        }

        let active_space_id = self.active_space.clone();
        let active_space = self.active_space();
        let target_theme = self.space_modal.as_ref().map_or_else(
            || visual::theme_for_space(active_space),
            |modal| match &modal.mode {
                SpaceModalMode::Create => visual::theme_for_space(&modal.theme_draft),
                SpaceModalMode::Edit { space_id } if space_id == &active_space_id => {
                    visual::theme_for_space(&modal.theme_draft)
                }
                _ => visual::theme_for_space(active_space),
            },
        );
        let theme = if ui::motion::reduced_motion() {
            target_theme
        } else {
            self.theme_transition
                .map_or(target_theme, |(from, started, _)| {
                    visual::interpolate_theme(
                        from,
                        target_theme,
                        ui::motion::theme().progress(started.elapsed()),
                    )
                })
        };
        let space_switch_transition = self
            .space_switch_transition
            .clone()
            .filter(|(_, _, started, _)| started.elapsed() < ui::motion::space_switch().duration());
        #[cfg(not(test))]
        let watching_agent = self.is_watching_agent();
        #[cfg(not(test))]
        let active_tab = self.displayed_tab();
        #[cfg(not(test))]
        let active_tab_id_string = active_tab.map(|tab| tab.id.clone()).unwrap_or_default();
        #[cfg(not(test))]
        let active_tab_url = active_tab.map(|tab| tab.url.clone()).unwrap_or_default();
        #[cfg(not(test))]
        let split_pair = (!watching_agent).then(|| self.current_split_pair()).flatten();

        #[cfg(not(test))]
        let scale = _window.scale_factor();
        let sidebar_width_f32 = self.sidebar_width_transition.map_or_else(
            || self.effective_sidebar_width(),
            |transition| transition.width(),
        );
        #[cfg(not(test))]
        let bounds = _window.bounds();
        #[cfg(not(test))]
        let width = f32::from(bounds.size.width);
        #[cfg(not(test))]
        let height = f32::from(bounds.size.height);
        #[cfg(not(test))]
        let browser_fullscreen =
            self.fullscreen_tab.as_deref() == Some(active_tab_id_string.as_str());
        #[cfg(not(test))]
        let content_w = if browser_fullscreen {
            width.max(100.0) as i32
        } else {
            (width - sidebar_width_f32 - (CONTENT_BEZEL_X * 2.0)).max(100.0) as i32
        };
        #[cfg(not(test))]
        let content_h = if browser_fullscreen {
            height.max(100.0) as i32
        } else {
            (height - visual::active_topbar_height() - CONTENT_BEZEL_BOTTOM).max(100.0) as i32
        };
        #[cfg(not(test))]
        {
            self.last_content_size = (content_w, content_h);
        }

        #[cfg(not(test))]
        if self.engine.is_initialized()
            && !active_tab_id_string.is_empty()
            && (split_pair.is_some()
                || (active_tab_url != "lumen://welcome"
                    && active_tab_url != "about:blank"
                    && !active_tab_url.is_empty()))
        {
            let pane_sizes = split_pair.as_ref().map_or_else(Vec::new, |pair| {
                self.split_browser_sizes(pair, content_w as f32, content_h as f32)
            });
            let active_width = if browser_fullscreen {
                content_w
            } else {
                pane_sizes
                    .iter()
                    .find(|(id, _, _)| id == &active_tab_id_string)
                    .map_or(content_w, |(_, width, _)| *width)
            };
            let active_width = self
                .resize_drag
                .frozen_size(&active_tab_id_string)
                .map_or(active_width, |(width, _)| width);
            if !self.engine.has_browser(&active_tab_id_string)
                && active_tab_url != "lumen://welcome"
                && active_tab_url != "about:blank"
                && !active_tab_url.is_empty()
            {
                self.evict_excess_browsers(
                    &[active_tab_id_string.as_str()],
                    crate::lifecycle::MAX_LIVE_BROWSERS.saturating_sub(1),
                );
                let active_incognito = self.is_tab_incognito(&active_tab_id_string);
                if let Err(error) = self.engine.ensure_browser(
                    &active_space_id,
                    &active_tab_id_string,
                    &active_tab_url,
                    active_width.max(1),
                    content_h,
                    0xFFFFFFFF,
                    self.zoom_levels
                        .get(&url_host(&active_tab_url))
                        .copied()
                        .unwrap_or_else(|| {
                            visual::zoom_level_for_factor(self.preferences.default_zoom_factor)
                        }),
                    active_incognito,
                ) {
                    eprintln!("Anarc CEF browser creation failed: {error}");
                }
            }
            let pane_browsers = pane_sizes
                .iter()
                .filter_map(|(id, width, height)| {
                    self.active_space()
                        .tabs
                        .iter()
                        .find(|tab| &tab.id == id)
                        .map(|tab| (id.clone(), tab.url.clone(), *width, *height, tab.incognito))
                })
                .collect::<Vec<_>>();
            for (tab_id, url, width, height, incognito) in &pane_browsers {
                if !self.engine.has_browser(tab_id)
                    && url != "lumen://welcome"
                    && url != "about:blank"
                    && !url.is_empty()
                {
                    self.evict_excess_browsers(
                        &[active_tab_id_string.as_str(), tab_id.as_str()],
                        crate::lifecycle::MAX_LIVE_BROWSERS.saturating_sub(1),
                    );
                    if let Err(error) = self.engine.ensure_browser(
                        &active_space_id,
                        tab_id,
                        url,
                        self.resize_drag
                            .frozen_size(tab_id)
                            .map_or((*width).max(1), |(frozen, _)| frozen),
                        *height,
                        0xFFFFFFFF,
                        self.zoom_levels
                            .get(&url_host(url))
                            .copied()
                            .unwrap_or_else(|| {
                                visual::zoom_level_for_factor(self.preferences.default_zoom_factor)
                            }),
                        *incognito,
                    ) {
                        eprintln!("Anarc split browser creation failed: {error}");
                    }
                }
            }
            for (tab_id, _, width, height, _) in &pane_browsers {
                let (resize_width, resize_height) = self
                    .resize_drag
                    .frozen_size(tab_id)
                    .unwrap_or((*width, *height));
                self.engine
                    .resize_browser(tab_id, resize_width.max(1), resize_height);
            }
            if pane_browsers.is_empty() {
                self.engine
                    .resize_browser(&active_tab_id_string, active_width.max(1), content_h);
            }
            let host = url_host(&active_tab_url);
            let zoom_target = (active_tab_id_string.clone(), host.clone());
            if !host.is_empty() && self.active_zoom_target.as_ref() != Some(&zoom_target) {
                let level = self.zoom_levels.get(&host).copied().unwrap_or_else(|| {
                    visual::zoom_level_for_factor(self.preferences.default_zoom_factor)
                });
                self.engine.set_zoom_level(&active_tab_id_string, level);
                if self.engine.has_browser(&active_tab_id_string) {
                    self.active_zoom_target = Some(zoom_target);
                }
            } else if host.is_empty() {
                self.active_zoom_target = None;
            }
            let pane_refs = split_pair
                .as_ref()
                .map(|pair| pair.panes())
                .unwrap_or_default();
            let mut visible_ids = if pane_refs.is_empty() {
                vec![active_tab_id_string.as_str()]
            } else {
                pane_refs
            };
            let peek_visible = self.peek.as_ref().map(|peek| peek.id.clone());
            if let Some(peek_id) = peek_visible.as_deref() {
                visible_ids.push(peek_id);
            }
            self.engine.set_visible_tabs(&visible_ids);
            let display = _window.display(cx);
            let window_bounds = _window.bounds();
            let (screen_width, screen_height) = display
                .map(|display| {
                    let bounds = display.bounds();
                    (
                        f32::from(bounds.size.width) as i32,
                        f32::from(bounds.size.height) as i32,
                    )
                })
                .unwrap_or((content_w, content_h));
            for tab_id in &visible_ids {
                self.engine.set_screen_metrics(
                    tab_id,
                    screen_width,
                    screen_height,
                    scale,
                    f32::from(window_bounds.origin.x) as i32,
                    f32::from(window_bounds.origin.y) as i32,
                );
            }
            if let Some(tab) = self
                .active_space_mut()
                .tabs
                .iter_mut()
                .find(|tab| tab.id == active_tab_id_string)
            {
                tab.state = TabState::Live;
            }
        } else {
            self.engine.hide_all();
        }

        #[cfg(not(test))]
        if let Some(peek) = self.peek.clone()
            && self.engine.is_initialized()
        {
            let sidebar_on_right = visual::active_layout_preset()
                .is_some_and(|preset| preset.sidebar_side.as_deref() == Some("right"));
            let layout = peek_layout(
                width,
                height,
                sidebar_width_f32,
                sidebar_on_right,
                visual::active_topbar_height(),
            );
            let zoom = self
                .zoom_levels
                .get(&url_host(&peek.url))
                .copied()
                .unwrap_or_else(|| {
                    visual::zoom_level_for_factor(self.preferences.default_zoom_factor)
                });
            if !self.engine.has_browser(&peek.id) {
                self.evict_excess_browsers(
                    &[active_tab_id_string.as_str(), peek.id.as_str()],
                    crate::lifecycle::MAX_LIVE_BROWSERS.saturating_sub(1),
                );
            }
            if let Err(error) = self.engine.ensure_browser(
                &peek.space_id,
                &peek.id,
                &peek.url,
                layout.viewport_w,
                layout.viewport_h,
                0xFFFFFFFF,
                zoom,
                peek.incognito,
            ) {
                eprintln!("Anarc peek browser creation failed: {error}");
            }
            self.engine
                .resize_browser(&peek.id, layout.viewport_w, layout.viewport_h);
            let mut ids: Vec<String> = split_pair.as_ref().map_or_else(
                || vec![active_tab_id_string.clone()],
                |pair| pair.panes().into_iter().map(str::to_owned).collect(),
            );
            ids.push(peek.id.clone());
            let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
            self.engine.set_visible_tabs(&refs);
            let display = _window.display(cx);
            let window_bounds = _window.bounds();
            let (screen_width, screen_height) = display
                .map(|display| {
                    let bounds = display.bounds();
                    (
                        f32::from(bounds.size.width) as i32,
                        f32::from(bounds.size.height) as i32,
                    )
                })
                .unwrap_or((width as i32, height as i32));
            self.engine.set_screen_metrics(
                &peek.id,
                screen_width,
                screen_height,
                scale,
                f32::from(window_bounds.origin.x) as i32,
                f32::from(window_bounds.origin.y) as i32,
            );
        }

        #[cfg(not(test))]
        for retired in self.engine.take_retired_images() {
            let _ = _window.drop_image(retired);
        }

        // TEMPORARY probe: ANARC_LIGHT_UI=2 renders nothing at all.
        if std::env::var("ANARC_LIGHT_UI").as_deref() == Ok("2") {
            return div().size_full().into_any_element();
        }
        // TEMPORARY probe: ANARC_LIGHT_UI=1 renders only the browser surface.
        if std::env::var_os("ANARC_LIGHT_UI").is_some() {
            return div()
                .size_full()
                .child(
                    AnyView::from(self.web_viewport.clone())
                        .cached(StyleRefinement::default().size_full()),
                )
                .into_any_element();
        }

        let sidebar_content = self.render_sidebar(theme, cx);

        let outgoing_space_overlay =
            space_switch_transition
                .as_ref()
                .map(|(outgoing_space, state, _, serial)| {
                    let old_theme = visual::theme_for_space(outgoing_space);
                    let mut overlay = div()
                        .id(format!(
                            "space-switch-outgoing-{}-{serial}",
                            outgoing_space.id
                        ))
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(sidebar_width_f32))
                        .h_full()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .px_3()
                        .py_3()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .px_2()
                                .py_2()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(old_theme.text))
                                .child(outgoing_space.name.clone()),
                        );
                    let mut outgoing_rows = Vec::new();
                    let split_members = outgoing_space
                        .split
                        .as_ref()
                        .map(|pair| {
                            pair.panes()
                                .into_iter()
                                .filter_map(|id| {
                                    outgoing_space.tabs.iter().find(|tab| tab.id == id)
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    if !split_members.is_empty() {
                        let active_is_member = split_members
                            .iter()
                            .any(|tab| outgoing_space.active.as_deref() == Some(tab.id.as_str()));
                        outgoing_rows.push((
                            tab_list::group_labels(
                                &split_members
                                    .iter()
                                    .map(|tab| tab.title.clone())
                                    .collect::<Vec<_>>(),
                            ),
                            None,
                            active_is_member && !self.split_group_expanded,
                        ));
                        if self.split_group_expanded {
                            for member in &split_members {
                                outgoing_rows.push((
                                    member.title.clone(),
                                    self.engine.get_favicon_image(&member.id, Some(&member.url)),
                                    outgoing_space.active.as_deref() == Some(member.id.as_str()),
                                ));
                            }
                        }
                    }
                    for tab in &outgoing_space.tabs {
                        if split_members.iter().any(|member| member.id == tab.id) {
                            continue;
                        }
                        outgoing_rows.push((
                            tab.title.clone(),
                            self.engine.get_favicon_image(&tab.id, Some(&tab.url)),
                            outgoing_space.active.as_deref() == Some(tab.id.as_str()),
                        ));
                    }
                    let new_tab_index = outgoing_rows.len();
                    let active_row_index = outgoing_rows.iter().position(|(_, _, active)| *active);
                    for (row_index, (title, favicon, selected)) in
                        outgoing_rows.into_iter().enumerate()
                    {
                        let _ = row_index;
                        let row = div()
                            .flex_none()
                            .w_full()
                            .h(px(visual::TAB_ROW_HEIGHT))
                            .rounded_lg()
                            .when(selected, |row| row.bg(rgb(old_theme.surface)))
                            .flex()
                            .items_center()
                            .gap(px(visual::SIDEBAR_ROW_GAP))
                            .px(px(visual::SIDEBAR_ROW_PADDING_X))
                            .text_sm()
                            .text_color(rgb(if selected {
                                old_theme.text
                            } else {
                                old_theme.muted
                            }))
                            .overflow_hidden()
                            .child(tab_list::favicon(favicon))
                            .child(title);
                        overlay = overlay.child(row);
                    }
                    let _ = active_row_index;
                    let _ = new_tab_index;
                    overlay = overlay.child(
                        div()
                            .flex_none()
                            .w_full()
                            .h(px(visual::TAB_ROW_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(px(visual::SIDEBAR_ROW_GAP))
                            .px(px(visual::SIDEBAR_ROW_PADDING_X))
                            .text_sm()
                            .text_color(rgb(old_theme.muted))
                            .child(Icon::new(IconName::Plus).size(px(14.0 * UI_SCALE)))
                            .child("New tab"),
                    );
                    let initial_alpha = state.outgoing_opacity_start;
                    let initial_offset = state.outgoing_offset_start;
                    let outgoing_offset = state.outgoing_direction * 24.0;
                    overlay
                        .with_spring(
                            format!("space-switch-sidebar-out-{serial}"),
                            ui::motion::space_switch().between(1.0, 0.0),
                            move |overlay, remaining| {
                                let remaining = ui::motion::clamp_percentage(remaining);
                                let progress = 1.0 - remaining;
                                overlay
                                    .left(px(
                                        initial_offset * remaining + outgoing_offset * progress
                                    ))
                                    .opacity(ui::motion::clamp_percentage(
                                        initial_alpha * remaining,
                                    ))
                            },
                        )
                        .into_any_element()
                });

        let shell = self.render_shell(
            _window,
            cx,
            theme,
            target_theme,
            sidebar_content,
            outgoing_space_overlay,
        );
        #[cfg(not(test))]
        if crate::settings::telemetry_consent() == anarc_telemetry::config::ConsentState::Unset {
            return div()
                .relative()
                .size_full()
                .child(shell)
                .child(first_run_consent(theme, cx))
                .into_any_element();
        }
        shell
    }
}

/// Single first-run screen. Both choices use the same button treatment; Deny
/// is as prominent as Allow, and neither is applied until the user clicks.
#[cfg(not(test))]
fn first_run_consent(theme: visual::SpaceTheme, cx: &mut Context<Anarc>) -> gpui_kit::AnyElement {
    use anarc_telemetry::config::ConsentState;

    div()
        .id("telemetry-consent-dismiss-layer")
        .occlude()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("telemetry-consent-card")
                .occlude()
                .w(px(460.0 * UI_SCALE))
                .p_5()
                .rounded_xl()
                .bg(rgb(visual::panel_surface(theme.surface)))
                .border_1()
                .border_color(rgb(theme.border))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_3()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.text))
                        .child("Help improve Anarc"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(visual::panel_muted(theme)))
                        .child("Anarc can send small, anonymous counts of how its agent-control tools are used — which commands ran, whether they succeeded, and how long they took."),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(visual::panel_muted(theme)))
                        .child("It never sends what you browse, page contents, URLs, screenshots, or keystrokes. Nothing is sent unless you choose Allow. You can change this later in Settings > Privacy."),
                )
                .when(
                    crate::settings::telemetry_notice().is_some(),
                    |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(rgb(visual::panel_muted(theme)))
                                .child(crate::settings::telemetry_notice().unwrap_or_default()),
                        )
                    },
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .pt_2()
                        .child(consent_button(
                            "telemetry-consent-allow",
                            "Allow",
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.decide_telemetry_consent(ConsentState::Granted);
                                cx.notify();
                            }),
                        ))
                        .child(consent_button(
                            "telemetry-consent-deny",
                            "Deny",
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.decide_telemetry_consent(ConsentState::Denied);
                                cx.notify();
                            }),
                        )),
                ),
        )
        .into_any_element()
}

#[cfg(not(test))]
fn consent_button(
    id: &'static str,
    label: &'static str,
    theme: visual::SpaceTheme,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_4()
        .py_2()
        .rounded_md()
        .bg(crate::ui::visual::translucent_surface(
            theme.surface_hover,
            0x40,
        ))
        .border_1()
        .border_color(rgb(theme.border))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(theme.text))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(theme.border_hover)))
        .active(|style| style.opacity(0.88))
        .child(label)
        .on_click(on_click)
}

#[cfg(not(test))]
impl Anarc {
    fn visible_browser_panes(&self) -> (smallvec::SmallVec<[String; 5]>, bool, Option<String>) {
        let visible_ids = if self.is_watching_agent() {
            smallvec::smallvec![self.displayed_tab_id().to_string()]
        } else {
            crate::plugins::split_view_enabled()
                .then(|| self.current_split_pair())
                .flatten()
                .map_or_else(
                    || smallvec::smallvec![self.active_tab_id().to_string()],
                    |pair| {
                        pair.panes()
                            .into_iter()
                            .map(str::to_owned)
                            .collect::<smallvec::SmallVec<[String; 5]>>()
                    },
                )
        };
        let split_active = visible_ids.len() > 1;
        let peek_id = self.peek.as_ref().map(|peek| peek.id.clone());
        let mut visible_ids = visible_ids;
        if let Some(peek_id) = peek_id.clone() {
            visible_ids.push(peek_id);
        }
        (visible_ids, split_active, peek_id)
    }

    fn update_browser_panes(
        &mut self,
        visible_ids: &[String],
        dirty_tabs: &[&str],
        split_active: bool,
        peek_id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let mut retired_images = Vec::new();
        if dirty_tabs.contains(&visible_ids[0].as_str()) {
            let first_tab = visible_ids[0].clone();
            let (image, cursor) = self
                .engine
                .take_viewport_frame(&first_tab, &mut retired_images);
            let popup = self
                .engine
                .take_popup_frame(&first_tab, &mut retired_images);
            let frame_matches_target = self
                .resize_drag
                .target_size(&first_tab)
                .is_some_and(|(w, h)| self.engine.frame_matches_size(&first_tab, w, h));
            let edge_color = self
                .resize_drag
                .edge_color_until_frame(&first_tab, frame_matches_target);
            self.web_viewport.update(cx, |viewport, cx| {
                let mut changed = viewport.update_frame(
                    first_tab.clone(),
                    image,
                    cursor,
                    std::mem::take(&mut retired_images),
                    edge_color,
                );
                changed |= viewport.set_popup(popup);
                if changed {
                    cx.notify();
                }
            });
        }
        if split_active {
            // Skip the primary slot before checking dirtiness so an idle
            // primary pane can't suppress a secondary pane's frame.
            for (pane_index, pane_tab) in visible_ids.iter().take(4).enumerate().skip(1) {
                if peek_id == Some(pane_tab.as_str()) || !dirty_tabs.contains(&pane_tab.as_str()) {
                    continue;
                }
                let (image, cursor) = self
                    .engine
                    .take_viewport_frame(pane_tab, &mut retired_images);
                let popup = self.engine.take_popup_frame(pane_tab, &mut retired_images);
                let viewport = match pane_index {
                    1 => &self.second_web_viewport,
                    2 => &self.third_web_viewport,
                    _ => &self.fourth_web_viewport,
                };
                viewport.update(cx, |viewport, cx| {
                    let mut changed = viewport.set_content(
                        pane_tab.clone(),
                        image,
                        cursor,
                        std::mem::take(&mut retired_images),
                    );
                    changed |= viewport.set_popup(popup);
                    if changed {
                        cx.notify();
                    }
                });
            }
        }
        if let Some(peek_id) = peek_id.filter(|id| dirty_tabs.contains(id)) {
            let (image, cursor) = self
                .engine
                .take_viewport_frame(peek_id, &mut retired_images);
            let popup = self.engine.take_popup_frame(peek_id, &mut retired_images);
            self.peek_web_viewport.update(cx, |viewport, cx| {
                let mut changed = viewport.set_content(
                    peek_id.to_owned(),
                    image,
                    cursor,
                    std::mem::take(&mut retired_images),
                );
                changed |= viewport.set_popup(popup);
                if changed {
                    cx.notify();
                }
            });
        }
    }
}
