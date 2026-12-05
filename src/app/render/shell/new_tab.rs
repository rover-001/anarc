#![allow(dead_code, unused_imports)]

use gpui_kit::{
    Context, FontWeight, InteractiveElement,
    assets::IconName,
    component::{Icon, input::Input},
    div,
    prelude::*,
    px, rgb,
};

use crate::app::state::NewTabSectionTab;
use crate::app::{Anarc, AppPage};
use crate::settings::SearchEngine;
use crate::ui::visual::{self, SpaceTheme, UI_SCALE};

const GOOGLE_G_SVG: &[u8] = br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="#4285F4" d="M23.49 12.27c0-.79-.07-1.54-.19-2.27H12v4.51h6.47c-.29 1.48-1.14 2.73-2.4 3.58v3h3.86c2.26-2.09 3.56-5.17 3.56-8.82z"/><path fill="#34A853" d="M12 24c3.24 0 5.95-1.08 7.93-2.91l-3.86-3c-1.08.72-2.45 1.16-4.07 1.16-3.13 0-5.78-2.11-6.73-4.96H1.29v3.09C3.26 21.3 7.31 24 12 24z"/><path fill="#FBBC05" d="M5.27 14.29c-.25-.72-.38-1.49-.38-2.29s.14-1.57.38-2.29V6.62H1.29C.47 8.24 0 10.06 0 12s.47 3.76 1.29 5.38l3.98-3.09z"/><path fill="#EA4335" d="M12 4.75c1.77 0 3.35.61 4.6 1.8l3.42-3.42C17.95 1.19 15.24 0 12 0 7.31 0 3.26 2.7 1.29 6.62l3.98 3.09c.95-2.85 3.6-4.96 6.73-4.96z"/></svg>"##;

const YOUTUBE_SVG: &[u8] = br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="#FF0000" d="M23.5 6.2a3 3 0 0 0-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 0 0 .5 6.2C0 8.1 0 12 0 12s0 3.9.5 5.8a3 3 0 0 0 2.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 0 0 2.1-2.1c.5-1.9.5-5.8.5-5.8s0-3.9-.5-5.8z"/><path fill="#FFFFFF" d="M9.6 15.6V8.4L15.8 12l-6.2 3.6z"/></svg>"##;

const GITHUB_SVG: &[u8] = br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="currentColor" d="M12 .5A11.5 11.5 0 0 0 .5 12c0 5.08 3.29 9.39 7.86 10.91.58.11.79-.25.79-.56v-2.15c-3.2.7-3.87-1.36-3.87-1.36-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.7 1.26 3.36.96.1-.75.4-1.26.73-1.55-2.55-.29-5.23-1.28-5.23-5.68 0-1.25.45-2.28 1.19-3.08-.12-.29-.52-1.46.11-3.04 0 0 .97-.31 3.16 1.18a10.9 10.9 0 0 1 5.76 0c2.19-1.49 3.16-1.18 3.16-1.18.63 1.58.23 2.75.11 3.04.74.8 1.19 1.83 1.19 3.08 0 4.41-2.69 5.39-5.25 5.67.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 23.5 12 11.5 11.5 0 0 0 12 .5z"/></svg>"##;

const GMAIL_SVG: &[u8] = br##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="#EA4335" d="M24 5.46v13.08A2.46 2.46 0 0 1 21.54 21H18V9.27L12 13.8 6 9.27V21H2.46A2.46 2.46 0 0 1 0 18.54V5.46A2.46 2.46 0 0 1 3.94 3.5L12 9.55 20.06 3.5A2.46 2.46 0 0 1 24 5.46z"/></svg>"##;

#[derive(Clone)]
enum QuickIconAction {
    Url(&'static str),
    Page(AppPage),
    Plugins,
}

#[derive(Clone)]
enum QuickIconGlyph {
    Svg(&'static [u8]),
    Icon(IconName),
}

struct QuickIconItem {
    id: &'static str,
    label: &'static str,
    glyph: QuickIconGlyph,
    action: QuickIconAction,
}

const QUICK_ICONS: &[QuickIconItem] = &[
    QuickIconItem {
        id: "new-tab-icon-google",
        label: "Google",
        glyph: QuickIconGlyph::Svg(GOOGLE_G_SVG),
        action: QuickIconAction::Url("https://www.google.com"),
    },
    QuickIconItem {
        id: "new-tab-icon-youtube",
        label: "YouTube",
        glyph: QuickIconGlyph::Svg(YOUTUBE_SVG),
        action: QuickIconAction::Url("https://www.youtube.com"),
    },
    QuickIconItem {
        id: "new-tab-icon-github",
        label: "GitHub",
        glyph: QuickIconGlyph::Svg(GITHUB_SVG),
        action: QuickIconAction::Url("https://github.com"),
    },
    QuickIconItem {
        id: "new-tab-icon-gmail",
        label: "Gmail",
        glyph: QuickIconGlyph::Svg(GMAIL_SVG),
        action: QuickIconAction::Url("https://mail.google.com"),
    },
    QuickIconItem {
        id: "new-tab-icon-chatgpt",
        label: "ChatGPT",
        glyph: QuickIconGlyph::Icon(IconName::Sparkles),
        action: QuickIconAction::Url("https://chatgpt.com"),
    },
    QuickIconItem {
        id: "new-tab-icon-extensions",
        label: "Plugins",
        glyph: QuickIconGlyph::Icon(IconName::Puzzle),
        action: QuickIconAction::Plugins,
    },
    QuickIconItem {
        id: "new-tab-icon-downloads",
        label: "Downloads",
        glyph: QuickIconGlyph::Icon(IconName::Download),
        action: QuickIconAction::Page(AppPage::Downloads),
    },
    QuickIconItem {
        id: "new-tab-icon-settings",
        label: "Settings",
        glyph: QuickIconGlyph::Icon(IconName::Settings),
        action: QuickIconAction::Page(AppPage::Settings),
    },
];

struct CardEntry {
    id: String,
    meta: String,
    title: String,
    subtitle: String,
    action: CardAction,
}

#[derive(Clone)]
enum CardAction {
    SwitchTab(String),
    Navigate(String),
}

pub(super) fn render(
    this: &mut Anarc,
    theme: SpaceTheme,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    div()
        .id("new-tab-inner")
        .debug_selector(|| "new-tab-inner".into())
        .size_full()
        .bg(rgb(theme.base))
        .rounded(px(visual::active_card_radius()))
        .overflow_hidden()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px_8()
        .py_8()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.focus_browser(window, cx);
                if this.show_suggestions {
                    this.show_suggestions = false;
                    this.selected_suggestion = None;
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .w_full()
                .max_w(px(600.0 * UI_SCALE))
                .flex()
                .flex_col()
                .items_center()
                .child(if this.private_window {
                    render_private_intro(theme)
                } else {
                    render_logo(theme)
                })
                .child(render_search_bar(this, theme, cx)),
        )
        .into_any_element()
}

fn render_private_intro(theme: SpaceTheme) -> gpui_kit::AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .mb_8()
        .child(
            gpui_kit::svg()
                .data(include_bytes!("../../../../assets/icons/incognito.svg"))
                .size(px(48.0 * UI_SCALE))
                .text_color(rgb(theme.text)),
        )
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.text))
                .child("Anarc Incognito"),
        )
        .child(
            div()
                .max_w(px(520.0 * UI_SCALE))
                .text_sm()
                .text_center()
                .text_color(rgb(theme.muted))
                .child("Pages you visit here are not added to your local history. Cookies and site data are cleared when this private window closes."),
        )
        .child(
            div()
                .max_w(px(520.0 * UI_SCALE))
                .text_sm()
                .text_center()
                .text_color(rgb(theme.muted))
                .child("Downloads stay on your device. Websites and your network can still see your activity."),
        )
        .into_any_element()
}

fn render_logo(theme: SpaceTheme) -> gpui_kit::AnyElement {
    div()
        .mb(px(28.0 * UI_SCALE))
        .size(px(48.0 * UI_SCALE))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .child(visual::anarc_logo().map_or_else(
            || {
                Icon::new(IconName::Globe)
                    .size(px(32.0 * UI_SCALE))
                    .text_color(rgb(theme.muted))
                    .into_any_element()
            },
            |logo| {
                gpui_kit::img(logo)
                    .size(px(40.0 * UI_SCALE))
                    .into_any_element()
            },
        ))
        .into_any_element()
}

fn render_search_bar(
    this: &Anarc,
    theme: SpaceTheme,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    div()
        .id("new-tab-search-bar")
        .debug_selector(|| "new-tab-search-bar".into())
        .w_full()
        .h(px(50.0 * UI_SCALE))
        .px_4()
        .rounded_full()
        .bg(rgb(visual::card_surface(theme)))
        .border_1()
        .border_color(rgb(theme.border))
        .hover(|s| s.border_color(rgb(theme.border_hover)))
        .shadow_md()
        .flex()
        .items_center()
        .gap_3()
        .cursor_text()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                this.new_tab_search.update(cx, |input, cx| {
                    input.focus(window, cx);
                });
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(if this.private_window {
                    gpui_kit::svg()
                        .data(include_bytes!("../../../../assets/icons/incognito.svg"))
                        .size(px(18.0 * UI_SCALE))
                        .text_color(rgb(theme.text))
                } else {
                    gpui_kit::svg().data(GOOGLE_G_SVG).size(px(18.0 * UI_SCALE))
                }),
        )
        .child(
            div().flex_1().min_w_0().child(
                Input::new(&this.new_tab_search)
                    .id("new-tab-search-input")
                    .w_full()
                    .appearance(false)
                    .text_color(rgb(theme.text)),
            ),
        )
        .into_any_element()
}

fn render_mode_pill(
    id: &'static str,
    label: &'static str,
    active: bool,
    active_bg: gpui_kit::Rgba,
    theme: SpaceTheme,
    target_ask_mode: bool,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_full()
        .text_xs()
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .when(active, |el| el.bg(active_bg).text_color(rgb(theme.text)))
        .when(!active, |el| {
            el.text_color(rgb(theme.muted))
                .hover(|s| s.text_color(rgb(theme.text)))
        })
        .cursor_pointer()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.new_tab_ask_mode = target_ask_mode;
                this.new_tab_search.update(cx, |input, cx| {
                    input.focus(window, cx);
                });
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(label)
        .into_any_element()
}

fn render_quick_icons(theme: SpaceTheme, cx: &mut Context<Anarc>) -> gpui_kit::AnyElement {
    let tile_bg = visual::translucent_surface(theme.surface, 0x45);
    let tile_hover_bg = visual::translucent_surface(theme.surface_hover, 0x70);

    let mut row = div()
        .w_full()
        .mt(px(20.0 * UI_SCALE))
        .flex()
        .items_center()
        .justify_center()
        .gap_2p5()
        .flex_wrap();

    for item in QUICK_ICONS {
        let action = item.action.clone();
        let glyph = match item.glyph {
            QuickIconGlyph::Svg(data) => gpui_kit::svg()
                .data(data)
                .size(px(18.0 * UI_SCALE))
                .text_color(rgb(theme.text))
                .into_any_element(),
            QuickIconGlyph::Icon(icon) => Icon::new(icon)
                .size(px(18.0 * UI_SCALE))
                .text_color(rgb(theme.text))
                .into_any_element(),
        };

        row = row.child(
            div()
                .id(item.id)
                .debug_selector(move || item.id.into())
                .w(px(64.0 * UI_SCALE))
                .py_1p5()
                .rounded_lg()
                .flex()
                .flex_col()
                .items_center()
                .gap_1p5()
                .cursor_pointer()
                .text_color(rgb(theme.muted))
                .hover(move |s| s.text_color(rgb(theme.text)))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        match &action {
                            QuickIconAction::Url(url) => {
                                this.navigate_to(url, window, cx);
                            }
                            QuickIconAction::Page(page) => {
                                this.app_page = Some(*page);
                            }
                            QuickIconAction::Plugins => {
                                this.plugins_menu_open = !this.plugins_menu_open;
                                this.downloads_bubble_open = false;
                            }
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .size(px(40.0 * UI_SCALE))
                        .rounded_xl()
                        .bg(tile_bg)
                        .border_1()
                        .border_color(rgb(theme.border))
                        .hover(move |s| s.bg(tile_hover_bg).border_color(rgb(theme.border_hover)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(glyph),
                )
                .child(div().text_xs().whitespace_nowrap().child(item.label)),
        );
    }

    row.into_any_element()
}

fn render_cards_section(
    theme: SpaceTheme,
    active_tab: NewTabSectionTab,
    cards: Vec<CardEntry>,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    let tab_active_bg = visual::translucent_surface(theme.surface_hover, 0xc8);

    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .mb_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(render_section_tab(
                    "new-tab-section-favorites",
                    "Favorites",
                    active_tab == NewTabSectionTab::Favorites,
                    tab_active_bg,
                    theme,
                    NewTabSectionTab::Favorites,
                    cx,
                ))
                .child(render_section_tab(
                    "new-tab-section-recent",
                    "Recent",
                    active_tab == NewTabSectionTab::Recent,
                    tab_active_bg,
                    theme,
                    NewTabSectionTab::Recent,
                    cx,
                )),
        )
        .child(
            div()
                .id("new-tab-all-actions")
                .px_2()
                .py_1()
                .rounded_md()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(rgb(theme.muted))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(theme.text)))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.open_command_palette(window, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child("All Shortcuts")
                .child(Icon::new(IconName::ChevronRight).size(px(12.0 * UI_SCALE))),
        );

    let mut grid = div().w_full().flex().items_stretch().gap_3();
    for slot in 0..3 {
        if let Some(card) = cards.get(slot) {
            grid = grid.child(render_filled_card(card, theme, cx));
        } else {
            grid = grid.child(render_empty_card_slot(slot, theme));
        }
    }

    div()
        .w_full()
        .mt(px(32.0 * UI_SCALE))
        .flex()
        .flex_col()
        .child(header)
        .child(grid)
        .into_any_element()
}

fn render_section_tab(
    id: &'static str,
    label: &'static str,
    active: bool,
    active_bg: gpui_kit::Rgba,
    theme: SpaceTheme,
    target: NewTabSectionTab,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_full()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .when(active, |el| el.bg(active_bg).text_color(rgb(theme.text)))
        .when(!active, |el| {
            el.bg(visual::translucent_surface(theme.surface, 0x35))
                .text_color(rgb(theme.muted))
                .hover(|s| s.text_color(rgb(theme.text)))
        })
        .cursor_pointer()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.new_tab_section_tab = target;
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(label)
        .into_any_element()
}

fn render_filled_card(
    card: &CardEntry,
    theme: SpaceTheme,
    cx: &mut Context<Anarc>,
) -> gpui_kit::AnyElement {
    let card_bg = visual::translucent_surface(theme.surface, 0x48);
    let card_hover_bg = visual::translucent_surface(theme.surface_hover, 0x68);
    let action = card.action.clone();

    div()
        .id(gpui_kit::SharedString::from(card.id.clone()))
        .flex_1()
        .min_w_0()
        .h(px(136.0 * UI_SCALE))
        .p_4()
        .rounded_xl()
        .bg(card_bg)
        .border_1()
        .border_color(rgb(theme.border))
        .hover(move |s| s.bg(card_hover_bg).border_color(rgb(theme.border_hover)))
        .flex()
        .flex_col()
        .gap_1()
        .cursor_pointer()
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                match &action {
                    CardAction::SwitchTab(tab_id) => {
                        this.activate_tab_in_active_space(tab_id);
                    }
                    CardAction::Navigate(target) => {
                        this.navigate_to(target, window, cx);
                    }
                }
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme.muted))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(card.meta.clone()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme.text))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(card.title.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme.muted))
                .overflow_hidden()
                .child(card.subtitle.clone()),
        )
        .into_any_element()
}

fn render_empty_card_slot(slot: usize, theme: SpaceTheme) -> gpui_kit::AnyElement {
    div()
        .id(gpui_kit::SharedString::from(format!(
            "new-tab-empty-slot-{slot}"
        )))
        .flex_1()
        .min_w_0()
        .h(px(136.0 * UI_SCALE))
        .rounded_xl()
        .border_1()
        .border_dashed()
        .border_color(rgb(theme.border))
        .opacity(0.65)
        .into_any_element()
}

fn collect_cards(this: &Anarc, active_tab: NewTabSectionTab) -> Vec<CardEntry> {
    let mut cards = Vec::new();
    match active_tab {
        NewTabSectionTab::Favorites => {
            for tab in this
                .active_space()
                .tabs
                .iter()
                .filter(|tab| tab.is_kept() && tab.url != "about:blank" && !tab.url.is_empty())
                .take(3)
            {
                let host = crate::shield::url_host(&tab.url).unwrap_or_else(|| "Pinned".to_owned());
                cards.push(CardEntry {
                    id: format!("new-tab-fav-{}", tab.id),
                    meta: host,
                    title: if tab.title.is_empty() {
                        tab.url.clone()
                    } else {
                        tab.title.clone()
                    },
                    subtitle: tab.url.clone(),
                    action: CardAction::SwitchTab(tab.id.clone()),
                });
            }
            if cards.is_empty() {
                cards.push(CardEntry {
                    id: "new-tab-default-google".to_owned(),
                    meta: "google.com".to_owned(),
                    title: "Google Search".to_owned(),
                    subtitle: "Search the web or open any URL from the bar above.".to_owned(),
                    action: CardAction::Navigate("https://www.google.com".to_owned()),
                });
            }
        }
        NewTabSectionTab::Recent => {
            for (idx, query) in this.recent_searches.iter().take(3).enumerate() {
                cards.push(CardEntry {
                    id: format!("new-tab-recent-search-{idx}"),
                    meta: "Recent search".to_owned(),
                    title: query.clone(),
                    subtitle: "Search again with Google".to_owned(),
                    action: CardAction::Navigate(query.clone()),
                });
            }
            if cards.len() < 3 {
                for (space_id, tab) in this.recently_closed_tabs.iter().rev() {
                    if space_id != &this.active_space
                        || tab.url == "about:blank"
                        || tab.url.is_empty()
                    {
                        continue;
                    }
                    let host = crate::shield::url_host(&tab.url)
                        .unwrap_or_else(|| "Closed tab".to_owned());
                    cards.push(CardEntry {
                        id: format!("new-tab-recent-tab-{}", tab.id),
                        meta: host,
                        title: if tab.title.is_empty() {
                            tab.url.clone()
                        } else {
                            tab.title.clone()
                        },
                        subtitle: tab.url.clone(),
                        action: CardAction::Navigate(tab.url.clone()),
                    });
                    if cards.len() >= 3 {
                        break;
                    }
                }
            }
        }
    }
    cards
}
