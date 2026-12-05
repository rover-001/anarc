fn zoom_file() -> std::path::PathBuf {
    crate::paths::data_dir().join("zoom.json")
}

use std::{
    collections::BTreeMap,
    io::Write,
    sync::{OnceLock, RwLock},
};

/// Transient UI state for Settings > Privacy. Consent and the install ID are
/// persisted only in the telemetry config; nothing here is sent anywhere. The
/// cached values keep per-frame UI renders off the filesystem.
#[derive(Clone, Debug, Default)]
struct TelemetryUiState {
    preview_visible: bool,
    preview_json: Option<String>,
    notice: Option<String>,
    consent: Option<anarc_telemetry::config::ConsentState>,
}

static TELEMETRY_UI: OnceLock<RwLock<TelemetryUiState>> = OnceLock::new();

fn telemetry_ui() -> &'static RwLock<TelemetryUiState> {
    TELEMETRY_UI.get_or_init(|| RwLock::new(TelemetryUiState::default()))
}

/// Consent is read once, then cached for the lifetime of the process. All
/// writes go through `decide_telemetry_consent`, which updates the cache.
pub(crate) fn telemetry_consent() -> anarc_telemetry::config::ConsentState {
    if let Ok(state) = telemetry_ui().read()
        && let Some(consent) = state.consent
    {
        return consent;
    }
    let consent = crate::agent::telemetry::consent_state();
    if let Ok(mut state) = telemetry_ui().write() {
        state.consent = Some(consent);
    }
    consent
}

pub(crate) fn set_cached_telemetry_consent(consent: anarc_telemetry::config::ConsentState) {
    if let Ok(mut state) = telemetry_ui().write() {
        state.consent = Some(consent);
    }
}

pub(crate) fn telemetry_preview_json() -> Option<String> {
    telemetry_ui()
        .read()
        .ok()
        .and_then(|state| state.preview_json.clone())
}

/// Captures the helper's exact JSON at the moment the user asks to see it, so
/// renders only display a cached string.
pub(crate) fn refresh_telemetry_preview() {
    let json = crate::agent::telemetry::preview_json();
    if let Ok(mut state) = telemetry_ui().write() {
        state.preview_json = Some(json);
        state.preview_visible = true;
    }
}

pub(crate) fn telemetry_preview_visible() -> bool {
    telemetry_ui()
        .read()
        .map(|state| state.preview_visible)
        .unwrap_or_default()
}

pub(crate) fn set_telemetry_preview_visible(visible: bool) {
    if let Ok(mut state) = telemetry_ui().write() {
        state.preview_visible = visible;
    }
}

pub(crate) fn telemetry_notice() -> Option<String> {
    telemetry_ui()
        .read()
        .ok()
        .and_then(|state| state.notice.clone())
}

pub(crate) fn set_telemetry_notice(notice: Option<String>) {
    if let Ok(mut state) = telemetry_ui().write() {
        state.notice = notice;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SearchEngine {
    #[default]
    Google,
    Bing,
    DuckDuckGo,
}

impl SearchEngine {
    fn id(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Bing => "bing",
            Self::DuckDuckGo => "duck_duck_go",
        }
    }

    pub(crate) fn search_url(self, encoded_query: &str) -> String {
        search_engine_registry()
            .read()
            .expect("search engine registry lock poisoned")
            .url(self.id(), encoded_query)
            .unwrap_or_else(|| builtin_search_url(self.id(), encoded_query))
    }
}

fn builtin_search_url(id: &str, encoded_query: &str) -> String {
    let template = match id {
        "google" => "https://www.google.com/search?q=%s",
        "bing" => "https://www.bing.com/search?q=%s",
        "duck_duck_go" => "https://duckduckgo.com/?q=%s",
        _ => "https://www.google.com/search?q=%s",
    };
    template.replace("%s", encoded_query)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchEngineDefinition {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) url_template: String,
    pub(crate) keyword: Option<String>,
}

/// Search-engine definitions are registry entries; the persisted enum remains
/// as the stable id for existing browser-preferences.json files.
#[derive(Clone, Debug, Default)]
pub(crate) struct SearchEngineRegistry {
    entries: BTreeMap<String, SearchEngineDefinition>,
    plugin_owners: BTreeMap<String, String>,
}

impl SearchEngineRegistry {
    #[cfg(test)]
    pub(crate) fn builtins() -> Self {
        let mut registry = Self::default();
        for definition in [
            SearchEngineDefinition {
                id: "google".into(),
                label: "Google".into(),
                url_template: "https://www.google.com/search?q=%s".into(),
                keyword: None,
            },
            SearchEngineDefinition {
                id: "bing".into(),
                label: "Bing".into(),
                url_template: "https://www.bing.com/search?q=%s".into(),
                keyword: None,
            },
            SearchEngineDefinition {
                id: "duck_duck_go".into(),
                label: "DuckDuckGo".into(),
                url_template: "https://duckduckgo.com/?q=%s".into(),
                keyword: None,
            },
        ] {
            registry.register(definition);
        }
        registry
    }

    #[cfg(test)]
    pub(crate) fn register(&mut self, definition: SearchEngineDefinition) {
        self.entries.insert(definition.id.clone(), definition);
    }

    pub(crate) fn register_owned(
        &mut self,
        owner: &str,
        definition: SearchEngineDefinition,
    ) -> Result<(), String> {
        if self.entries.contains_key(&definition.id) {
            return Err(format!(
                "search engine id is already registered: {}",
                definition.id
            ));
        }
        if definition.keyword.as_deref().is_some_and(|keyword| {
            let keyword = normalize_engine_keyword(keyword);
            self.entries.values().any(|entry| {
                entry.keyword.as_deref().is_some_and(|existing| {
                    normalize_engine_keyword(existing).eq_ignore_ascii_case(keyword)
                })
            })
        }) {
            return Err("search engine keyword is already registered".into());
        }
        self.plugin_owners
            .insert(definition.id.clone(), owner.to_owned());
        self.entries.insert(definition.id.clone(), definition);
        Ok(())
    }

    pub(crate) fn unregister_owner(&mut self, owner: &str) -> usize {
        let ids = self
            .plugin_owners
            .iter()
            .filter(|(_, registered)| registered.as_str() == owner)
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        for id in &ids {
            self.plugin_owners.remove(id);
            self.entries.remove(id);
        }
        ids.len()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&SearchEngineDefinition> {
        self.entries.get(id)
    }

    pub(crate) fn url(&self, id: &str, encoded_query: &str) -> Option<String> {
        let definition = self.get(id)?;
        Some(definition.url_template.replace("%s", encoded_query))
    }

    pub(crate) fn url_for_keyword(&self, keyword: &str, encoded_query: &str) -> Option<String> {
        let keyword = normalize_engine_keyword(keyword);
        let definition = self.entries.values().find(|entry| {
            entry.keyword.as_deref().is_some_and(|registered| {
                normalize_engine_keyword(registered).eq_ignore_ascii_case(keyword)
            })
        })?;
        Some(definition.url_template.replace("%s", encoded_query))
    }
}

fn normalize_engine_keyword(keyword: &str) -> &str {
    keyword.strip_prefix('!').unwrap_or(keyword)
}

fn search_engine_registry() -> &'static RwLock<SearchEngineRegistry> {
    static REGISTRY: OnceLock<RwLock<SearchEngineRegistry>> = OnceLock::new();
    // Built-in definitions are owned by `lumen.search-engines` so they can be
    // removed on disable. `SearchEngine::search_url` retains static fallbacks
    // for old preference values when that plugin is disabled.
    REGISTRY.get_or_init(|| RwLock::new(SearchEngineRegistry::default()))
}

#[cfg(test)]
pub(crate) fn custom_search_url(id: &str, encoded_query: &str) -> Option<String> {
    search_engine_registry().read().ok()?.url(id, encoded_query)
}

pub(crate) fn custom_search_url_for_keyword(keyword: &str, encoded_query: &str) -> Option<String> {
    search_engine_registry()
        .read()
        .ok()?
        .url_for_keyword(keyword, encoded_query)
}

pub(crate) fn register_owned_search_engine(
    owner: &str,
    definition: SearchEngineDefinition,
) -> Result<(), String> {
    search_engine_registry()
        .write()
        .map_err(|_| "search engine registry lock poisoned".to_string())?
        .register_owned(owner, definition)
}

pub(crate) fn unregister_owned_search_engines(owner: &str) -> usize {
    search_engine_registry()
        .write()
        .map(|mut registry| registry.unregister_owner(owner))
        .unwrap_or_default()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct BrowserPreferences {
    pub(crate) default_zoom_factor: f64,
    pub(crate) search_engine: SearchEngine,
    pub(crate) sidebar_mode: SidebarMode,
    #[serde(default)]
    pub(crate) new_tab_mode: NewTabMode,
    #[serde(default = "default_ad_blocker_enabled")]
    pub(crate) ad_blocker_enabled: bool,
    /// Removes CEF's display-refresh cap. Requires a restart to take effect
    /// because the compositor switches are applied at process startup.
    #[serde(default)]
    pub(crate) uncapped_fps: bool,
    /// Forces CEF's `--use-angle=vulkan` backend on non-NVIDIA GPUs. Requires
    /// a restart to take effect because ANGLE is selected at process startup.
    #[serde(default)]
    pub(crate) vulkan_angle: bool,
    /// Keeps failed/draft agent tabs in the Agent space during cleanup so the user can inspect them.
    #[serde(default)]
    pub(crate) keep_failed_agent_tabs: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SidebarMode {
    Hidden,
    #[default]
    Icons,
    Hover,
}

/// The first page of a newly opened regular tab. Private tabs keep their
/// native private start page, independent of this preference.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NewTabMode {
    #[default]
    Native,
    Blank,
    CustomUrl(String),
}

impl NewTabMode {
    pub(crate) fn validate(self) -> Result<Self, String> {
        if let Self::CustomUrl(raw) = self {
            let value = raw.trim();
            if value.len() > 2048 {
                return Err("New tab URL is too long".into());
            }
            let url =
                url::Url::parse(value).map_err(|_| "Enter a valid website URL".to_string())?;
            if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                return Err("New tab URL must use http or https".into());
            }
            if !url.username().is_empty() || url.password().is_some() {
                return Err("New tab URL cannot contain a username or password".into());
            }
            Ok(Self::CustomUrl(url.to_string()))
        } else {
            Ok(self)
        }
    }

    pub(crate) fn regular_tab_destination(&self) -> (&str, &str) {
        match self {
            Self::Native => ("New tab", "about:blank"),
            Self::Blank => ("Blank tab", "about:blank#anarc-blank"),
            Self::CustomUrl(url) => ("New tab", url),
        }
    }
}

fn default_ad_blocker_enabled() -> bool {
    true
}

impl Default for BrowserPreferences {
    fn default() -> Self {
        Self {
            default_zoom_factor: crate::ui::visual::DEFAULT_PAGE_ZOOM_FACTOR,
            search_engine: SearchEngine::Google,
            sidebar_mode: SidebarMode::Icons,
            new_tab_mode: NewTabMode::Native,
            ad_blocker_enabled: true,
            uncapped_fps: false,
            vulkan_angle: false,
            keep_failed_agent_tabs: false,
        }
    }
}

pub(crate) fn load_preferences() -> BrowserPreferences {
    let path = crate::paths::data_dir().join("browser-preferences.json");
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BrowserPreferences>(&bytes).ok())
        .map(|mut preferences| {
            if !preferences.default_zoom_factor.is_finite() {
                preferences.default_zoom_factor = crate::ui::visual::DEFAULT_PAGE_ZOOM_FACTOR;
            }
            preferences.default_zoom_factor = preferences.default_zoom_factor.clamp(0.25, 5.0);
            preferences.new_tab_mode = preferences.new_tab_mode.validate().unwrap_or_default();
            preferences
        })
        .unwrap_or_default()
}

pub(crate) fn save_preferences(preferences: &BrowserPreferences) {
    let path = crate::paths::data_dir().join("browser-preferences.json");
    if let Err(error) = save_preferences_to(&path, preferences) {
        eprintln!("[Settings] Failed to save {}: {error}", path.display());
    }
}

/// Write a complete new file before replacing the previous preferences. A
/// failed write leaves the last successfully saved preferences intact.
fn save_preferences_to(
    path: &std::path::Path,
    preferences: &BrowserPreferences,
) -> std::io::Result<()> {
    static NEXT_TEMP_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(preferences).map_err(std::io::Error::other)?;
    let temp_id = NEXT_TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp_path = path.with_extension(format!("json.{}.{}.tmp", std::process::id(), temp_id));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp_path, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result
}

pub(crate) fn load_zooms() -> std::collections::HashMap<String, f64> {
    std::fs::read_to_string(zoom_file())
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
}

pub(crate) fn save_zooms(zooms: &std::collections::HashMap<String, f64>) {
    let path = zoom_file();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(contents) = serde_json::to_vec_pretty(zooms) {
        let _ = std::fs::write(path, contents);
    }
}

pub(crate) fn url_host(url: &str) -> String {
    let Some((scheme, remainder)) = url.split_once("://") else {
        return String::new();
    };
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return String::new();
    }
    let authority = remainder
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let host = if authority.starts_with('[') {
        authority
            .find(']')
            .map(|end| &authority[..=end])
            .unwrap_or(authority)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if port.chars().all(|ch| ch.is_ascii_digit()) {
            host
        } else {
            authority
        }
    } else {
        authority
    };
    host.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_ui_preview_and_notice_are_transient_and_independent() {
        assert!(!telemetry_preview_visible());
        assert!(telemetry_notice().is_none());
        set_telemetry_preview_visible(true);
        set_telemetry_notice(Some("Install ID reset".into()));
        assert!(telemetry_preview_visible());
        assert_eq!(telemetry_notice().as_deref(), Some("Install ID reset"));
        set_telemetry_notice(None);
        set_telemetry_preview_visible(false);
        assert!(!telemetry_preview_visible());
        assert!(telemetry_notice().is_none());
    }

    #[test]
    fn zoom_is_keyed_by_site_host() {
        assert_eq!(url_host("https://Example.com/path?q=1"), "example.com");
        assert_eq!(url_host("http://example.com:8080/path"), "example.com");
        assert_eq!(
            url_host("https://user:pass@example.com/path"),
            "example.com"
        );
        assert_eq!(url_host("about:blank"), "");
        assert_eq!(url_host("lumen://welcome"), "");
    }

    #[test]
    fn ad_blocker_is_enabled_by_default_and_old_preferences_keep_it_enabled() {
        assert!(BrowserPreferences::default().ad_blocker_enabled);
        let old =
            serde_json::from_str::<BrowserPreferences>(r#"{"search_engine":"google"}"#).unwrap();
        assert!(old.ad_blocker_enabled);
    }

    #[test]
    fn uncapped_fps_defaults_to_off_even_for_legacy_preferences() {
        assert!(!BrowserPreferences::default().uncapped_fps);
        let old =
            serde_json::from_str::<BrowserPreferences>(r#"{"search_engine":"google"}"#).unwrap();
        assert!(!old.uncapped_fps);
        let enabled = serde_json::from_str::<BrowserPreferences>(r#"{"uncapped_fps":true}"#)
            .expect("uncapped_fps round-trips");
        assert!(enabled.uncapped_fps);
    }

    #[test]
    fn vulkan_angle_defaults_to_off_even_for_legacy_preferences() {
        assert!(!BrowserPreferences::default().vulkan_angle);
        let old =
            serde_json::from_str::<BrowserPreferences>(r#"{"search_engine":"google"}"#).unwrap();
        assert!(!old.vulkan_angle);
        let enabled = serde_json::from_str::<BrowserPreferences>(r#"{"vulkan_angle":true}"#)
            .expect("vulkan_angle round-trips");
        assert!(enabled.vulkan_angle);
    }

    #[test]
    fn new_tab_mode_preserves_legacy_default_and_rejects_unsafe_urls() {
        let old = serde_json::from_str::<BrowserPreferences>(r#"{"search_engine":"duck_duck_go"}"#)
            .unwrap();
        assert_eq!(old.new_tab_mode, NewTabMode::Native);
        assert_eq!(old.new_tab_mode.regular_tab_destination().1, "about:blank");

        let custom = NewTabMode::CustomUrl(" https://example.com/start ".into())
            .validate()
            .unwrap();
        assert_eq!(
            custom.regular_tab_destination().1,
            "https://example.com/start"
        );
        assert!(
            NewTabMode::CustomUrl("file:///home/user/secret".into())
                .validate()
                .is_err()
        );
        assert!(
            NewTabMode::CustomUrl("https://user:password@example.com".into())
                .validate()
                .is_err()
        );
        assert_eq!(
            serde_json::from_str::<NewTabMode>(&serde_json::to_string(&custom).unwrap()).unwrap(),
            custom
        );
    }

    #[test]
    fn legacy_search_engine_values_resolve_through_the_builtin_registry() {
        let registry = SearchEngineRegistry::builtins();
        for (engine, serialized, label, expected_url) in [
            (
                SearchEngine::Google,
                "google",
                "Google",
                "https://www.google.com/search?q=rust",
            ),
            (
                SearchEngine::Bing,
                "bing",
                "Bing",
                "https://www.bing.com/search?q=rust",
            ),
            (
                SearchEngine::DuckDuckGo,
                "duck_duck_go",
                "DuckDuckGo",
                "https://duckduckgo.com/?q=rust",
            ),
        ] {
            assert_eq!(
                serde_json::to_string(&engine).unwrap(),
                format!("\"{serialized}\"")
            );
            let definition = registry.get(serialized).unwrap();
            assert_eq!(definition.label, label);
            assert_eq!(engine.search_url("rust"), expected_url);
            let saved = format!(r#"{{"search_engine":"{serialized}"}}"#);
            assert_eq!(
                serde_json::from_str::<BrowserPreferences>(&saved)
                    .unwrap()
                    .search_engine,
                engine
            );
        }
    }

    #[test]
    fn registry_accepts_additional_template_entries() {
        let mut registry = SearchEngineRegistry::builtins();
        registry.register(SearchEngineDefinition {
            id: "github".into(),
            label: "GitHub".into(),
            url_template: "https://github.com/search?q=%s".into(),
            keyword: Some("!gh".into()),
        });
        assert_eq!(
            registry.url("github", "tabs%20rust").as_deref(),
            Some("https://github.com/search?q=tabs%20rust")
        );
        assert_eq!(
            registry.get("github").unwrap().keyword.as_deref(),
            Some("!gh")
        );
    }

    #[test]
    fn pack_search_engine_registration_is_owner_scoped_and_disposable() {
        let id = format!("pack-test-{}", std::process::id());
        let owner = "example.test-pack";
        register_owned_search_engine(
            owner,
            SearchEngineDefinition {
                id: id.clone(),
                label: "Test Pack Search".into(),
                url_template: "https://example.test/?q=%s".into(),
                keyword: Some("!test".into()),
            },
        )
        .unwrap();
        assert_eq!(
            custom_search_url(&id, "hello").as_deref(),
            Some("https://example.test/?q=hello")
        );
        assert_eq!(unregister_owned_search_engines("another.pack"), 0);
        assert!(custom_search_url(&id, "hello").is_some());
        assert_eq!(unregister_owned_search_engines(owner), 1);
        assert!(custom_search_url(&id, "hello").is_none());
    }
}
