# Settings implementation record

This document records behavior verified in the Anarc source tree. A visible control is listed as implemented only when it calls a working application or engine path. Future services are deliberately absent from the UI.

## Status terms

- **Integrated**: Existing behavior is reachable from Settings and uses its existing persistence or engine path.
- **Implemented**: New behavior and its execution path are complete.
- **Partial**: Some requested operations work; the missing operations are named.
- **Gated**: No working control is exposed.
- **Engine limit**: CEF or platform integration needed before the control can be enforced.
- **Future infrastructure**: Requires a service or secure storage system Anarc does not currently have.

## Current architecture

The native settings view is rendered by `src/ui/app_pages.rs` inside the existing browser shell. Its colors come from the active space through `src/ui/visual.rs`; the browser sidebar remains separate. Thirteen implemented page routes are grouped into Personal, Browser, Intelligence, Security & Data, and System. Account & Sync and Passwords & Autofill stay hidden because their backing services do not exist.

`SettingsSection` owns the route slugs and local search terms in `src/app/state.rs`. `anarc://settings` still resolves to General, and `anarc://settings/<slug>` resolves to a supported section in `src/app/render/shell/content.rs`. Section clicks update the current settings tab URL via `src/app/actions/mod.rs`; opening Settings reuses an existing settings tab through `src/app/actions/tabs.rs`. The separate settings sidebar scrolls independently from page content. Its native `InputState` filters page matches locally, and Enter selects the first matching page. Search does not yet index individual rows or scroll/focus an exact control. Nested paths currently resolve to their parent page without a distinct management screen. Back/forward history between sections is not implemented.

`BrowserPreferences` in `src/settings.rs` persists to `browser-preferences.json` under `paths::data_dir()`. Saving now writes and syncs a temporary file before atomically replacing the existing file; a write error leaves the previous file intact and is logged. `#[serde(default)]` preserves older preference files, and load validates the zoom range. Per-site zoom is in `zoom.json`; spaces, tabs and folders are in the existing state persistence path; plugin selection is in `plugins.toml`; telemetry consent is in `telemetry.json`. `src/paths.rs` preserves `ANARC_CONFIG_DIR`, `ANARC_DATA_DIR`, and CEF profile paths. These stores are separate existing authorities for distinct domains. There is no general global → space → website preference resolver or versioned settings registry yet.

## Feature inventory

| Page | Feature | Status and actual behavior |
| --- | --- | --- |
| General | Default browser | Gated. No system registration or status check. |
| General | Startup and session restoration | Partial. Saved spaces and tabs are restored by the existing app state flow; startup modes and managed startup pages are unavailable. |
| General | New tab experience | Partial. Native new tab exists; blank/custom URL preferences are unavailable. |
| General | Language, spell check, notifications, PiP, screenshots, reader preferences | Gated. Do not expose until each preference reaches the browser engine. |
| General | Accessibility | Partial. Reduced motion currently follows `ANARC_REDUCED_MOTION=1` in `src/ui/motion.rs`; no system preference integration or persisted scale, contrast, or keyboard navigation preference. |
| Appearance | Space theme editor and appearance | Integrated. The existing per-space color/theme editor is reachable from Settings and updates the native theme. Global light/dark/system, installed theme picker, and restore defaults need dedicated controls. |
| Appearance | Sidebar mode | Integrated. Hidden, icons, and hover modes use `BrowserPreferences`. Other sidebar customization remains unavailable. |
| Appearance | Page zoom | Integrated. General and Appearance share the same zoom action and browser preference. In Settings it changes the default zoom; on a website it changes and saves that site's level. Web font controls are unavailable. |
| Appearance | Toolbar, layout, effects | Gated. Only implemented browser controls should be offered. |
| Spaces & Tabs | Space management | Partial. A Settings action opens the existing Create Space dialog. Edit name/icon/theme, reorder, and delete remain available from the browser sidebar. Default space, safe duplication, and profile storage management are unavailable. |
| Spaces & Tabs | Isolated profiles | Integrated at engine level. `src/paths.rs` and CEF request contexts isolate space data; detailed storage/cookie management UI is unavailable. |
| Spaces & Tabs | Pinned tabs, favorites, folders | Integrated at browser level. A Settings action returns to the current space for sidebar management. `Tab::is_pinned` treats the legacy pinned/favorite flags as one kept-tab concept. A dedicated Settings management UI is unavailable. |
| Spaces & Tabs | Tab behavior, archive, split defaults, saved sessions, smart routing | Partial. Tab restore/reopen and split view already work; the requested preferences and archive/routing managers are unavailable. |
| Search & Commands | Default search engine | Integrated. Settings selects Google, Bing or DuckDuckGo and persists the choice in `BrowserPreferences`. |
| Search & Commands | Plugin search engines and keywords | Partial. Search engine packs register URL templates and keywords; user editing and site-search management are unavailable. |
| Search & Commands | Suggestions and command palette | Partial. Address suggestions and palette already search supported browser data; preference controls and custom aliases are unavailable. |
| Shortcuts | Existing keybindings | Integrated as display only. `src/plugin/core.rs`, `src/app/actions/shortcuts.rs`, and `src/app/render/shell/input.rs` are the runtime sources. |
| Shortcuts | Edit, record, conflict detection, reset, import/export | Gated. Current runtime key dispatch is not an editable keymap registry. |
| Downloads | History and active downloads | Integrated. The Settings action opens the existing Downloads page; downloads persist through `src/persist.rs`. |
| Downloads | Directory, per-space directories, prompts, notifications, file handling | Partial. Engine chooses a platform download location; preference management is unavailable. Downloaded files are never automatically executed by Settings. |
| Performance | Frame rate and Vulkan ANGLE | Integrated. Both controls moved to Performance, persist through `BrowserPreferences`, and require restart because CEF reads switches at startup. The UI states that restart is needed but has no restart action or pending-change indicator. |
| Performance | Memory, energy, hardware acceleration, diagnostics | Gated. No safe suspension policy or trustworthy process metrics UI. |
| AI & Agents | Agent access | Implemented. The Settings toggle enables/disables the actual `anarc.agent` plugin. New installs default to disabled. Existing installs with a valid saved `spaces.json` state and no explicit agent choice receive a one-time persisted `enabled = true` choice, preserving legacy access. Explicit `true` and `false` choices are unchanged. This is a global gate, not granular authorization. |
| AI & Agents | Pause/resume and policy | Partial. Runtime pause/resume and navigation/intent policy exist in `src/agent`; no complete per-agent, per-space, or per-action permission UI or durable activity log. |
| AI & Agents | Private browsing and credentials | Private tabs are denied by default in agent request dispatch and DSL tab, space, and split actions. Agent tab and diagnostic listings omit private tabs. There is no private-access override or credential store. |
| Plugins & MCPs | Plugin manager | Integrated. Install/review, enable/disable, remove, and reload use existing plugin host and signature/permission checks. Build feature gates still apply. |
| Plugins & MCPs | MCP status and capability configuration | Partial. Local CLI/MCP tools exist in `tools/anarc-mcp`; Settings lacks a complete connection manager. |
| Plugins & MCPs | Connected apps, marketplace, automatic updates | Future infrastructure. No connected app or marketplace service. |
| Privacy & Security | Shield | Integrated. Global ad/tracker control and active-tab Shield action use the existing engine and shield paths. Filter-list and exception management UI is unavailable. |
| Privacy & Security | Site permissions, cookies, website data | Engine limit. CEF permission callbacks and storage APIs need enforceable policy and inspection paths before controls can be shown. |
| Privacy & Security | Private browsing | Integrated at browser level. Private tabs use off-the-record request contexts and are excluded from saved spaces; settings for retention are unavailable. |
| Privacy & Security | Telemetry | Integrated. Consent is opt-in, preview and install-ID reset exist, and `--no-telemetry` / `ANARC_TELEMETRY=0` override sending. |
| Passwords & Autofill | Credentials, payment methods, passkeys | Gated; future secure platform storage and CEF integration. No plaintext credential preferences. |
| Data Management | History and search data | Partial. A Settings action presents a destructive confirmation dialog before clearing browser history and recent searches. Time range, category, and space selection are unavailable. |
| Data Management | Import | Partial. Existing `--import chrome|chromium|brave|edge|all` imports bookmarks and history visits from Chromium-family profiles as a CLI operation; there is no Settings import flow. |
| Data Management | Data directory | Integrated. Settings opens the actual browser data directory using the supported platform opener. Storage totals and selective deletion are unavailable. |
| Data Management | Export, backups, restore, resets, storage dashboard | Gated. No validated archive schema or preview/rollback flow. |
| Account & Sync | Accounts and synchronization | Gated; future authentication and sync infrastructure. Anarc remains usable without an account. |
| Advanced | Developer tools and local diagnostics | Partial. Settings opens the actual configuration directory. Browser devtools and local agent CLI/MCP already exist elsewhere; Settings controls for proxy, DNS, logs, and recovery are unavailable. |
| About Anarc | Version, engine, updates, links, licenses | Partial. Settings displays the build's `CARGO_PKG_VERSION` and OS name. CEF version, links, licenses, and updater integration are unavailable. |

## Implementation and migration rules

- Preserve the legacy `anarc://settings` entry point and all existing saved preference keys.
- The agent default migration runs only when a prior valid spaces state was loaded and `plugins.toml` loaded successfully. It saves `plugins."anarc.agent".enabled = true` only if no explicit choice exists. New installations remain opt-in, and an explicit choice always wins.
- Keep global preferences in the existing browser preference file; keep site zoom, space state, plugin config, and telemetry in their established stores until a real migration can preserve every value.
- Use serde defaults and validated reads for additive fields. Never rewrite a user file merely because a field is absent.
- Enforce agent permissions in `src/agent` and plugin permissions in `src/plugin`, before exposing new security controls in Settings.
- Private-tab denial covers the local agent socket and `anarc-ctl` because both dispatch through `src/agent`. The plugin development MCP reads `spaces.json`, whose persisted snapshot excludes private tabs. This is a global deny; per-agent identity and grants remain future work.
- A settings route must resolve locally; sending it to CEF as a website is not a successful deep link.
- MCP or CLI controls must mirror any new browser action exposed through agent control.

## Modified files and verification

Settings-specific changes: `src/ui/app_pages.rs` (13-page native navigation and controls), `src/app/state.rs` (route and search metadata), `src/app/actions/mod.rs` (search input and route updates), `src/app/actions/tabs.rs` (settings tab reuse), `src/app/render/shell/content.rs` (local route rendering), `src/settings.rs` (atomic preference save), and `src/agent/plugin/mod.rs` (opt-in agent default). Existing settings actions and theme code remain in `src/app/actions/navigation.rs`, `src/app/actions/spaces.rs`, `src/ui/visual.rs`, and `src/ui/plugin_manager.rs`.

Post-change `cargo test --bin anarc --no-default-features` compiled and ran: **294 passed, 4 failed**. The four failures also occurred in the pre-change run: `download_toast_and_button_active_when_downloading`, `new_tab_inner_section_renders_and_submits_search_and_ask`, `split_tabs_and_group_can_be_dragged_to_pin`, and `core_palette_and_shortcut_registrations_match_the_baseline_snapshot`. This full run predates the clear-history confirmation edit.

Latest focused `cargo test --bin anarc --no-default-features settings` passed **13/13**, including GPUI settings-search interaction and plugin navigation tests. Latest `cargo check --bin anarc --bin anarc-ctl --no-default-features` passed, with two existing `src/ui/visual.rs` dead-code warnings. The clear-history confirmation compiles under this check; its dialog interaction has not been separately exercised.

Still unverified: full interactive settings persistence and deep-link flows, light/dark/system appearance at multiple window sizes, Linux/Windows platform parity, and representative MCP tool calls. An unrun check is not a pass.
