//! Web page context menu overlay (copy, save link, paste, select all, nav).

use super::super::*;
use super::dismiss_backdrop;

const COPY_SELECTION_FALLBACK_SCRIPT: &str = r#"(function() {
    try {
        const anarcLog = window.__anarc_log || console.log.bind(console);
        function getSel() {
            let text = window.getSelection ? window.getSelection().toString() : '';
            if (text) return text;
            let el = document.activeElement;
            while (el) {
                if (el.shadowRoot && el.shadowRoot.activeElement) {
                    el = el.shadowRoot.activeElement;
                    continue;
                }
                if ('selectionStart' in el && 'selectionEnd' in el && typeof el.value === 'string') {
                    const start = Math.min(el.selectionStart, el.selectionEnd);
                    const end = Math.max(el.selectionStart, el.selectionEnd);
                    if (end > start) return el.value.substring(start, end);
                }
                if (el.contentDocument && el.contentDocument.getSelection) {
                    const ifr = el.contentDocument.getSelection().toString();
                    if (ifr) return ifr;
                }
                break;
            }
            return '';
        }
        const s = getSel();
        if (s) {
            anarcLog("[ANARC_CB_COPY]" + encodeURIComponent(s));
        }
    } catch (_) {}
})();"#;

fn web_menu_item(
    id: &'static str,
    theme: visual::SpaceTheme,
    icon: IconName,
    label: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let item = div()
        .id(id)
        .px_2()
        .py_1p5()
        .rounded_md()
        .text_sm()
        .text_color(rgb(theme.text))
        .hover(move |style| {
            style.bg(crate::ui::visual::translucent_surface(
                theme.surface_hover,
                0x40,
            ))
        })
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_2()
        .child(Icon::new(icon))
        .child(label);
    #[cfg(test)]
    let item = item.debug_selector(move || id.to_string());
    item
}

impl Anarc {
    pub(super) fn render_web_context_menu(
        &mut self,
        theme: visual::SpaceTheme,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let menu = self.web_context_menu.as_ref()?;
        let menu_tab_id = menu.tab_id.clone();
        let menu_x = menu.x;
        let menu_y = menu.y;
        let selection_text = menu.selection_text.clone();
        let link_url = menu.link_url.clone();
        let image_url = menu.image_url.clone();
        let download_url = menu.download_url.clone();

        let menu_layer = dismiss_backdrop(
            "web-context-dismiss-layer",
            |this, _, _| {
                this.web_context_menu = None;
            },
            cx,
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(|this, _, window, cx| {
                this.web_context_menu = None;
                if this.app_page.is_none() {
                    this.focus_browser(window, cx);
                }
                cx.notify();
            }),
        );

        let mut panel = div()
            .id("web-context-menu-panel")
            .occlude()
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .absolute()
            .left(px(menu_x))
            .top(px(menu_y))
            .w(px(196.0 * UI_SCALE))
            .bg(visual::glass_panel_surface(theme))
            .border_1()
            .border_color(visual::glass_panel_border(theme))
            .rounded_xl()
            .shadow_lg()
            .p_1p5()
            .flex()
            .flex_col()
            .gap_0p5();

        if selection_text.is_some() || image_url.is_none() {
            let copy_id = menu_tab_id.clone();
            let copy_link_fallback = if selection_text.is_none() {
                link_url.clone()
            } else {
                None
            };
            panel = panel.child(
                web_menu_item("ctx-web-copy", theme, IconName::Copy, "Copy").on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(text) = this.engine.get_selected_text(&copy_id) {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                text.clone(),
                            ));
                            crate::engine::clipboard::write_system_clipboard(&text);
                            this.engine.copy(&copy_id);
                            this.engine
                                .execute_script(&copy_id, COPY_SELECTION_FALLBACK_SCRIPT);
                        } else if let Some(ref l_url) = copy_link_fallback {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                l_url.clone(),
                            ));
                            crate::engine::clipboard::write_system_clipboard(l_url);
                        } else {
                            this.engine.copy(&copy_id);
                            this.engine
                                .execute_script(&copy_id, COPY_SELECTION_FALLBACK_SCRIPT);
                        }
                        this.web_context_menu = None;
                        cx.notify();
                    },
                )),
            );
        }

        if let Some(img_url) = image_url.clone() {
            let copy_img_id = menu_tab_id.clone();
            let copy_img_url = img_url.clone();
            let addr_img_url = img_url.clone();
            let save_img_id = menu_tab_id.clone();
            panel = panel
                .child(
                    web_menu_item("ctx-web-copy-image", theme, IconName::Copy, "Copy image")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.engine.copy_image(&copy_img_id, &copy_img_url);
                            this.web_context_menu = None;
                            cx.notify();
                        })),
                )
                .child(
                    web_menu_item(
                        "ctx-web-copy-image-addr",
                        theme,
                        IconName::Copy,
                        "Copy image address",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            addr_img_url.clone(),
                        ));
                        crate::engine::clipboard::write_system_clipboard(&addr_img_url);
                        this.web_context_menu = None;
                        cx.notify();
                    })),
                )
                .child(
                    web_menu_item(
                        "ctx-web-save-image",
                        theme,
                        IconName::Download,
                        "Save image as...",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.engine.start_download(&save_img_id, &img_url);
                        this.web_context_menu = None;
                        cx.notify();
                    })),
                );
        }

        if let Some(l_url) = link_url.clone() {
            let copy_link_url = l_url.clone();
            panel = panel.child(
                web_menu_item(
                    "ctx-web-copy-link",
                    theme,
                    IconName::Copy,
                    "Copy link address",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                        copy_link_url.clone(),
                    ));
                    crate::engine::clipboard::write_system_clipboard(&copy_link_url);
                    this.web_context_menu = None;
                    cx.notify();
                })),
            );
            if image_url.as_deref() != Some(l_url.as_str()) {
                let save_link_id = menu_tab_id.clone();
                panel = panel.child(
                    web_menu_item(
                        "ctx-web-save-link",
                        theme,
                        IconName::Download,
                        "Save link as...",
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.engine.start_download(&save_link_id, &l_url);
                        this.web_context_menu = None;
                        cx.notify();
                    })),
                );
            }
        } else if image_url.is_none()
            && let Some(url) = download_url
        {
            let save_id = menu_tab_id.clone();
            panel = panel.child(
                web_menu_item(
                    "ctx-web-save-link",
                    theme,
                    IconName::Download,
                    "Save link as...",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.engine.start_download(&save_id, &url);
                    this.web_context_menu = None;
                    cx.notify();
                })),
            );
        }

        let paste_id = menu_tab_id.clone();
        let select_all_id = menu_tab_id.clone();
        let reload_id = menu_tab_id.clone();
        let back_id = menu_tab_id.clone();
        let fwd_id = menu_tab_id;

        panel =
            panel
                .child(
                    web_menu_item("ctx-web-paste", theme, IconName::Clipboard, "Paste").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.paste_clipboard_into_tab(&paste_id, cx);
                            this.web_context_menu = None;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    web_menu_item("ctx-web-select-all", theme, IconName::Check, "Select All")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.engine.select_all(&select_all_id);
                            this.web_context_menu = None;
                            cx.notify();
                        })),
                )
                .child(div().h(px(1.0)).mx_1().my_0p5().bg(rgb(theme.border)))
                .child(
                    web_menu_item("ctx-web-reload", theme, IconName::RotateCw, "Reload").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.engine.reload(&reload_id, false);
                            this.web_context_menu = None;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    web_menu_item("ctx-web-back", theme, IconName::ArrowLeft, "Back").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.engine.go_back(&back_id);
                            this.web_context_menu = None;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    web_menu_item("ctx-web-forward", theme, IconName::ArrowRight, "Forward")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.engine.go_forward(&fwd_id);
                            this.web_context_menu = None;
                            cx.notify();
                        })),
                );

        Some(menu_layer.child(panel).into_any_element())
    }
}
