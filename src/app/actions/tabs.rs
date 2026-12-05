use super::super::*;
use super::seed_pinned_destination;

/// Compact a split after one of its panes closes. Returns the new split (or
/// `None` when fewer than two panes remain), the adjusted focus index and the
/// pane tab that should become active.
fn split_after_close(
    split: &Option<SplitPair>,
    focused_pane: usize,
    tab_id: &str,
) -> Option<(Option<SplitPair>, usize, Option<String>)> {
    let pair = split.as_ref()?;
    let closed_index = pair.panes().iter().position(|id| *id == tab_id)?;
    let remaining_ids = pair.panes_without(tab_id);
    let last_focused = remaining_ids.len().saturating_sub(1);
    let focused = focused_pane.min(pair.pane_count() - 1);
    let next_focused = if focused > closed_index {
        focused - 1
    } else {
        focused.min(last_focused)
    }
    .min(last_focused);
    let activated = remaining_ids.get(next_focused).cloned();
    Some((
        SplitPair::from_panes(&remaining_ids),
        next_focused,
        activated,
    ))
}

impl Anarc {
    pub(crate) fn open_tab_context_menu(
        &mut self,
        tab_id: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        self.tab_context_menu = Some(super::super::TabContextMenu {
            tab_id,
            is_split_group: false,
            showing_split_targets: false,
            x,
            y,
            width,
            height,
        });
    }

    pub(crate) fn activate_tab_in_active_space(&mut self, tab_id: &str) {
        self.watching_agent_tab = None;
        self.close_app_page();
        self.plugins_menu_open = false;
        self.tab_context_menu = None;
        self.space_context_menu = None;
        self.folder_context_menu = None;
        self.web_context_menu = None;
        self.theme_editor = None;
        self.show_suggestions = false;
        self.selected_suggestion = None;
        let mut target_nav = None;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
        {
            let was_already_active = space.active.as_deref() == Some(tab_id);
            if let Some(tab) = space.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                seed_pinned_destination(tab);
                if was_already_active
                    && tab.is_pinned()
                    && let Some(pinned_url) = tab.pinned_url.clone()
                    && tab.url != pinned_url
                {
                    tab.url = pinned_url.clone();
                    if let Some(pinned_title) = tab.pinned_title.clone() {
                        tab.title = pinned_title;
                    }
                    target_nav = Some(pinned_url);
                }
            }
            if !was_already_active {
                space.active = Some(tab_id.to_owned());
                let _ = space;
                self.emit_plugin_text("tab.activated", tab_id.to_owned());
            }
        }
        if let Some(pane_index) = self
            .stored_split_pair()
            .and_then(|pair| pair.panes().iter().position(|id| *id == tab_id))
        {
            self.focused_pane = pane_index;
        }
        if let Some(section) = self
            .active_space()
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| SettingsSection::from_settings_url(&tab.url))
        {
            self.settings_section = section;
        }
        if let Some(url) = target_nav {
            self.engine.navigate(tab_id, &url);
            self.save_state();
        }
    }

    pub(crate) fn reset_tab_to_pinned_url(&mut self, tab_id: &str) {
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            && let Some(tab) = space.tabs.iter_mut().find(|tab| tab.id == tab_id)
            && let Some(pinned_url) = tab.pinned_url.clone()
        {
            tab.url = pinned_url.clone();
            if let Some(pinned_title) = tab.pinned_title.clone() {
                tab.title = pinned_title;
            }
            self.engine.navigate(tab_id, &pinned_url);
            self.save_state();
        }
    }

    /// Favorites and pins are the same kept-tab section. `favorite_tab` is kept
    /// as an alias of `pin_tab` for the agent/CLI/MCP surface.
    pub(crate) fn favorite_tab(&mut self, tab_id: &str, favorite: bool) {
        self.set_tab_kept(tab_id, favorite);
    }

    /// Pins (or unpins) a tab in the single kept-tab section at the top of the
    /// sidebar. Both `pinned` and `favorite` are written so the alias never
    /// diverges in saved state.
    pub(crate) fn pin_tab(&mut self, tab_id: &str, pinned: bool) {
        self.set_tab_kept(tab_id, pinned);
    }

    pub(crate) fn pin_split_group(&mut self, pinned: bool) {
        let Some(pair) = self.stored_split_pair() else {
            return;
        };
        for pane_id in pair.panes() {
            self.set_tab_kept(pane_id, pinned);
        }
    }

    pub(in crate::app) fn is_split_group_pinned(&self) -> bool {
        let Some(pair) = self.stored_split_pair() else {
            return false;
        };
        let space = self.active_space();
        pair.panes().into_iter().all(|id| {
            space
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .is_some_and(|tab| tab.is_pinned())
        })
    }

    fn set_tab_kept(&mut self, tab_id: &str, kept: bool) {
        let mut changed = false;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            && let Some(tab) = space.tabs.iter_mut().find(|tab| tab.id == tab_id)
        {
            tab.set_pinned(kept);
            if kept {
                tab.folder = None;
                if tab.pinned_url.is_none() {
                    tab.pinned_url = Some(tab.url.clone());
                }
                if tab.pinned_title.is_none() && !tab.title.is_empty() {
                    tab.pinned_title = Some(tab.title.clone());
                }
            } else {
                tab.pinned_url = None;
                tab.pinned_title = None;
                tab.kept_group = None;
            }
            changed = true;
        }
        if changed {
            self.save_state();
        }
    }

    /// Drag targets decide the shape: dropping on a box body joins its group,
    /// dropping on the lower strip gives the tab its own full-width row.
    pub(crate) fn set_kept_group(&mut self, tab_id: &str, group: Option<String>) {
        let mut changed = false;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            && let Some(tab) = space.tabs.iter_mut().find(|tab| tab.id == tab_id)
            && tab.kept_group != group
        {
            tab.kept_group = group;
            changed = true;
        }
        if changed {
            self.save_state();
        }
    }

    /// Dragging a tab out of the kept/folder section and dropping it on the
    /// regular tab list returns it to the plain section.
    pub(crate) fn clear_tab_section(&mut self, tab_id: &str) {
        let mut changed = false;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            && let Some(tab) = space.tabs.iter_mut().find(|tab| tab.id == tab_id)
            && (tab.is_pinned() || tab.folder.is_some())
        {
            tab.set_pinned(false);
            tab.pinned_url = None;
            tab.pinned_title = None;
            tab.folder = None;
            tab.kept_group = None;
            changed = true;
        }
        if changed {
            self.save_state();
        }
    }
    pub(crate) fn reorder_tab_relative(&mut self, tab_id: &str, target_id: &str, after: bool) {
        if tab_id == target_id {
            return;
        }
        let mut changed = false;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
        {
            let section = |id: &str| {
                space
                    .tabs
                    .iter()
                    .find(|tab| tab.id == id)
                    .map(|tab| (tab.is_pinned(), tab.folder.clone()))
            };
            if section(tab_id).is_none() || section(tab_id) != section(target_id) {
                return;
            }
            let Some(source_index) = space.tabs.iter().position(|tab| tab.id == tab_id) else {
                return;
            };
            let moving = space.tabs.remove(source_index);
            let Some(target_index) = space.tabs.iter().position(|tab| tab.id == target_id) else {
                space.tabs.insert(source_index, moving);
                return;
            };
            let destination = if after {
                target_index + 1
            } else {
                target_index
            };
            changed = destination != source_index;
            space.tabs.insert(destination, moving);
        }
        if changed {
            self.save_state();
        }
    }
    pub(in crate::app) fn move_tab_to_end(&mut self, tab_id: &str) {
        let mut changed = false;
        if let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            && let Some(index) = space.tabs.iter().position(|tab| tab.id == tab_id)
        {
            let tab = space.tabs.remove(index);
            space.tabs.push(tab);
            changed = index + 1 != space.tabs.len();
        }
        if changed {
            self.save_state();
        }
    }
    pub(crate) fn drop_tab_in_target_section(
        &mut self,
        tab_id: &str,
        target_id: &str,
        after: bool,
    ) {
        self.kept_drag_source_id = None;
        self.kept_drag_hovered_tab = None;
        self.kept_drag_hover_after = false;
        self.kept_section_drag_hovered = false;
        let target_section = self
            .active_space()
            .tabs
            .iter()
            .find(|tab| tab.id == target_id)
            .map(|tab| (tab.is_pinned(), tab.folder.clone(), tab.kept_group.clone()));
        let Some((kept, folder, group)) = target_section else {
            return;
        };
        if let Some(folder_id) = folder {
            self.move_tab_to_folder(tab_id, &folder_id);
        } else if kept {
            self.pin_tab(tab_id, true);
            // Body drop: join the target's box group (creating one if needed).
            // Lower-strip drop: keep the tab in its own full-width row.
            let joined_group = if after {
                None
            } else {
                Some(group.unwrap_or_else(|| target_id.to_owned()))
            };
            self.set_kept_group(tab_id, joined_group.clone());
            if let Some(group) = joined_group {
                self.set_kept_group(target_id, Some(group));
            }
        } else {
            self.clear_tab_section(tab_id);
        }
        self.reorder_tab_relative(tab_id, target_id, after);
    }

    /// Drop a kept tab onto the hover-expanded before/after slot beside `anchor`.
    ///
    /// A slot beside an ungrouped tab must create a two-tab group: using the
    /// anchor's id as the group key joins both tabs. Previously the slot only
    /// set the dragged tab's group to `None`, so the first group could never be
    /// formed (adding a third tab worked because existing groups carry an id).
    pub(crate) fn drop_kept_tab_in_slot(
        &mut self,
        tab_id: &str,
        anchor: &str,
        group: Option<String>,
        after: bool,
    ) {
        self.kept_drag_source_id = None;
        self.kept_drag_hovered_tab = None;
        self.kept_drag_hover_after = false;
        self.kept_section_drag_hovered = false;
        self.pin_tab(tab_id, true);
        let joined_group = group.or_else(|| Some(anchor.to_owned()));
        self.set_kept_group(tab_id, joined_group.clone());
        self.set_kept_group(anchor, joined_group);
        self.reorder_tab_relative(tab_id, anchor, after);
    }
    pub(crate) fn agent_space(&self) -> Option<&Space> {
        self.spaces.iter().find(|s| s.is_agent_space())
    }

    pub(crate) fn ensure_agent_space(&mut self) -> &mut Space {
        if let Some(pos) = self.spaces.iter().position(|s| s.is_agent_space()) {
            return &mut self.spaces[pos];
        }
        let mut space = Space::new(crate::model::AGENT_SPACE_ID, "Agent", "cpu", 0x9aa6ff);
        space.is_agent = true;
        self.spaces.push(space);
        self.spaces.last_mut().expect("agent space just pushed")
    }

    /// Opens a background tab inside the isolated Agent space without switching
    /// workspaces, stealing focus, or modifying the user's active tab.
    pub(crate) fn add_background_agent_tab(
        &mut self,
        url: Option<&str>,
        task_id: Option<&str>,
    ) -> String {
        crate::agent::telemetry::telemetry()
            .counters
            .note_tab_opened();
        let mut index = 1usize;
        let id = loop {
            let candidate = format!("agent-tab-{index}");
            let taken = self
                .spaces
                .iter()
                .any(|s| s.tabs.iter().any(|t| t.id == candidate));
            if !taken {
                break candidate;
            }
            index += 1;
        };
        let target_url = url
            .filter(|u| !u.trim().is_empty())
            .unwrap_or("about:blank");
        let title = if target_url == "about:blank" {
            "Agent tab".to_owned()
        } else {
            title_for_url(target_url)
        };
        let mut tab = Tab::new(&id, title, target_url);
        tab.owner = crate::model::TabOwner::Agent;
        tab.task_id = task_id.map(str::to_owned);
        {
            let agent = self.ensure_agent_space();
            agent.tabs.push(tab);
            if agent.active.is_none() {
                agent.active = Some(id.clone());
            }
        }
        if !self.engine.has_browser(&id) && !self.engine.agent_browser_pending(&id) {
            let profile_space_id = self.active_space.clone();
            let (width, height) = self.last_content_size;
            let zoom = self.zoom_level_for_url(target_url);
            let _ = self.engine.ensure_browser(
                &profile_space_id,
                &id,
                target_url,
                width.max(1),
                height.max(1),
                0xFFFFFFFF,
                zoom,
                false,
            );
        }
        if url.is_some() {
            self.engine.navigate(&id, target_url);
        }
        self.emit_plugin_text("tab.created", id.clone());
        id
    }

    /// Closes ephemeral agent tabs (optionally scoped to `task_id`).
    /// Returns `(closed_count, kept_count)`.
    pub(crate) fn cleanup_agent_space(
        &mut self,
        task_id: Option<&str>,
        keep_failed_override: Option<bool>,
    ) -> (usize, usize) {
        let keep_failed = keep_failed_override.unwrap_or(self.preferences.keep_failed_agent_tabs);
        let Some(pos) = self.spaces.iter().position(|s| s.is_agent_space()) else {
            return (0, 0);
        };
        let mut to_close = Vec::new();
        let mut kept_count = 0usize;
        for tab in &self.spaces[pos].tabs {
            let matches_task = task_id.is_none_or(|tid| tab.task_id.as_deref() == Some(tid));
            if !matches_task {
                continue;
            }
            if keep_failed && tab.agent_failed {
                kept_count += 1;
            } else {
                to_close.push(tab.id.clone());
            }
        }
        let closed_count = to_close.len();
        for tab_id in &to_close {
            self.close_tab_by_id(tab_id);
        }
        (closed_count, kept_count)
    }

    pub(crate) fn mark_agent_tab_failed(&mut self, tab_id: &str, failed: bool) -> bool {
        for space in &mut self.spaces {
            if let Some(tab) = space.tabs.iter_mut().find(|t| t.id == tab_id) {
                tab.agent_failed = failed;
                return true;
            }
        }
        false
    }

    pub(crate) fn add_tab(&mut self) {
        let incognito = self.is_tab_incognito(self.active_tab_id());
        self.add_tab_with_privacy(incognito);
    }

    pub(crate) fn set_new_tab_mode(
        &mut self,
        mode: crate::settings::NewTabMode,
    ) -> Result<(), String> {
        self.preferences.new_tab_mode = mode.validate()?;
        self.plugins
            .service(crate::plugin::SETTINGS)
            .expect("core settings service is mounted")
            .save_preferences(&self.preferences);
        Ok(())
    }

    pub(crate) fn open_settings_tab(&mut self, section: SettingsSection) {
        self.settings_section = section;
        if self.app_page.is_some() {
            self.close_app_page();
        }
        self.plugins_menu_open = false;
        if let Some(existing_id) = self
            .active_space()
            .tabs
            .iter()
            .find(|tab| SettingsSection::from_settings_url(&tab.url).is_some())
            .map(|tab| tab.id.clone())
        {
            self.activate_tab_in_active_space(&existing_id);
            self.set_settings_section(section);
            return;
        }
        self.add_tab_with_privacy(false);
        let new_id = self.active_tab_id().to_owned();
        if let Some(space) = self.spaces.iter_mut().find(|s| s.id == self.active_space)
            && let Some(tab) = space.tabs.iter_mut().find(|t| t.id == new_id)
        {
            tab.title = "Settings".to_owned();
            tab.url = format!("anarc://settings/{}", section.slug());
        }
        self.save_state();
    }

    pub(crate) fn add_tab_in_folder(&mut self, folder_id: &str) {
        let incognito = self.is_tab_incognito(self.active_tab_id());
        self.add_tab_with_privacy(incognito);
        let new_id = self.active_tab_id().to_owned();
        self.move_tab_to_folder(&new_id, folder_id);
    }

    fn add_tab_with_privacy(&mut self, incognito: bool) {
        let incognito = incognito || self.private_window;
        self.watching_agent_tab = None;
        crate::agent::telemetry::telemetry()
            .counters
            .note_tab_opened();
        self.close_app_page();
        self.plugins_menu_open = false;
        self.tab_context_menu = None;
        self.space_context_menu = None;
        self.folder_context_menu = None;
        self.web_context_menu = None;
        self.theme_editor = None;
        self.show_suggestions = false;
        self.address_editing = false;
        self.reset_address_for_tab_change = true;
        let space = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
            .expect("active space must exist");
        let id = next_tab_id(space);
        let (title, url) = if incognito {
            ("Private tab", "about:blank")
        } else {
            self.preferences.new_tab_mode.regular_tab_destination()
        };
        let mut tab = Tab::new(&id, title, url);
        tab.incognito = incognito;
        space.tabs.push(tab);
        space.active = Some(id.clone());
        self.added_tab = Some((self.active_space.clone(), id, Instant::now()));
        self.sidebar_scroll.scroll_to_bottom();
        self.emit_plugin_text("tab.created", self.active_tab_id().to_owned());
        self.save_state();
    }

    /// Open an independent off-the-record browser process, preserving this window.
    pub(crate) fn toggle_incognito(&mut self) {
        #[cfg(not(test))]
        match std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .env("ANARC_PRIVATE_WINDOW", "1")
                .spawn()
        }) {
            Ok(_) => {}
            Err(error) => eprintln!("Could not open private window: {error}"),
        }
    }
    pub(crate) fn close_active_tab(&mut self) {
        self.show_suggestions = false;
        self.address_editing = false;
        self.reset_address_for_tab_change = true;
        let active_id = self.focused_tab_id().to_owned();
        if active_id.is_empty() {
            return;
        }
        let is_kept = self
            .active_space()
            .tabs
            .iter()
            .find(|tab| tab.id == active_id)
            .is_some_and(|tab| tab.is_kept());

        if is_kept {
            self.unload_kept_tab(&active_id);
        } else {
            self.close_tab_by_id(&active_id);
        }
    }
    pub(crate) fn close_tab_by_id(&mut self, tab_id: &str) -> bool {
        // Folder tabs are kept entries: every close path (sidebar, shortcut,
        // agent/CLI) unloads them instead of deleting the sidebar row.
        let is_folder_tab = self
            .spaces
            .iter()
            .find(|space| space.tabs.iter().any(|tab| tab.id == tab_id))
            .and_then(|space| space.tabs.iter().find(|tab| tab.id == tab_id))
            .is_some_and(|tab| tab.folder.is_some());
        if is_folder_tab {
            self.unload_kept_tab(tab_id);
            return true;
        }
        let private_window = self.private_window;
        let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.tabs.iter().any(|tab| tab.id == tab_id))
        else {
            return false;
        };
        let Some(index) = space.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        let was_active = space.active.as_deref() == Some(tab_id);
        let closing_space_id = space.id.clone();
        let is_agent_space = space.is_agent_space();
        let closing_snapshot = space.tabs[index].clone();
        let closed_tab_id = closing_snapshot.id.clone();
        let is_active_space = space.id == self.active_space;
        let split_fallback = split_after_close(&space.split, self.focused_pane, tab_id).map(
            |(remaining_split, next_focused, fallback)| {
                if is_active_space {
                    self.focused_pane = next_focused;
                }
                space.split = remaining_split;
                fallback
            },
        );
        self.engine.close_browser(tab_id);
        let closed = space.tabs.remove(index);
        if !is_agent_space {
            self.recently_closed_tabs.push((space.id.clone(), closed));
            const MAX_RECENTLY_CLOSED: usize = 25;
            if self.recently_closed_tabs.len() > MAX_RECENTLY_CLOSED {
                let excess = self.recently_closed_tabs.len() - MAX_RECENTLY_CLOSED;
                self.recently_closed_tabs.drain(..excess);
            }
        }
        let mut activated_new_tab = None;
        let mut spawned_fallback_tab = false;
        if is_agent_space {
            if space.tabs.is_empty() {
                space.active = None;
            } else if was_active {
                space.active = space.tabs.last().map(|t| t.id.clone());
            }
        } else if space.tabs.is_empty() {
            let id = next_tab_id(space);
            space.tabs.push(private_blank_tab(&id, private_window));
            space.active = Some(id.clone());
            activated_new_tab = Some(id);
            spawned_fallback_tab = true;
        } else if let Some(act) = split_fallback.flatten() {
            space.active = Some(act.clone());
            activated_new_tab = Some(act);
        } else if was_active {
            // Closing a regular tab should never open a favorite or pinned page.
            // Kept tabs stay unloaded unless the user selects them, so keep a
            // regular tab active even when it is the last regular tab.
            let next_regular = (index..space.tabs.len())
                .chain((0..index.min(space.tabs.len())).rev())
                .find_map(|candidate| {
                    let tab = &space.tabs[candidate];
                    (!tab.is_pinned() && tab.folder.is_none()).then(|| tab.id.clone())
                });
            if let Some(next_regular) = next_regular {
                space.active = Some(next_regular.clone());
                activated_new_tab = Some(next_regular);
            } else {
                let id = next_tab_id(space);
                space.tabs.push(private_blank_tab(&id, private_window));
                space.active = Some(id.clone());
                activated_new_tab = Some(id);
                spawned_fallback_tab = true;
            }
        }
        let is_empty_tab = closing_snapshot.url == "about:blank"
            || closing_snapshot.url == "lumen://welcome"
            || closing_snapshot.url.trim().is_empty();
        if !is_empty_tab || !spawned_fallback_tab {
            self.closing_tab_serial = self.closing_tab_serial.wrapping_add(1);
            self.closing_tab = Some((
                closing_space_id.clone(),
                closing_snapshot,
                index,
                Instant::now(),
                self.closing_tab_serial,
            ));
        } else {
            self.closing_tab = None;
        }
        if is_agent_space {
            self.spaces
                .retain(|s| !s.is_agent_space() || !s.tabs.is_empty());
        }
        if self.watching_agent_tab.as_deref() == Some(closed_tab_id.as_str()) {
            self.watching_agent_tab = None;
            self.reset_address_for_tab_change = true;
        }
        self.emit_plugin_text("tab.closed", closed_tab_id);
        if is_active_space && let Some(act) = activated_new_tab {
            self.activate_tab_in_active_space(&act);
        }
        self.save_state();
        true
    }
    pub(crate) fn close_section_tab(&mut self, tab_id: &str) {
        let is_kept_page = self
            .active_space()
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .is_some_and(|tab| tab.is_kept());
        if is_kept_page {
            self.unload_kept_tab(tab_id);
        } else {
            self.close_tab_by_id(tab_id);
        }
    }
    pub(in crate::app) fn unload_kept_tab(&mut self, tab_id: &str) {
        let private_window = self.private_window;
        let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.tabs.iter().any(|tab| tab.id == tab_id))
        else {
            return;
        };
        let Some(index) = space.tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let folder_id = space.tabs[index].folder.clone();
        if folder_id.is_none() && !space.tabs[index].is_pinned() {
            return;
        }

        let space_id = space.id.clone();
        let is_active_space = space_id == self.active_space;
        let was_active = space.active.as_deref() == Some(tab_id);
        let split_fallback = split_after_close(
            &space.split,
            if is_active_space {
                self.focused_pane
            } else {
                0
            },
            tab_id,
        )
        .map(|(remaining_split, next_focused, fallback)| {
            if is_active_space {
                self.focused_pane = next_focused;
            }
            space.split = remaining_split;
            fallback
        });
        self.engine.close_browser(tab_id);
        space.tabs[index].state = TabState::Discarded;
        if space.tabs[index].is_pinned() {
            seed_pinned_destination(&mut space.tabs[index]);
            if let Some(pinned_url) = space.tabs[index].pinned_url.clone() {
                space.tabs[index].url = pinned_url;
            }
            if let Some(pinned_title) = space.tabs[index].pinned_title.clone() {
                space.tabs[index].title = pinned_title;
            }
        }

        // Keep the folder expanded so its unloaded tab stays visible instead
        // of looking like it was removed from the sidebar.
        if let Some(folder_id) = folder_id
            && let Some(folder) = space
                .folders
                .iter_mut()
                .find(|folder| folder.id == folder_id)
        {
            folder.expanded = true;
        }

        if was_active {
            let next_active = split_fallback
                .flatten()
                .filter(|other| other != tab_id)
                // A remaining pane is the natural focus target even when its
                // tab has not been loaded yet, but never reactivate a pinned
                // page: that would reopen it on the next render.
                .filter(|other| {
                    space
                        .tabs
                        .iter()
                        .any(|tab| tab.id == *other && !tab.is_pinned())
                })
                // Unloading a pinned tab must never activate another pinned
                // page: doing so reopens it on the next render and cascades
                // into more tabs when Ctrl+W is pressed repeatedly. Prefer a
                // live regular tab, then an existing blank tab, then create
                // one new blank tab.
                .or_else(|| {
                    space
                        .tabs
                        .iter()
                        .find(|tab| {
                            tab.id != tab_id
                                && tab.state != TabState::Discarded
                                && !tab.is_pinned()
                                && tab.folder.is_none()
                        })
                        .map(|tab| tab.id.clone())
                })
                .or_else(|| {
                    space
                        .tabs
                        .iter()
                        .find(|tab| {
                            tab.id != tab_id
                                && tab.folder.is_none()
                                && (tab.url == "about:blank" || tab.url == "lumen://welcome")
                        })
                        .map(|tab| tab.id.clone())
                });
            space.active = next_active.or_else(|| {
                let id = next_tab_id(space);
                space.tabs.push(private_blank_tab(&id, private_window));
                Some(id)
            });
        }
        self.save_state();
    }
    pub(crate) fn split_tabs(&mut self, first: &str, second: &str) -> bool {
        if !crate::plugins::split_view_enabled() {
            return false;
        }
        if first == second
            || !self.active_space().tabs.iter().any(|tab| tab.id == first)
            || !self.active_space().tabs.iter().any(|tab| tab.id == second)
        {
            return false;
        }
        let space = self.active_space_mut();
        if let Some(mut pair) = space.split.clone() {
            if pair.is_quad() {
                return false;
            }
            if pair.panes().contains(&first) || pair.panes().contains(&second) {
                return false;
            }
            if pair.third.is_some() {
                // Three panes already: only the free quadrant can be filled.
                pair.fourth = Some(second.to_owned());
                space.split = Some(pair);
            } else {
                let extra = space
                    .tabs
                    .iter()
                    .map(|tab| tab.id.clone())
                    .find(|id| !pair.panes().contains(&id.as_str()) && id != second);
                let Some(extra) = extra else {
                    return false;
                };
                pair.third = Some(second.to_owned());
                pair.fourth = Some(extra);
                space.split = Some(pair);
            }
        } else {
            space.split = Some(SplitPair::new(first.to_owned(), second.to_owned()));
        }
        self.focused_pane = 0;
        self.split_ratio = 0.5;
        self.split_ratio_y = 0.5;
        crate::agent::telemetry::note_plugin_invoked("lumen.split-view");
        self.save_state();
        true
    }
    /// Drop a sidebar tab onto a content pane. With no split this creates a
    /// two-pane split with the dropped tab in the target pane; an existing
    /// split grows to the 2x2 grid, and a full grid replaces that pane.
    pub(crate) fn drop_tab_into_pane(&mut self, tab_id: &str, pane_index: usize) {
        if !crate::plugins::split_view_enabled() {
            return;
        }
        let space = self.active_space();
        if !space
            .tabs
            .iter()
            .any(|tab| tab.id == tab_id && tab.url != "about:blank" && !tab.url.is_empty())
        {
            return;
        }
        let active = space.active.clone().unwrap_or_default();
        let Some(mut pair) = space.split.clone() else {
            if tab_id == active {
                return;
            }
            let new_pair = if pane_index == 0 {
                SplitPair::new(tab_id.to_owned(), active.clone())
            } else {
                SplitPair::new(active.clone(), tab_id.to_owned())
            };
            self.active_space_mut().split = Some(new_pair);
            self.focused_pane = pane_index.min(1);
            self.split_ratio = 0.5;
            self.split_ratio_y = 0.5;
            self.save_state();
            return;
        };
        if let Some(existing) = pair.panes().iter().position(|id| *id == tab_id) {
            self.set_focused_pane(existing);
            return;
        }
        if pair.is_quad() {
            match pane_index {
                0 => pair.first = tab_id.to_owned(),
                1 => pair.second = tab_id.to_owned(),
                2 => pair.third = Some(tab_id.to_owned()),
                _ => pair.fourth = Some(tab_id.to_owned()),
            }
            self.active_space_mut().split = Some(pair);
            self.set_focused_pane(pane_index);
            self.save_state();
            return;
        }
        if pair.third.is_some() {
            // Three-pane layout has one free quadrant (the bottom-right pane).
            pair.fourth = Some(tab_id.to_owned());
            self.active_space_mut().split = Some(pair);
            self.set_focused_pane(3);
            self.save_state();
            return;
        }
        // The free quadrant gets a fresh blank tab. Reusing an existing tab
        // here silently pulls in unrelated pages (for example a pinned inbox).
        let private_window = self.private_window;
        let space = self.active_space_mut();
        let blank_id = next_tab_id(space);
        space.tabs.push(private_blank_tab(&blank_id, private_window));
        let (third, fourth) = if pane_index == 0 {
            (tab_id.to_owned(), blank_id)
        } else {
            (blank_id, tab_id.to_owned())
        };
        pair.third = Some(third);
        pair.fourth = Some(fourth);
        self.active_space_mut().split = Some(pair);
        self.focused_pane = pane_index.min(3);
        self.split_ratio_y = 0.5;
        self.save_state();
    }

    pub(in crate::app) fn choose_split_target(&mut self, target_id: &str) -> bool {
        let Some(menu) = self.tab_context_menu.as_ref() else {
            return false;
        };
        if !menu.showing_split_targets {
            return false;
        }
        let first_id = menu.tab_id.clone();
        let split = self.split_tabs(&first_id, target_id);
        if split {
            self.tab_context_menu = None;
        }
        split
    }
    pub(in crate::app) fn duplicate_tab(&mut self, tab_id: &str) {
        let Some(space) = self
            .spaces
            .iter_mut()
            .find(|space| space.id == self.active_space)
        else {
            return;
        };
        let Some(source) = space.tabs.iter().find(|tab| tab.id == tab_id).cloned() else {
            return;
        };
        let id = next_tab_id(space);
        let mut duplicate = source;
        duplicate.id = id.clone();
        duplicate.state = TabState::Discarded;
        space.tabs.push(duplicate);
        space.active = Some(id.clone());
        let active_space = self.active_space.clone();
        self.added_tab = Some((active_space, id, Instant::now()));
        self.tab_context_menu = None;
        self.save_state();
    }
    pub(crate) fn reopen_closed_tab(&mut self) {
        let Some((space_id, tab)) = self.recently_closed_tabs.pop() else {
            return;
        };
        if let Some(space) = self.spaces.iter_mut().find(|space| space.id == space_id) {
            let id = if space.tabs.iter().any(|existing| existing.id == tab.id) {
                next_tab_id(space)
            } else {
                tab.id.clone()
            };
            let mut tab = tab;
            tab.id = id.clone();
            space.tabs.push(tab);
            space.active = Some(id.clone());
            let _ = space;
            self.added_tab = Some((space_id.clone(), id, Instant::now()));
            self.activate_space(&space_id);
        }
        self.save_state();
    }
    /// Opens a live background agent tab in the main viewport without switching
    /// workspaces or pulling the tab into the user's space.
    pub(in crate::app) fn watch_agent_tab(&mut self, tab_id: &str) {
        if self.watching_agent_tab.as_deref() == Some(tab_id) {
            self.watching_agent_tab = None;
            self.reset_address_for_tab_change = true;
            return;
        }
        let exists = self
            .agent_space()
            .is_some_and(|s| s.tabs.iter().any(|t| t.id == tab_id));
        if !exists {
            return;
        }
        self.close_app_page();
        self.watching_agent_tab = Some(tab_id.to_owned());
        self.reset_address_for_tab_change = true;
    }

    /// Opens a URL in a new tab in `space_id`, optionally reusing an existing
    /// CEF `browser_id` (for sign-in/OAuth popups that keep `window.opener`).
    fn open_url_in_new_tab(
        &mut self,
        space_id: &str,
        url: String,
        existing_browser_id: Option<String>,
    ) {
        let incognito = self.is_tab_incognito(self.active_tab_id());
        let Some(space) = self.spaces.iter_mut().find(|space| space.id == space_id) else {
            if let Some(browser_id) = existing_browser_id {
                self.engine.close_browser(&browser_id);
            }
            return;
        };
        if let Some(ref browser_id) = existing_browser_id
            && space.tabs.iter().any(|tab| tab.id == *browser_id)
        {
            space.active = Some(browser_id.clone());
            let _ = space;
            if self.active_space != space_id {
                self.activate_space(space_id);
            }
            return;
        }
        let (id, state) = match existing_browser_id {
            Some(browser_id) => (browser_id, TabState::Live),
            None => (next_tab_id(space), TabState::Discarded),
        };
        let mut tab = Tab::new(&id, title_for_url(&url), url);
        tab.state = state;
        tab.incognito = incognito;
        space.tabs.push(tab);
        space.active = Some(id.clone());
        let _ = space;

        crate::agent::telemetry::telemetry()
            .counters
            .note_tab_opened();
        self.watching_agent_tab = None;
        self.close_app_page();
        self.plugins_menu_open = false;
        self.tab_context_menu = None;
        self.space_context_menu = None;
        self.folder_context_menu = None;
        self.web_context_menu = None;
        self.theme_editor = None;
        self.show_suggestions = false;
        self.address_editing = false;
        self.reset_address_for_tab_change = true;
        self.added_tab = Some((space_id.to_owned(), id.clone(), Instant::now()));
        if self.active_space != space_id {
            self.activate_space(space_id);
        }
        self.sidebar_scroll.scroll_to_bottom();
        self.emit_plugin_text("tab.created", id);
        self.save_state();
    }

    /// Links or scripts that request a new tab open normally as a tab in the space.
    pub(in crate::app) fn open_popup_tab(&mut self, space_id: &str, url: String) {
        let url = match self
            .plugins
            .emit(
                "popup.before",
                crate::plugin::EventMode::Bail,
                crate::plugin::EventPayload::Text(url.clone()),
            )
            .into_iter()
            .next()
        {
            Some(crate::plugin::EventPayload::Flag(true)) => return,
            Some(crate::plugin::EventPayload::Text(redirected)) => redirected,
            _ => url,
        };
        self.open_url_in_new_tab(space_id, url, None);
    }

    /// Opens a window CEF created for the page (sign-in and OAuth popups) as a
    /// normal tab while preserving its `browser_id` and `window.opener`.
    pub(in crate::app) fn show_popup_window(
        &mut self,
        space_id: &str,
        url: String,
        browser_id: String,
    ) {
        self.open_url_in_new_tab(space_id, url, Some(browser_id));
    }
}

pub(in crate::app) fn title_for_url(url: &str) -> String {
    crate::shield::url_host(url).unwrap_or_else(|| url.to_owned())
}

fn private_blank_tab(id: &str, private_window: bool) -> Tab {
    let mut tab = Tab::new(id, if private_window { "Private tab" } else { "New tab" }, "about:blank");
    tab.incognito = private_window;
    tab
}
