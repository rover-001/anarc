use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use std::collections::HashSet;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::{
    AnimationExt as _, Context, FontWeight, StatefulInteractiveElement, assets::IconName,
    component::Icon, div, prelude::*, px, rems, rgb,
};

use crate::app::SettingsSection;
use crate::app::{Anarc, AppPage};
use crate::engine::DownloadRecord;
use crate::settings::{SearchEngine, SidebarMode};
use crate::ui::visual::{self, SpaceTheme, UI_SCALE};

#[allow(clippy::too_many_arguments)] // Settings receives the current page state and its controls.
pub fn render(
    page: AppPage,
    theme: SpaceTheme,
    downloads: Vec<DownloadRecord>,
    page_zoom: f64,
    ad_blocker_enabled: bool,
    uncapped_fps: bool,
    vulkan_angle: bool,
    has_web_site: bool,
    settings_section: SettingsSection,
    settings_search: gpui_kit::Entity<InputState>,
    search_engine: SearchEngine,
    sidebar_mode: SidebarMode,
    active_space_color: u32,
    plugin_rows: Vec<crate::plugin::PluginRow>,
    pending_plugin_review: Option<crate::ui::plugin_manager::PluginReview>,
    plugin_action_error: Option<String>,
    expanded_plugins: HashSet<String>,
    settings_content_width: f32,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    if page == AppPage::Settings {
        return settings_content(
            theme,
            page_zoom,
            ad_blocker_enabled,
            uncapped_fps,
            vulkan_angle,
            has_web_site,
            settings_section,
            settings_search,
            search_engine,
            sidebar_mode,
            active_space_color,
            plugin_rows,
            pending_plugin_review,
            plugin_action_error,
            expanded_plugins,
            settings_content_width,
            cx,
        );
    }

    let (title, icon) = ("Downloads", IconName::Download);
    let content = downloads_content(downloads, theme, cx);
    let palette = visual::settings_palette(theme);

    div()
        .id("app-page")
        .size_full()
        .flex()
        .flex_col()
        .font_family("Inter")
        .bg(rgb(palette.page))
        .text_color(rgb(palette.text))
        .rounded(px(visual::active_card_radius()))
        .overflow_hidden()
        .child(
            div()
                .w_full()
                .h(px(56.0 * UI_SCALE))
                .px_5()
                .border_b_1()
                .border_color(rgb(palette.divider))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(visual::anarc_logo().map_or_else(
                            || Icon::new(icon).into_any_element(),
                            |logo| {
                                div()
                                    .size(px(22.0 * UI_SCALE))
                                    .flex_shrink_0()
                                    .child(gpui_kit::img(logo).size_full())
                                    .into_any_element()
                            },
                        ))
                        .child(if page == AppPage::Settings {
                            "Anarc Settings"
                        } else {
                            title
                        }),
                )
                .child(
                    div()
                        .id("close-app-page")
                        .size(px(30.0 * UI_SCALE))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(theme.muted))
                        .cursor_pointer()
                        .active(|style| style.opacity(0.88))
                        .hover(move |style| {
                            style
                                .bg(crate::ui::visual::translucent_surface(
                                    theme.surface_hover,
                                    0x40,
                                ))
                                .text_color(rgb(theme.text))
                        })
                        .child(Icon::new(IconName::X))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_app_page();
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .id("app-page-scroll")
                .flex_1()
                .w_full()
                .overflow_y_scroll()
                .child(content),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)] // Keep the settings page data and GPUI action context explicit.
fn settings_content(
    theme: SpaceTheme,
    page_zoom: f64,
    ad_blocker_enabled: bool,
    uncapped_fps: bool,
    vulkan_angle: bool,
    has_web_site: bool,
    selected_section: SettingsSection,
    settings_search: gpui_kit::Entity<InputState>,
    search_engine: SearchEngine,
    sidebar_mode: SidebarMode,
    _active_space_color: u32,
    plugin_rows: Vec<crate::plugin::PluginRow>,
    pending_plugin_review: Option<crate::ui::plugin_manager::PluginReview>,
    plugin_action_error: Option<String>,
    expanded_plugins: HashSet<String>,
    settings_content_width: f32,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    let palette = visual::settings_palette(theme);
    let query = settings_search.read(cx).value().trim().to_ascii_lowercase();
    type SettingsNavItem = (SettingsSection, &'static str, IconName);
    type SettingsNavGroup = (&'static str, &'static [SettingsNavItem]);
    let nav_groups: &[SettingsNavGroup] = &[
        (
            "Personal",
            &[
                (SettingsSection::General, "General", IconName::Settings),
                (SettingsSection::Appearance, "Appearance", IconName::Palette),
            ],
        ),
        (
            "Browser",
            &[
                (SettingsSection::Spaces, "Spaces & Tabs", IconName::Folder),
                (
                    SettingsSection::Search,
                    "Search & Commands",
                    IconName::Search,
                ),
                (SettingsSection::Shortcuts, "Shortcuts", IconName::Zap),
                (SettingsSection::Downloads, "Downloads", IconName::Download),
                (
                    SettingsSection::Performance,
                    "Performance",
                    IconName::Settings,
                ),
            ],
        ),
        (
            "Intelligence",
            &[
                (SettingsSection::Agents, "AI & Agents", IconName::Sparkles),
                (SettingsSection::Plugins, "Plugins & MCPs", IconName::Puzzle),
            ],
        ),
        (
            "Security & Data",
            &[
                (
                    SettingsSection::Privacy,
                    "Privacy & Security",
                    IconName::Shield,
                ),
                (SettingsSection::Data, "Data Management", IconName::Folder),
            ],
        ),
        (
            "System",
            &[
                (SettingsSection::Advanced, "Advanced", IconName::Settings),
                (SettingsSection::About, "About Anarc", IconName::Info),
            ],
        ),
    ];
    let mut nav_list = div().flex().flex_col().gap_0p5();
    if !query.is_empty()
        && !SettingsSection::ALL
            .iter()
            .any(|section| section.matches_search(&query))
    {
        nav_list = nav_list.child(
            div()
                .px_2p5()
                .py_3()
                .text_xs()
                .text_color(rgb(theme.muted))
                .child("No matching settings"),
        );
    }
    for (group, items) in nav_groups {
        if !items
            .iter()
            .any(|(section, _, _)| section.matches_search(&query))
        {
            continue;
        }
        nav_list = nav_list.child(
            div()
                .px_2p5()
                .pt_3()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(palette.muted))
                .child(*group),
        );
        for (section, label, icon) in *items {
            let section = *section;
            if !section.matches_search(&query) {
                continue;
            }
            nav_list = nav_list.child(settings_tab(
                label,
                *icon,
                section,
                selected_section,
                theme,
                cx.listener(move |this, _, _, cx| {
                    this.set_settings_section(section);
                    cx.notify();
                }),
            ));
        }
    }
    let sidebar = div()
        .w(rems(visual::SETTINGS_NAV_WIDTH_REM))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(palette.sidebar))
        .rounded_tl(px(16.0))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px_2()
                .pt(px(16.0))
                .pb_2()
                .child(Input::new(&settings_search)),
        )
        .child(
            div()
                .id("settings-navigation-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_2()
                .pb_4()
                .child(nav_list),
        );

    let content = match selected_section {
        SettingsSection::General => {
            let owner = cx.entity();
            let search_choices = Button::new("settings-search-engine").outline()
                .label(match search_engine { SearchEngine::Google => "Google ⌄", SearchEngine::Bing => "Bing ⌄", SearchEngine::DuckDuckGo => "DuckDuckGo ⌄" })
                .dropdown_menu(move |mut menu, _, _| {
                    for (engine, label) in [(SearchEngine::Google, "Google"), (SearchEngine::Bing, "Bing"), (SearchEngine::DuckDuckGo, "DuckDuckGo")] {
                        let owner = owner.clone();
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, app| {
                            app.update_entity(&owner, |this, cx| { this.set_search_engine(engine); cx.notify(); });
                        }));
                    }
                    menu
                });
            let shield = crate::ui::plugin_manager::toggle_switch("settings-ad-blocker".to_owned(), ad_blocker_enabled, theme,
                cx.listener(|this, _, _, cx| { let next = !this.engine.ad_blocker_enabled(); this.set_ad_blocker_enabled(next); cx.notify(); }));
            let history = action_button("Clear history", theme, cx.listener(|this, _, _, cx| { this.clear_history(); cx.notify(); }));
            let zoom = div().flex().items_center().gap_2()
                .child(action_button("−", theme, cx.listener(|this, _, _, cx| { this.change_zoom(-0.1); cx.notify(); })))
                .child(div().w(px(54.0)).text_sm().text_center().child(format!("{:.0}%", page_zoom * 100.0)))
                .child(action_button("+", theme, cx.listener(|this, _, _, cx| { this.change_zoom(0.1); cx.notify(); })))
                .child(action_button("Reset", theme, cx.listener(|this, _, _, cx| { this.change_zoom(0.0); cx.notify(); })));
            div().flex().flex_col().gap_6()
                .child(div().w_full().h(rems(4.0)).px_4().rounded_xl()
                    .bg(rgb(palette.banner)).flex().items_center()
                    .text_sm().font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(palette.banner_text))
                    .child("Anarc keeps your browsing on this device"))
                .child(div().w_full().h(rems(4.5)).px_3().rounded_xl()
                    .bg(rgb(palette.card)).flex().items_center().gap_3()
                    .child(div().size(rems(3.0)).rounded_lg().bg(rgb(palette.selected))
                        .flex().items_center().justify_center().child(Icon::new(IconName::Settings)))
                    .child(div().flex().flex_col().gap_0p5()
                        .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Local browser profile"))
                        .child(div().text_xs().text_color(rgb(palette.muted))
                            .child("Your spaces and preferences are stored locally."))))
                .child(settings_group("Preferences", vec![
                    setting_row("Default search engine", "Used for searches from the address bar.", search_choices, theme),
                    setting_row("Default page zoom", "Used for new websites until you set a site-specific zoom.", zoom, theme),
                ], theme))
                .child(settings_group("Browsing", vec![
                    setting_row("Ad & tracker shield", if ad_blocker_enabled { "Protection is on for every site." } else { "Protection is off." }, shield, theme),
                    setting_row("History & suggestions", "Clear visited pages and saved searches.", history, theme),
                ], theme))
                .into_any_element()
        }
        SettingsSection::Appearance => {
            let zoom_controls = div()
                .flex()
                .items_center()
                .gap_2()
                .child(action_button(
                    "−",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.change_zoom(-0.1);
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .w(px(64.0))
                        .text_sm()
                        .text_center()
                        .child(format!("{:.0}%", page_zoom * 100.0)),
                )
                .child(action_button(
                    "+",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.change_zoom(0.1);
                        cx.notify();
                    }),
                ))
                .child(action_button(
                    "Reset",
                    theme,
                    cx.listener(|this, _, _, cx| {
                        this.change_zoom(0.0);
                        cx.notify();
                    }),
                ));
            let color_controls = action_button(
                "Edit theme…",
                theme,
                cx.listener(|this, event: &gpui_kit::ClickEvent, window, cx| {
                    this.open_theme_editor(event.position(), false, window, cx);
                }),
            );
            let sidebar_choices = div()
                .flex()
                .flex_wrap()
                .gap_1p5()
                .child(action_button(
                    if sidebar_mode == SidebarMode::Hidden {
                        "✓ Hide"
                    } else {
                        "Hide"
                    },
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.set_sidebar_mode(SidebarMode::Hidden, window, cx);
                        cx.notify();
                    }),
                ))
                .child(action_button(
                    if sidebar_mode == SidebarMode::Icons {
                        "✓ Icons"
                    } else {
                        "Icons"
                    },
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.set_sidebar_mode(SidebarMode::Icons, window, cx);
                        cx.notify();
                    }),
                ))
                .child(action_button(
                    if sidebar_mode == SidebarMode::Hover {
                        "✓ Hover"
                    } else {
                        "Hover"
                    },
                    theme,
                    cx.listener(|this, _, window, cx| {
                        this.set_sidebar_mode(SidebarMode::Hover, window, cx);
                        cx.notify();
                    }),
                ));
            div()
                .flex()
                .flex_col()
                .gap_5()
                .child(settings_group(
                    "Workspace & Layout",
                    vec![
                        setting_row(
                            "Workspace accent",
                            "Accent color for this workspace.",
                            color_controls,
                            theme,
                        ),
                        setting_row(
                            if has_web_site {
                                "Page zoom (current site)"
                            } else {
                                "Default page zoom"
                            },
                            "Adjust in 10% steps.",
                            zoom_controls,
                            theme,
                        ),
                        setting_row(
                            "Sidebar appearance",
                            "Hidden, tab icons, or reveal on hover.",
                            sidebar_choices,
                            theme,
                        ),
                    ],
                    theme,
                ))
                .into_any_element()
        }
        SettingsSection::Spaces => div()
            .flex().flex_col().gap_5()
            .child(settings_group("Spaces", vec![
                setting_row("Manage spaces", "Create, rename, recolor, reorder, and delete spaces from the browser sidebar.",
                    action_button("Create space", theme, cx.listener(|this, _, window, cx| {
                        this.open_create_space_modal(window, cx);
                        cx.notify();
                    })), theme),
                setting_row("Pinned tabs and favorites", "Manage pinned tabs, folders, and favorites in the space sidebar.",
                    action_button("Open current space", theme, cx.listener(|this, _, _, cx| {
                        this.close_app_page(); cx.notify();
                    })), theme),
            ], theme))
            .into_any_element(),
        SettingsSection::Search => {
            let choices = div().flex().flex_wrap().gap_2()
                .child(action_button(if search_engine == SearchEngine::Google { "✓ Google" } else { "Google" }, theme, cx.listener(|this, _, _, cx| { this.set_search_engine(SearchEngine::Google); cx.notify(); })))
                .child(action_button(if search_engine == SearchEngine::Bing { "✓ Bing" } else { "Bing" }, theme, cx.listener(|this, _, _, cx| { this.set_search_engine(SearchEngine::Bing); cx.notify(); })))
                .child(action_button(if search_engine == SearchEngine::DuckDuckGo { "✓ DuckDuckGo" } else { "DuckDuckGo" }, theme, cx.listener(|this, _, _, cx| { this.set_search_engine(SearchEngine::DuckDuckGo); cx.notify(); })));
            div().child(settings_group("Address bar search", vec![
                setting_row("Default search engine", "Used for searches entered in the address bar.", choices, theme),
            ], theme)).into_any_element()
        }
        SettingsSection::Downloads => div().child(settings_group("Download manager", vec![
            setting_row("Downloads", "View active and completed downloads, and open saved files.",
                action_button("Open downloads", theme, cx.listener(|this, _, _, cx| {
                    this.open_downloads_page(); cx.notify();
                })), theme),
        ], theme)).into_any_element(),
        SettingsSection::Performance => {
            let fps = crate::ui::plugin_manager::toggle_switch("settings-uncapped-fps".to_owned(), uncapped_fps, theme,
                cx.listener(move |this, _, _, cx| { this.set_uncapped_fps(!uncapped_fps); cx.notify(); }));
            let vulkan = crate::ui::plugin_manager::toggle_switch("settings-vulkan-angle".to_owned(), vulkan_angle, theme,
                cx.listener(move |this, _, _, cx| { this.set_vulkan_angle(!vulkan_angle); cx.notify(); }));
            div().child(settings_group("Graphics", vec![
                setting_row("Uncapped frame rate", "Applies after a browser restart.", fps, theme),
                setting_row("Vulkan ANGLE backend", "Applies after a browser restart; availability depends on the GPU.", vulkan, theme),
            ], theme)).into_any_element()
        }
        SettingsSection::Agents => {
            let agent = plugin_rows.iter().find(|row| row.descriptor.id == "anarc.agent");
            let enabled = agent.is_some_and(|row| row.enabled);
            let control = crate::ui::plugin_manager::toggle_switch("settings-agent-control".to_owned(), enabled, theme,
                cx.listener(move |this, _, _, cx| {
                    let result = this.set_plugin_enabled("anarc.agent", !enabled);
                    this.set_plugin_action_error(result.err());
                    cx.notify();
                }));
            div().child(settings_group("Local agent control", vec![
                setting_row("Agent access", if enabled { "Local agent control is enabled." } else { "Local agent control is disabled." }, control, theme),
            ], theme)).into_any_element()
        }
        SettingsSection::Shortcuts => div()
            .flex()
            .flex_col()
            .gap_4()
            .child(section(
                "Tabs & workspaces",
                vec![
                    ("Ctrl + T", "New tab"),
                    ("Ctrl + W", "Close tab or this panel"),
                    ("Ctrl + Shift + T", "Reopen closed tab"),
                    ("Ctrl + Tab", "Next tab"),
                    ("Ctrl + Shift + Tab", "Previous tab"),
                    ("Ctrl + 1 … 9", "Jump to tab (9 = last)"),
                    ("Ctrl + Shift + S", "Split / add pane pair (up to 4)"),
                    ("Ctrl + Shift + W", "Exit split view"),
                    ("Ctrl + Alt + ← / →", "Focus split pane"),
                ],
                theme,
            ))
            .child(section(
                "Navigation & address bar",
                vec![
                    ("Ctrl + L", "Focus address bar"),
                    ("Enter", "Open typed URL or suggestion"),
                    ("↑ / ↓", "Move address suggestion"),
                    ("Esc", "Dismiss suggestions"),
                    ("Alt + ← / →", "Back / forward"),
                    ("Ctrl + R", "Reload"),
                    ("Ctrl + Shift + R", "Hard reload"),
                    ("Ctrl + V", "Paste into address bar"),
                ],
                theme,
            ))
            .child(section(
                "Page & find",
                vec![
                    ("Ctrl + F", "Find in page"),
                    ("Enter / Shift + Enter", "Find next / previous"),
                    ("Esc", "Close find bar"),
                    ("Ctrl + C / X / V", "Copy / cut / paste selection"),
                    ("Ctrl + A", "Select all"),
                    ("Esc", "Stop page loading"),
                ],
                theme,
            ))
            .child(section(
                "Tools & appearance",
                vec![
                    ("Ctrl + K", "Command palette"),
                    ("Ctrl + S", "Toggle sidebar"),
                    ("Ctrl + Shift + B", "Toggle site shield"),
                    ("Ctrl + Shift + N", "New incognito window"),
                    ("Ctrl + Alt + R", "Reader mode"),
                    ("Ctrl + = / − / 0", "Zoom in / out / reset"),
                ],
                theme,
            ))
            .child(section(
                "Dialogs & overlays",
                vec![
                    ("Esc", "Close palette or menu"),
                    ("↑ / ↓", "Move palette selection"),
                    ("Enter", "Run selected command"),
                ],
                theme,
            ))
            .child(section(
                "Plugins",
                vec![("Ctrl + J", "Next tab (Vim keymap)")],
                theme,
            ))
            .into_any_element(),
        SettingsSection::Plugins => plugin_manager_content(
            theme,
            plugin_rows,
            pending_plugin_review,
            plugin_action_error,
            expanded_plugins,
            (settings_content_width
                - (visual::SETTINGS_NAV_WIDTH_REM + 4.0) * 16.0 * UI_SCALE)
                .clamp(0.0, visual::SETTINGS_CONTENT_WIDTH_REM * 16.0 * UI_SCALE),
            cx,
        ),
        SettingsSection::Privacy => privacy_content(theme, ad_blocker_enabled, cx),
        SettingsSection::Data => {
            let owner = cx.entity();
            div().child(settings_group("Browsing data", vec![
            setting_row("Clear history", "Remove visited pages and saved searches.",
                action_button("Clear history", theme, move |_, window, app| {
                    let owner = owner.clone();
                    window.open_alert_dialog(app, move |alert, _, _| {
                        let owner = owner.clone();
                        alert.title("Clear browsing history?")
                            .description("Visited pages and saved searches will be removed. Downloaded files and open tabs will stay.")
                            .confirm()
                            .ok_text("Clear history")
                            .ok_variant(ButtonVariant::Danger)
                            .on_ok(move |_, _, app| {
                                app.update_entity(&owner, |this, cx| {
                                    this.clear_history();
                                    cx.notify();
                                });
                                true
                            })
                    });
                }), theme),
            setting_row("Browser data folder", "Open the folder containing profiles, cache, and local browser data.",
                action_button("Open folder", theme, cx.listener(|_, _, window, cx| {
                    if let Err(error) = open_local_directory(&crate::paths::data_dir()) {
                        window.push_notification(error, cx);
                    }
                })), theme),
        ], theme)).into_any_element()
        },
        SettingsSection::Advanced => div().child(settings_group("Local configuration", vec![
            setting_row("Configuration folder", "Open Anarc's local configuration and saved spaces.",
                action_button("Open folder", theme, cx.listener(|_, _, window, cx| {
                    if let Err(error) = open_local_directory(&crate::paths::config_dir()) {
                        window.push_notification(error, cx);
                    }
                })), theme),
        ], theme)).into_any_element(),
        SettingsSection::Account | SettingsSection::Projects | SettingsSection::Models
        | SettingsSection::Memory | SettingsSection::ContextAwareness | SettingsSection::Passwords
        | SettingsSection::Routines | SettingsSection::Channels | SettingsSection::Developers
        | SettingsSection::MiniPopup | SettingsSection::Lasso | SettingsSection::ArchivedChats => {
            div().child(settings_group("Availability", vec![
                setting_row("Not available yet", "This feature is not implemented in this version of Anarc.", div(), theme),
            ], theme)).into_any_element()
        }
        SettingsSection::About => div().child(settings_group("Installed version", vec![
            setting_row("Anarc", concat!("Version ", env!("CARGO_PKG_VERSION")),
                div().text_xs().child(std::env::consts::OS), theme),
        ], theme)).into_any_element(),
    };

    let section_title = match selected_section {
        SettingsSection::General => "General",
        SettingsSection::Appearance => "Appearance",
        SettingsSection::Spaces => "Spaces & Tabs",
        SettingsSection::Search => "Search & Commands",
        SettingsSection::Shortcuts => "Shortcuts",
        SettingsSection::Downloads => "Downloads",
        SettingsSection::Performance => "Performance",
        SettingsSection::Agents => "AI & Agents",
        SettingsSection::Plugins => "Plugins & MCPs",
        SettingsSection::Privacy => "Privacy & Security",
        SettingsSection::Data => "Data Management",
        SettingsSection::Advanced => "Advanced",
        SettingsSection::About => "About Anarc",
        SettingsSection::Account => "Account",
        SettingsSection::Projects => "Projects",
        SettingsSection::Models => "Models",
        SettingsSection::Memory => "Memory",
        SettingsSection::ContextAwareness => "Context Awareness",
        SettingsSection::Passwords => "Passwords",
        SettingsSection::Routines => "Routines",
        SettingsSection::Channels => "Channels",
        SettingsSection::Developers => "Developers",
        SettingsSection::MiniPopup => "Mini popup",
        SettingsSection::Lasso => "Lasso",
        SettingsSection::ArchivedChats => "Archived chats",
    };

    div()
        .id("app-page")
        .size_full()
        .flex()
        .font_family("Inter")
        .bg(rgb(palette.page))
        .text_color(rgb(palette.text))
        .rounded(px(visual::active_card_radius()))
        .overflow_hidden()
        .child(sidebar)
        .child(
            div()
                .id(format!("settings-tab-content-{selected_section:?}"))
                .debug_selector(|| "settings-detail".into())
                .bg(rgb(palette.page))
                .border_1()
                .border_color(rgb(palette.divider))
                .rounded_2xl()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .px_8()
                .pt(rems(5.0))
                .pb_8()
                .child(
                    div()
                        .id("settings-content-column")
                        .debug_selector(|| "settings-content-column".into())
                        .w_full()
                        .max_w(rems(visual::SETTINGS_CONTENT_WIDTH_REM))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap_6()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .px_4()
                                        .text_2xl()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(palette.text))
                                        .child(section_title),
                                )
                                .child(
                                    div()
                                        .id("close-app-page")
                                        .size(px(28.0 * UI_SCALE))
                                        .rounded_lg()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_color(rgb(theme.muted))
                                        .cursor_pointer()
                                        .active(|style| style.opacity(0.88))
                                        .hover(move |style| {
                                            style
                                                .bg(visual::translucent_surface(
                                                    theme.surface_hover,
                                                    0x40,
                                                ))
                                                .text_color(rgb(theme.text))
                                        })
                                        .child(Icon::new(IconName::X))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_app_page();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(content),
                )
                .with_spring(
                    format!("settings-tab-spring-{selected_section:?}"),
                    crate::ui::motion::content().enter(),
                    |panel, progress| {
                        let p = crate::ui::motion::clamp_percentage(progress);
                        panel.opacity(p)
                    },
                ),
        )
        .into_any_element()
}

fn privacy_content(
    theme: SpaceTheme,
    ad_blocker_enabled: bool,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    use anarc_telemetry::config::ConsentState;

    let consent = crate::settings::telemetry_consent();
    let enabled = consent == ConsentState::Granted;
    let status = if enabled {
        "On. Only bucketed agent-control counts are sent."
    } else {
        "Off. Nothing is sent."
    };
    let telemetry_control = crate::ui::plugin_manager::toggle_switch(
        "settings-telemetry".to_owned(),
        enabled,
        theme,
        cx.listener(|this, _, _, cx| {
            let next = if crate::settings::telemetry_consent() == ConsentState::Granted {
                ConsentState::Denied
            } else {
                ConsentState::Granted
            };
            this.decide_telemetry_consent(next);
            cx.notify();
        }),
    );
    let preview_visible = crate::settings::telemetry_preview_visible();
    let preview_control = action_button(
        if preview_visible {
            "Hide what would be sent"
        } else {
            "Show what would be sent"
        },
        theme,
        cx.listener(|_, _, _, cx| {
            if crate::settings::telemetry_preview_visible() {
                crate::settings::set_telemetry_preview_visible(false);
            } else {
                crate::settings::refresh_telemetry_preview();
            }
            cx.notify();
        }),
    );
    let reset_control = action_button(
        "Reset install ID",
        theme,
        cx.listener(|this, _, _, cx| {
            this.reset_telemetry_install_id();
            cx.notify();
        }),
    );

    let mut content = div()
        .flex()
        .flex_col()
        .gap_5()
        .child(settings_group(
            "Anarc Shield",
            vec![setting_row(
                "Ad & tracker shield",
                if ad_blocker_enabled {
                    "On for every site unless disabled for that site."
                } else {
                    "Off globally."
                },
                crate::ui::plugin_manager::toggle_switch(
                    "settings-ad-blocker".to_owned(),
                    ad_blocker_enabled,
                    theme,
                    cx.listener(|this, _, _, cx| {
                        let enabled = !this.engine.ad_blocker_enabled();
                        this.set_ad_blocker_enabled(enabled);
                        cx.notify();
                    }),
                ),
                theme,
            )],
            theme,
        ))
        .child(settings_group(
            "Telemetry & Diagnostics",
            vec![
                setting_row("Anonymous usage counts", status, telemetry_control, theme),
                setting_row(
                    "Show what would be sent",
                    "The exact JSON of the next anonymous ping.",
                    preview_control,
                    theme,
                ),
                setting_row(
                    "Reset install ID",
                    "Generates a new random ID with no link to the old one.",
                    reset_control,
                    theme,
                ),
            ],
            theme,
        ));
    if preview_visible {
        content = content.child(
            div()
                .w_full()
                .p_3()
                .rounded_lg()
                .bg(crate::ui::visual::translucent_surface(theme.surface, 0x30))
                .border_1()
                .border_color(rgb(theme.border))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Next ping (exact JSON)"),
                )
                // Render the helper output verbatim: no pretty-printing or rewriting.
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme.text))
                        .child(crate::settings::telemetry_preview_json().unwrap_or_default()),
                ),
        );
    }
    if let Some(notice) = crate::settings::telemetry_notice() {
        content = content.child(div().text_xs().text_color(rgb(theme.muted)).child(notice));
    }
    content.into_any_element()
}

fn plugin_manager_content(
    theme: SpaceTheme,
    plugin_rows: Vec<crate::plugin::PluginRow>,
    pending_review: Option<crate::ui::plugin_manager::PluginReview>,
    feedback: Option<String>,
    expanded: HashSet<String>,
    grid_width: f32,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    use std::rc::Rc;

    let entity = cx.entity();
    if let Some(review) = pending_review {
        let cancel_entity = entity.clone();
        let on_cancel: crate::ui::plugin_manager::ActionCallback = Rc::new(move |_, _, app| {
            app.update_entity(&cancel_entity, |this, cx| {
                let result = this.confirm_plugin_install(false);
                this.set_plugin_action_error(result.err());
                cx.notify();
            });
        });
        let install_entity = entity.clone();
        let on_install: crate::ui::plugin_manager::ActionCallback = Rc::new(move |_, _, app| {
            app.update_entity(&install_entity, |this, cx| {
                let result = this.confirm_plugin_install(true);
                this.set_plugin_action_error(result.err());
                cx.notify();
            });
        });
        return crate::ui::plugin_manager::render_permission_review(
            &review, theme, on_cancel, on_install,
        );
    }
    let toggle_entity = entity.clone();
    let on_toggle: crate::ui::plugin_manager::ToggleCallback =
        Rc::new(move |id, enabled, _, _, app| {
            app.update_entity(&toggle_entity, |this, cx| {
                let result = this.set_plugin_enabled(&id, enabled);
                this.set_plugin_action_error(
                    result
                        .err()
                        .map(|error| format!("Failed to update plugin {id}: {error}")),
                );
                cx.notify();
            });
        });
    let plugin_dir = crate::paths::data_dir().join("plugins");
    let install_entity = entity.clone();
    let on_install: crate::ui::plugin_manager::InstallCallback =
        Rc::new(move |source, _, _, app| {
            let entity = install_entity.clone();
            app.update_entity(&entity, move |_this, cx| {
                let portal_rx = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                    files: matches!(source, crate::ui::plugin_manager::InstallSource::Package),
                    directories: matches!(source, crate::ui::plugin_manager::InstallSource::Folder),
                    multiple: false,
                    prompt: Some(
                        match source {
                            crate::ui::plugin_manager::InstallSource::Folder => {
                                "Select plugin folder"
                            }
                            crate::ui::plugin_manager::InstallSource::Package => {
                                "Select plugin package"
                            }
                        }
                        .into(),
                    ),
                });
                cx.spawn(async move |this, cx| {
                    let picked = match portal_rx.await {
                        Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                        Ok(Ok(None)) => Ok(None),
                        Ok(Err(_)) | Err(_) => {
                            cx.background_executor()
                                .spawn(async move { pick_plugin_path(source) })
                                .await
                        }
                    };
                    let _ = this.update(cx, |this, cx| {
                        match picked {
                            Ok(Some(path)) => {
                                let result = this.install_plugin_path(&path, source);
                                this.set_plugin_action_error(result.err().map(|error| {
                                    format!("Failed to inspect plugin {}: {error}", path.display())
                                }));
                            }
                            Ok(None) => {}
                            Err(error) => this.set_plugin_action_error(Some(format!(
                                "Plugin picker failed: {error}"
                            ))),
                        }
                        cx.notify();
                    });
                })
                .detach();
            });
        });
    let remove_entity = entity.clone();
    let on_remove: crate::ui::plugin_manager::PluginActionCallback =
        Rc::new(move |id, _, _, app| {
            let entity = remove_entity.clone();
            app.update_entity(&entity, move |this, cx| {
                let result = this.remove_plugin(&id);
                this.set_plugin_action_error(
                    result
                        .err()
                        .map(|error| format!("Failed to remove plugin {id}: {error}")),
                );
                cx.notify();
            });
        });
    let open_dir = plugin_dir;
    let open_dir_entity = entity.clone();
    let on_open_plugin_folder: crate::ui::plugin_manager::ActionCallback =
        Rc::new(move |_, _, app| {
            let result = std::fs::create_dir_all(&open_dir)
                .map_err(|error| {
                    format!(
                        "Failed to create plugin directory {}: {error}",
                        open_dir.display()
                    )
                })
                .and_then(|()| open_local_directory(&open_dir));
            let entity = open_dir_entity.clone();
            app.update_entity(&entity, move |this, cx| {
                this.set_plugin_action_error(result.err());
                cx.notify();
            });
        });

    let open_panel_entity = entity.clone();
    let on_open_panel: crate::ui::plugin_manager::PluginActionCallback =
        Rc::new(move |id, _, window, app| {
            let entity = open_panel_entity.clone();
            app.update_entity(&entity, move |this, cx| {
                match this.open_plugin_panel(&id) {
                    Ok(()) => {
                        this.set_plugin_action_error(None);
                        this.focus_browser(window, cx);
                    }
                    Err(error) => this.set_plugin_action_error(Some(error)),
                }
                cx.notify();
            });
        });

    let details_entity = entity.clone();
    let on_toggle_details: crate::ui::plugin_manager::DetailsCallback =
        Rc::new(move |id, _, _, app| {
            let entity = details_entity.clone();
            app.update_entity(&entity, move |this, cx| {
                this.toggle_plugin_details(id);
                cx.notify();
            });
        });
    crate::ui::plugin_manager::render(
        &plugin_rows,
        &[],
        feedback.as_deref(),
        theme,
        on_toggle,
        on_remove,
        on_install,
        on_open_plugin_folder,
        on_open_panel,
        &expanded,
        on_toggle_details,
        grid_width,
    )
}

fn pick_plugin_path(
    source: crate::ui::plugin_manager::InstallSource,
) -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;

        let title = match source {
            crate::ui::plugin_manager::InstallSource::Folder => "Select plugin folder",
            crate::ui::plugin_manager::InstallSource::Package => "Select plugin package",
        };
        let zenity_args = match source {
            crate::ui::plugin_manager::InstallSource::Folder => {
                vec!["--file-selection", "--directory", "--title", title]
            }
            crate::ui::plugin_manager::InstallSource::Package => vec![
                "--file-selection",
                "--title",
                title,
                "--file-filter=Anarc plugins | *.anarcplugin *.lumenplugin",
            ],
        };
        match Command::new("zenity").args(zenity_args).output() {
            Ok(output) => return picker_output(output),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("could not start zenity: {error}")),
        }

        let (kdialog_mode, filter) = match source {
            crate::ui::plugin_manager::InstallSource::Folder => ("--getexistingdirectory", ""),
            crate::ui::plugin_manager::InstallSource::Package => {
                ("--getopenfilename", "*.anarcplugin *.lumenplugin")
            }
        };
        let mut command = Command::new("kdialog");
        command.arg(kdialog_mode);
        if !filter.is_empty() {
            command.arg("").arg(filter);
        }
        command.arg("--title").arg(title);
        match command.output() {
            Ok(output) => return picker_output(output),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("could not start kdialog: {error}")),
        }

        Err("No file chooser is installed. Install zenity or kdialog to select plugins.".into())
    }

    #[cfg(target_os = "windows")]
    {
        let is_folder = matches!(source, crate::ui::plugin_manager::InstallSource::Folder);
        let title_str = if is_folder {
            "Select plugin folder"
        } else {
            "Select plugin package"
        };
        let script = if is_folder {
            format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $f = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $f.Description = '{title_str}'; \
                 if ($f.ShowDialog() -eq 'OK') {{ [Console]::WriteLine($f.SelectedPath) }}"
            )
        } else {
            format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $f = New-Object System.Windows.Forms.OpenFileDialog; \
                 $f.Title = '{title_str}'; \
                 $f.Filter = 'Anarc plugins (*.anarcplugin;*.lumenplugin)|*.anarcplugin;*.lumenplugin|All files (*.*)|*.*'; \
                 if ($f.ShowDialog() -eq 'OK') {{ [Console]::WriteLine($f.FileName) }}"
            )
        };
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let output = cmd
            .output()
            .map_err(|e| format!("could not start powershell: {e}"))?;
        if output.status.success() {
            let selected = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if !selected.is_empty() {
                return Ok(Some(selected.into()));
            }
        }
        return Ok(None);
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = source;
        Err("Plugin installation picker is currently available on Linux and Windows only.".into())
    }
}

#[cfg(target_os = "linux")]
fn picker_output(output: std::process::Output) -> Result<Option<std::path::PathBuf>, String> {
    use std::os::unix::process::ExitStatusExt;
    if output.status.success() {
        let selected = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if selected.is_empty() {
            return Ok(None);
        }
        return Ok(Some(selected.into()));
    }
    if output.status.code() == Some(1) || output.status.signal() == Some(1) {
        return Ok(None);
    }
    Err(format!("file chooser exited with {}", output.status))
}

fn open_local_directory(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("explorer").arg(path).spawn();
    result.map(|_| ()).map_err(|error| {
        format!(
            "Failed to open plugin directory {}: {error}",
            path.display()
        )
    })
}

fn settings_tab(
    label: &'static str,
    icon: IconName,
    section: SettingsSection,
    selected_section: SettingsSection,
    theme: SpaceTheme,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let palette = visual::settings_palette(theme);
    let selected = section == selected_section;
    let selector = if section == SettingsSection::Plugins {
        "Plugins"
    } else {
        label
    };
    div()
        .id(format!("settings-tab-{selector}"))
        .debug_selector(move || format!("settings-tab-{selector}"))
        .w_full()
        .rounded_lg()
        .when(selected, |row| row.bg(rgb(palette.selected)))
        .child(
            Button::new(gpui_kit::SharedString::from(format!(
                "settings-nav-{}",
                section.slug()
            )))
            .ghost()
            .w_full()
            .h_8()
            .accessibility_label(label)
            .justify_start()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_start()
                    .gap_2()
                    .text_base()
                    .text_color(rgb(if selected {
                        palette.text
                    } else {
                        palette.muted
                    }))
                    .when(selected, |label| label.font_weight(FontWeight::SEMIBOLD))
                    .child(Icon::new(icon).size_4().flex_shrink_0())
                    .child(label),
            )
            .on_click(on_click),
        )
}

fn setting_row(
    name: &'static str,
    description: &str,
    control: impl IntoElement,
    theme: SpaceTheme,
) -> gpui_kit::AnyElement {
    let palette = visual::settings_palette(theme);
    div()
        .w_full()
        .min_h(rems(4.25))
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text))
                        .child(name),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.muted))
                        .child(description.to_owned()),
                ),
        )
        .child(div().flex_shrink_0().child(control))
        .into_any_element()
}

fn settings_group(
    title: &'static str,
    rows: Vec<gpui_kit::AnyElement>,
    theme: SpaceTheme,
) -> impl IntoElement {
    let palette = visual::settings_palette(theme);
    let mut card = div()
        .w_full()
        .rounded_xl()
        .bg(rgb(palette.card))
        .overflow_hidden()
        .flex()
        .flex_col();

    for (idx, row) in rows.into_iter().enumerate() {
        if idx > 0 {
            card = card.child(div().w_full().h(px(1.0)).bg(rgb(palette.divider)));
        }
        card = card.child(row);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .px_4()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.muted))
                .child(title),
        )
        .child(card)
}

fn action_button(
    label: &'static str,
    _theme: SpaceTheme,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div().id(format!("settings-action-{label}")).child(
        Button::new(gpui_kit::SharedString::from(format!(
            "settings-button-{label}"
        )))
        .outline()
        .label(label)
        .on_click(on_click),
    )
}

fn section(
    title: &'static str,
    rows: Vec<(&'static str, &'static str)>,
    theme: SpaceTheme,
) -> impl IntoElement {
    let palette = visual::settings_palette(theme);
    let mut card = div()
        .w_full()
        .rounded_xl()
        .bg(rgb(palette.card))
        .overflow_hidden()
        .flex()
        .flex_col();
    for (idx, (name, description)) in rows.into_iter().enumerate() {
        if idx > 0 {
            card = card.child(div().w_full().h(px(1.0)).bg(rgb(palette.divider)));
        }
        card = card.child(
            div()
                .w_full()
                .min_h(rems(4.25))
                .px_4()
                .py_2()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(palette.text))
                        .child(name),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.muted))
                        .child(description),
                ),
        );
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .px_4()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(palette.muted))
                .child(title),
        )
        .child(card)
}

fn downloads_content(
    downloads: Vec<DownloadRecord>,
    theme: SpaceTheme,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    let palette = visual::settings_palette(theme);
    let light_theme = visual::is_light_theme(theme);
    let body = if downloads.is_empty() {
        div()
            .w_full()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .text_color(rgb(palette.muted))
            .child(Icon::new(IconName::Download).size(px(28.0 * UI_SCALE)))
            .child(div().text_sm().child("No downloads yet"))
            .into_any_element()
    } else {
        let mut list = div().w_full().flex().flex_col().gap_1p5();
        for download in downloads.into_iter().rev() {
            let filename = download
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| download.path.display().to_string());
            let status_color = if download.canceled {
                palette.muted
            } else if download.complete {
                if light_theme {
                    0x1769c2
                } else {
                    0x80bfff
                }
            } else {
                theme.accent
            };
            let details = if download.canceled {
                format!("Canceled · {}", format_bytes(download.received_bytes))
            } else if download.complete {
                format!("Downloaded · {}", format_bytes(download.received_bytes))
            } else if download.total_bytes > 0 {
                format!(
                    "Downloading · {}% · {} of {}",
                    (download.received_bytes * 100 / download.total_bytes).clamp(0, 100),
                    format_bytes(download.received_bytes),
                    format_bytes(download.total_bytes),
                )
            } else {
                format!("Downloading · {}", format_bytes(download.received_bytes))
            };
            let path_to_open = download.path.clone();
            let path_to_reveal = download.path.clone();
            let download_id = download.id;
            let is_complete = download.complete;

            list = list.child(
                div()
                    .id(format!("download-{}", download.id))
                    .w_full()
                    .min_h(rems(3.75))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(rgb(palette.card))
                    .hover(move |s| {
                        s.bg(rgb(if light_theme {
                            palette.selected
                        } else {
                            visual::control_surface(theme)
                        }))
                    })
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .size(px(22.0 * UI_SCALE))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(status_color))
                            .child(Icon::new(IconName::Download).size(px(16.0 * UI_SCALE))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .id(format!("download-file-{download_id}"))
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(palette.text))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .when(is_complete, |name| name.cursor_pointer())
                                    .child(filename)
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        if is_complete
                                            && let Err(error) = open_local_file(&path_to_open)
                                        {
                                            window.push_notification(error, cx);
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(status_color))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(details),
                            ),
                    )
                    .child(
                        div()
                            .id(format!("download-folder-{download_id}"))
                            .size(px(28.0 * UI_SCALE))
                            .flex_shrink_0()
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(palette.muted))
                            .cursor_pointer()
                            .hover(move |style| {
                                style
                                    .bg(rgb(palette.divider))
                                    .text_color(rgb(palette.text))
                            })
                            .child(Icon::new(IconName::FolderOpen).size(px(16.0 * UI_SCALE)))
                            .on_click(cx.listener(move |_, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(folder) = path_to_reveal.parent()
                                    && let Err(error) = open_local_directory(folder)
                                {
                                    window.push_notification(error, cx);
                                }
                            })),
                    ),
            );
        }
        list.into_any_element()
    };

    div().w_full().h_full().p_5().child(body).into_any_element()
}

fn open_local_file(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .spawn();
    result.map(|_| ()).map_err(|error| {
        format!("Failed to open downloaded file {}: {error}", path.display())
    })
}

pub(crate) fn format_bytes(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KB", bytes / 1024.0)
    } else {
        format!("{bytes:.0} B")
    }
}
