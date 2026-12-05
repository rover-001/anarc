use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AppPage {
    Settings,
    Downloads,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    #[default]
    General,
    Appearance,
    Spaces,
    Search,
    Shortcuts,
    Downloads,
    Performance,
    Agents,
    Plugins,
    Privacy,
    Data,
    Advanced,
    About,
    Account,
    Projects,
    Models,
    Memory,
    ContextAwareness,
    Passwords,
    Routines,
    Channels,
    Developers,
    MiniPopup,
    Lasso,
    ArchivedChats,
}

impl SettingsSection {
    pub(crate) const ALL: [Self; 13] = [
        Self::General,
        Self::Appearance,
        Self::Spaces,
        Self::Search,
        Self::Shortcuts,
        Self::Downloads,
        Self::Performance,
        Self::Agents,
        Self::Plugins,
        Self::Privacy,
        Self::Data,
        Self::Advanced,
        Self::About,
    ];

    pub(crate) fn matches_search(self, query: &str) -> bool {
        let text = match self {
            Self::General => "general default page zoom startup new tab website",
            Self::Appearance => "appearance theme color sidebar font zoom layout",
            Self::Spaces => "spaces tabs profile pinned favorites folders split view workspace",
            Self::Search => "search commands engine google bing duckduckgo address bar suggestions",
            Self::Shortcuts => "shortcuts keyboard keybindings commands navigation",
            Self::Downloads => "downloads files saved open history",
            Self::Performance => "performance graphics gpu vulkan angle frame rate fps",
            Self::Agents => "ai agents agent access permissions local control",
            Self::Plugins => "plugins mcps extensions themes site styles keymaps",
            Self::Privacy => "privacy security shield ad blocker tracker cookies telemetry",
            Self::Data => "data history clear browsing profile storage folder",
            Self::Advanced => "advanced configuration local logs diagnostic",
            Self::About => "about anarc browser version operating system",
            Self::Account => "account sync profile sign in",
            Self::Projects => "projects workspaces",
            Self::Models => "models ai providers",
            Self::Memory => "memory ai remembered context",
            Self::ContextAwareness => "context awareness ai browsing",
            Self::Passwords => "passwords autofill credentials passkeys",
            Self::Routines => "routines automation schedules",
            Self::Channels => "channels messages",
            Self::Developers => "developers tools debugging",
            Self::MiniPopup => "mini popup floating window",
            Self::Lasso => "lasso selection capture",
            Self::ArchivedChats => "archived chats conversations",
        };
        query.split_whitespace().all(|word| text.contains(word))
    }

    pub(crate) fn slug(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Spaces => "spaces",
            Self::Search => "search",
            Self::Shortcuts => "shortcuts",
            Self::Downloads => "downloads",
            Self::Performance => "performance",
            Self::Agents => "agents",
            Self::Plugins => "plugins",
            Self::Privacy => "privacy",
            Self::Data => "data",
            Self::Advanced => "advanced",
            Self::About => "about",
            Self::Account => "account",
            Self::Projects => "projects",
            Self::Models => "models",
            Self::Memory => "memory",
            Self::ContextAwareness => "context-awareness",
            Self::Passwords => "passwords",
            Self::Routines => "routines",
            Self::Channels => "channels",
            Self::Developers => "developers",
            Self::MiniPopup => "mini-popup",
            Self::Lasso => "lasso",
            Self::ArchivedChats => "archived-chats",
        }
    }

    pub(crate) fn from_settings_url(url: &str) -> Option<Self> {
        let path = url.strip_prefix("anarc://settings")?;
        if !path.is_empty() && !path.starts_with(['/', '?', '#']) {
            return None;
        }
        let slug = path
            .trim_start_matches('/')
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        match slug {
            "" | "general" => Some(Self::General),
            "appearance" => Some(Self::Appearance),
            "spaces" => Some(Self::Spaces),
            "search" => Some(Self::Search),
            "shortcuts" => Some(Self::Shortcuts),
            "downloads" => Some(Self::Downloads),
            "performance" => Some(Self::Performance),
            "agents" => Some(Self::Agents),
            "plugins" => Some(Self::Plugins),
            "privacy" => Some(Self::Privacy),
            "data" => Some(Self::Data),
            "advanced" => Some(Self::Advanced),
            "about" => Some(Self::About),
            "account" => Some(Self::Account),
            "projects" => Some(Self::Projects),
            "models" => Some(Self::Models),
            "memory" => Some(Self::Memory),
            "context-awareness" => Some(Self::ContextAwareness),
            "passwords" => Some(Self::Passwords),
            "routines" => Some(Self::Routines),
            "channels" => Some(Self::Channels),
            "developers" => Some(Self::Developers),
            "mini-popup" => Some(Self::MiniPopup),
            "lasso" => Some(Self::Lasso),
            "archived-chats" => Some(Self::ArchivedChats),

            _ => None,
        }
    }
}

pub(super) struct PendingPluginReview {
    pub(super) review: crate::ui::plugin_manager::PluginReview,
    pub(super) source_path: std::path::PathBuf,
    pub(super) signer_public_key: Option<Vec<u8>>,
    pub(super) manifest_toml: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum SpaceModalMode {
    Create,
    Edit { space_id: String },
}

pub(super) struct SpaceModal {
    pub(super) mode: SpaceModalMode,
    pub(super) name_input: gpui_kit::Entity<InputState>,
    pub(super) _name_sub: gpui_kit::Subscription,
    pub(super) selected_icon: String,
    pub(super) theme_draft: Space,
}

#[derive(Clone, Debug)]
pub(super) struct OverlayTransition<T> {
    pub(super) last: Option<T>,
    pub(super) closing: Option<(T, u64)>,
    pub(super) serial: u64,
}

impl<T> Default for OverlayTransition<T> {
    fn default() -> Self {
        Self {
            last: None,
            closing: None,
            serial: 0,
        }
    }
}

#[derive(Clone)]
pub(super) struct SpaceContextMenu {
    pub(super) space_id: String,
}

#[derive(Clone)]
pub(super) struct SidebarContextMenu {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

#[derive(Clone)]
pub(super) struct ThemeEditor {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) selected_color: usize,
    pub(super) dragging: bool,
    pub(super) control: usize,
    pub(super) target_modal: bool,
    pub(super) grab_offset: (f32, f32),
    pub(super) pointer_position: Option<(usize, f32, f32)>,
    pub(super) panel_bounds: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    pub(super) bounds: std::rc::Rc<std::cell::Cell<[gpui_kit::Bounds<gpui_kit::Pixels>; 3]>>,
}

#[derive(Clone)]
pub(super) struct TabContextMenu {
    pub(super) tab_id: String,
    pub(super) is_split_group: bool,
    pub(super) showing_split_targets: bool,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

#[derive(Clone, Debug)]
pub(super) struct WebContextMenu {
    pub(super) tab_id: String,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) selection_text: Option<String>,
    pub(super) link_url: Option<String>,
    pub(super) image_url: Option<String>,
    /// Link or image URL under the pointer, used for "Save link as..." / "Save image as...".
    pub(super) download_url: Option<String>,
}

#[derive(Clone)]
pub(super) struct FolderContextMenu {
    pub(super) folder_id: String,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum FolderModalMode {
    Create { target_tab: Option<String> },
    Rename { folder_id: String },
}

pub(super) struct FolderModal {
    pub(super) mode: FolderModalMode,
    pub(super) name_input: gpui_kit::Entity<InputState>,
    pub(super) _name_sub: gpui_kit::Subscription,
    pub(super) anchor_x: f32,
    pub(super) anchor_y: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SidebarWidthTransition {
    pub(super) initial: gpui_kit::SpringState,
    pub(super) target: f32,
    pub(super) config: gpui_kit::SpringConfig,
    pub(super) started: Instant,
    pub(super) serial: u64,
}

impl SidebarWidthTransition {
    pub(super) fn state(&self) -> gpui_kit::SpringState {
        if ui::motion::reduced_motion() {
            return gpui_kit::SpringState {
                position: self.target,
                velocity: 0.0,
            };
        }
        self.config.step(
            self.initial,
            self.target,
            self.started.elapsed().as_secs_f32(),
        )
    }

    pub(super) fn width(&self) -> f32 {
        self.state().position.max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum NewTabSectionTab {
    #[default]
    Favorites,
    Recent,
}

pub(crate) struct Anarc {
    pub(super) spaces: Vec<Space>,
    pub(super) active_space: String,
    pub(super) sidebar_collapsed: bool,
    pub(super) sidebar_hovered: bool,
    pub(crate) kept_drag_hovered_tab: Option<String>,
    pub(crate) kept_drag_hover_after: bool,
    pub(crate) kept_drag_source_id: Option<String>,
    pub(crate) kept_section_drag_hovered: bool,
    pub(crate) folder_drag_source_id: Option<String>,
    pub(crate) folder_drag_hovered_id: Option<String>,
    pub(crate) folder_drag_hover_after: bool,
    pub(crate) space_drag_source_id: Option<String>,
    pub(super) sidebar_width: f32,
    pub(super) sidebar_resizing: bool,
    pub(super) sidebar_resize_tracker: ui::motion::VelocityTracker1D,
    pub(super) sidebar_width_transition: Option<SidebarWidthTransition>,
    pub(super) sidebar_transition_serial: u64,
    pub(super) theme_transition: Option<(visual::SpaceTheme, Instant, u64)>,
    pub(super) theme_transition_id: u64,
    pub(super) space_switch_transition:
        Option<(Space, space_switcher::SpaceSwitchState, Instant, u64)>,
    pub(super) space_switch_transition_id: u64,
    #[cfg(not(test))]
    pub(super) resize_drag: split_view::ResizeDrag,
    pub(super) address: gpui_kit::Entity<InputState>,
    pub(super) address_active_tab: Option<(String, String, String)>,
    pub(super) address_editing: bool,
    pub(super) reset_address_for_tab_change: bool,
    pub(super) find_input: gpui_kit::Entity<InputState>,
    pub(super) command_input: gpui_kit::Entity<InputState>,
    pub(super) settings_search: gpui_kit::Entity<InputState>,
    pub(super) new_tab_search: gpui_kit::Entity<InputState>,
    pub(super) new_tab_ask_mode: bool,
    pub(super) new_tab_section_tab: NewTabSectionTab,
    pub(super) command_palette_scroll: gpui_kit::UniformListScrollHandle,
    pub(super) sidebar_scroll: gpui_kit::ScrollHandle,
    pub(crate) browser_focus_handle: gpui_kit::FocusHandle,
    pub(super) _address_subscription: gpui_kit::Subscription,
    pub(super) _command_subscription: gpui_kit::Subscription,
    pub(super) _settings_search_subscription: gpui_kit::Subscription,
    pub(super) _new_tab_search_subscription: gpui_kit::Subscription,
    pub(super) show_find: bool,
    pub(super) show_command_palette: bool,
    pub(super) selected_command: usize,
    pub(super) suggestions: Vec<SuggestionItem>,
    pub(super) suggestion_snapshot: Vec<SuggestionItem>,
    pub(super) suggestions_were_visible: bool,
    pub(super) suggestion_closing: Option<(Vec<SuggestionItem>, u64)>,
    pub(super) suggestion_animation_serial: u64,
    pub(super) selected_suggestion: Option<usize>,
    pub(super) recent_searches: Vec<String>,
    pub(super) zoom_levels: std::collections::HashMap<String, f64>,
    #[cfg(not(test))]
    pub(super) active_zoom_target: Option<(String, String)>,
    pub(super) show_suggestions: bool,
    pub(crate) private_window: bool,
    pub(crate) engine: crate::engine::Engine,
    pub(super) web_viewport: gpui_kit::Entity<WebViewport>,
    pub(super) second_web_viewport: gpui_kit::Entity<WebViewport>,
    pub(super) third_web_viewport: gpui_kit::Entity<WebViewport>,
    pub(super) fourth_web_viewport: gpui_kit::Entity<WebViewport>,
    pub(crate) focused_pane: usize,
    pub(super) split_ratio: f32,
    pub(super) split_ratio_y: f32,
    pub(super) split_resizing: bool,
    pub(super) split_resizing_horizontal: bool,
    pub(super) space_modal: Option<SpaceModal>,
    pub(super) space_context_menu: Option<SpaceContextMenu>,
    pub(super) space_menu_transition: OverlayTransition<SpaceContextMenu>,
    pub(super) sidebar_context_menu: Option<SidebarContextMenu>,
    pub(super) sidebar_menu_transition: OverlayTransition<SidebarContextMenu>,
    pub(super) theme_editor: Option<ThemeEditor>,
    pub(super) theme_editor_transition: OverlayTransition<ThemeEditor>,
    pub(super) tab_context_menu: Option<TabContextMenu>,
    pub(super) tab_menu_transition: OverlayTransition<TabContextMenu>,
    pub(super) web_context_menu: Option<WebContextMenu>,
    pub(crate) pending_web_context_menu_pos: Option<(String, f32, f32)>,
    pub(super) folder_context_menu: Option<FolderContextMenu>,
    pub(super) folder_menu_transition: OverlayTransition<FolderContextMenu>,
    pub(super) folder_modal: Option<FolderModal>,
    pub(super) split_group_expanded: bool,
    pub(super) agent_group_expanded: bool,
    pub(super) watching_agent_tab: Option<String>,
    pub(crate) last_content_size: (i32, i32),
    /// (space id, tab id, when) of the tab just created via add_tab; only it plays the row entrance.
    pub(super) added_tab: Option<(String, String, Instant)>,
    /// When the split group was last expanded; member rows only animate right after that.
    pub(super) split_expanded_at: Option<Instant>,
    pub(super) recently_closed_tabs: Vec<(String, Tab)>,
    pub(super) closing_tab: Option<(String, Tab, usize, Instant, u64)>,
    pub(super) closing_tab_serial: u64,
    pub(crate) browser_focused: bool,
    pub(super) fullscreen_tab: Option<String>,
    pub(super) fullscreen_window_was_fullscreen: Option<bool>,
    pub(super) app_page: Option<AppPage>,
    pub(super) app_page_was_open: Option<AppPage>,
    pub(super) app_page_closing: Option<(AppPage, u64)>,
    pub(super) app_page_serial: u64,
    pub(super) command_palette_was_open: bool,
    pub(super) command_palette_closing: Option<u64>,
    pub(super) command_palette_serial: u64,
    pub(super) find_was_open: bool,
    pub(super) find_closing: Option<u64>,
    pub(super) find_serial: u64,
    pub(super) plugins_menu_open: bool,
    pub(super) downloads_bubble_open: bool,
    pub(super) downloads_bubble_was_open: bool,
    pub(super) downloads_bubble_closing: Option<u64>,
    pub(super) downloads_bubble_serial: u64,
    pub(super) dismissed_download_toast_id: Option<u32>,
    pub(crate) settings_section: SettingsSection,
    #[allow(dead_code)]
    pub(crate) last_spaces_mtime: std::sync::atomic::AtomicU64,
    pub(crate) last_shared_cookies_mtime: std::sync::atomic::AtomicU64,
    pub(crate) last_cookie_sync: std::time::Instant,
    /// Debounce state writes triggered by CEF title/URL updates; explicit user
    /// actions still persist synchronously via `save_state`.
    pub(crate) last_browser_state_save: std::time::Instant,
    pub(crate) deferred_browser_state_save: bool,
    pub(crate) last_lifecycle_check: std::time::Instant,
    // Live Share session state mirrored from the daemon's live-share-session.json.
    pub(crate) last_live_share_session_mtime: std::sync::atomic::AtomicU64,
    pub(crate) live_share_session_generation: u64,
    pub(crate) live_share_is_host: bool,
    pub(crate) live_share_space_id: String,
    pub(crate) pending_auth_recovery:
        std::collections::HashMap<String, (String, std::time::Instant)>,
    pub(super) preferences: crate::settings::BrowserPreferences,
    pub(super) plugins: crate::plugin::PluginHost,
    pub(super) panel_registry: crate::plugin::PanelRegistryHandle,
    pub(super) pending_plugin_review: Option<PendingPluginReview>,
    pub(super) plugin_action_error: Option<String>,
    /// Plugin ids whose description/details accordion is expanded.
    pub(crate) expanded_plugins: std::collections::HashSet<String>,
    #[cfg(not(test))]
    pub(super) cef_task_started: bool,
}

impl Anarc {
    /// Settings > Privacy and the first-run screen both route through the
    /// telemetry bridge; no UI code reads or writes the config file directly.
    pub(crate) fn decide_telemetry_consent(&self, consent: anarc_telemetry::config::ConsentState) {
        let notice = match crate::agent::telemetry::set_consent(consent) {
            Ok(()) => {
                crate::settings::set_cached_telemetry_consent(consent);
                None
            }
            Err(error) => Some(format!("Could not save privacy setting: {error}")),
        };
        crate::settings::set_telemetry_notice(notice);
    }

    pub(crate) fn reset_telemetry_install_id(&self) {
        let notice = match crate::agent::telemetry::reset_install_id() {
            Ok(()) => "Install ID reset.".to_owned(),
            Err(error) => format!("Could not reset install ID: {error}"),
        };
        crate::settings::set_telemetry_notice(Some(notice));
    }
}

impl Drop for Anarc {
    fn drop(&mut self) {
        self.plugins.emit(
            "app.quit",
            crate::plugin::EventMode::Parallel,
            crate::plugin::EventPayload::Empty,
        );
    }
}
