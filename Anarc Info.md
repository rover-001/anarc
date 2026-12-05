# Anarc Info

> An overview of **Anarc**, based on the project documentation and source tree.

## What Anarc is

Anarc is a keyboard-first desktop web browser for Linux and Windows. It combines a Rust interface built with GPUI Kit, Chromium through CEF, organized browsing workspaces, and local controls that let AI agents operate the visible browser. The package version in this checkout is **0.1.5**.

The project website is [anarc.pages.dev](https://anarc.pages.dev), and the source repository is [rover-001/anarc](https://github.com/rover-001/anarc).

## Main sections and features

| Section | What it offers |
| --- | --- |
| **Spaces and sidebar** | Separate workspaces with their own colors, folders, unified pinned/favorite tabs, and isolated browser profiles. Context menus are available for spaces, folders, and tabs. The sidebar can be hidden. |
| **Tabs and browsing** | Multiple tabs, recently closed tab reopening, back/forward navigation, reload, page zoom, page search, address-bar search, and private browsing. Trackpad pinch-to-zoom is supported. |
| **Split view** | Up to four tabs in a 2×2 layout, draggable dividers, pane focus controls, and sidebar-tab drag and drop to split, extend, or replace panes. |
| **Command palette** | Keyboard access to tab switching, history search, and browser commands. |
| **Shield** | Built-in ad and tracker blocking using compatible filter lists and cosmetic hiding, YouTube ad-overlay removal, and eligible HTTP-to-HTTPS upgrades. Shield can be toggled globally or for the active tab. |
| **Reader mode** | A distraction-free view of supported articles and pages. |
| **Bookmarks and history** | Bookmark import from Chrome, Chromium, Brave, and Edge; local history used by search and suggestions. |
| **Downloads** | Toolbar bubble for recent files, a full downloads page, active-download badge, progress toasts, and dragging a download onto a webpage to upload it. |
| **Settings** | **General**, **Appearance**, **Privacy**, **Shortcuts**, and **Plugins** sections. These include search-engine selection, display and sidebar options, telemetry consent and preview, an in-app shortcut reference, and plugin management. |
| **Plugins** | Theme, site-style, search-engine, and extension packs. Optional sandboxed WebAssembly plugins require the `wasm-plugins` build feature. Packages can be signed and verified with Ed25519. Shipped examples include a theme, YouTube style, Vim-style keymap, and search pack. |
| **Agent control** | A local `anarc-ctl` CLI and MCP server let agents inspect pages, find elements, act on tabs and pages, read content, capture screenshots, and upload files. Sensitive actions pass through a policy gate. |

The interface also includes spring-based motion with reduced-motion support and display-refresh-synced off-screen rendering. Windows has native window controls. Settings > General has an optional uncapped frame-rate mode that requires a restart.

## Agent-control surfaces

Anarc ships the browser binary `anarc` and the control binary `anarc-ctl`. On Linux, the CLI connects through a local Unix socket; on Windows, it uses a loopback endpoint protected by a per-user token. The browser-control MCP server runs with `anarc-ctl mcp`.

Common commands:

```sh
anarc-ctl doctor                    # Diagnose the local control connection
anarc-ctl tabs                      # List tabs and spaces
anarc-ctl see                       # Index interactable page elements
anarc-ctl read page text            # Read page content
anarc-ctl find "submit button"      # Locate an element
anarc-ctl do 'click @b3; key Enter' # Perform actions
anarc-ctl shot                      # Capture a screenshot
anarc-ctl status                    # Check control status
```

The browser MCP tools include `see`, `do`, `read`, `find`, `shot`, `tabs`, `tab`, `upload`, `doctor`, `status`, `pause`, `resume`, and `update`. The action language supports keyboard chords, typed text, file uploads, drag and drop, and tab operations. Typed element references and semantic recovery help actions continue when a page changes. Agent access can be restricted through navigation and sensitive-intent policy checks. Up to nine isolated browser instances are supported.

A separate [plugin-authoring MCP server](tools/anarc-mcp/README.md) exposes `anarc_plugin_*` tools, with `lumen_*` compatibility aliases, for creating, validating, building, installing, toggling, and packaging plugins, plus querying spaces and history.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+L` | Focus address bar |
| `Ctrl+K` | Open command palette |
| `Ctrl+T` / `Ctrl+W` | Open / close a tab |
| `Ctrl+Shift+T` | Reopen a closed tab |
| `Ctrl+1` … `Ctrl+9` | Jump to a tab; `9` selects the last |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle tabs |
| `Ctrl+Shift+S` / `Ctrl+Shift+W` | Enter or extend / exit split view |
| `Ctrl+Alt+←` / `→` | Focus a split pane |
| `Alt+←` / `→` | Back / forward |
| `Ctrl+R` / `Ctrl+Shift+R` | Reload / hard reload |
| `Ctrl+F` | Find on page |
| `Ctrl+S` | Toggle sidebar |
| `Ctrl+Alt+R` | Toggle reader mode |
| `Ctrl+=` / `-` / `0` | Zoom in / out / reset |
| `Ctrl+Shift+B` | Toggle Shield for active tab |
| `Ctrl+Shift+N` | Toggle private browsing |

## Platforms and installation

- **Linux:** Supported from source. The installer builds the application, installs the CEF runtime, and creates a desktop launcher. XWayland is needed on Wayland desktops. Run `./install.sh` after installing the build dependencies listed in the [README](README.md#linux). The Linux installer also provides an update utility; automatic updates are optional.
- **Windows:** Supported from source using Rust's MSVC target, Visual Studio C++ build tools, CMake, and Ninja. Build with `cargo build --locked --release`; keep the generated CEF runtime files beside `anarc.exe`.
- **macOS:** No native supported build or installer yet. An x86_64 Linux VM or dual boot is the documented route.

There are no prebuilt binaries described in the current README. For complete dependency lists, codec details, update and rollback commands, and experimental cross-build instructions, see [Installation](README.md#installation).

## Data, privacy, and configuration

Spaces and plugin configuration default to `~/.config/anarc` (`ANARC_CONFIG_DIR`). Browser preferences, history, and per-space CEF profiles default to `~/.local/share/anarc` (`ANARC_DATA_DIR`). Both paths can be changed to use a separate test profile.

Agent-control telemetry is opt-in and off by default. Settings > Privacy contains consent controls and a preview of the data that would be sent. It can also be disabled with `--no-telemetry` or `ANARC_TELEMETRY=0`. The telemetry design uses daily, bucketed usage counts and excludes URLs, page content, prompts, and agent output. The exact schema and local files are documented in [TELEMETRY.md](TELEMETRY.md).

## Project structure

| Path | Responsibility |
| --- | --- |
| [`src/app`](src/app) | Application state, actions, browser shell, and UI integration |
| [`src/ui`](src/ui) | Sidebar, split view, command palette, settings pages, and other interface components |
| [`src/engine`](src/engine) | CEF browser integration, input, and rendering |
| [`src/agent`](src/agent) | Agent protocol, action execution, observation, policy, and local server |
| [`src/model`](src/model) | Space, tab, and sidebar models |
| [`src/shield`](src/shield) | Ad blocking and HTTPS upgrade behavior |
| [`src/plugin`](src/plugin) | Plugin loading and runtime |
| [`tools/anarc-mcp`](tools/anarc-mcp) | Plugin-authoring MCP tools |
| [`plugins`](plugins) | Included plugin packs |

The [README](README.md) is the primary setup and usage guide; [CHANGELOG.md](CHANGELOG.md) records notable changes.
