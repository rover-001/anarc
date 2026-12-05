use super::*;

impl Anarc {
    pub(super) fn render_dialogs(
        &mut self,
        theme: visual::SpaceTheme,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let mut overlays = Vec::new();
        if let Some(modal) = &self.space_modal {
            let is_edit = matches!(modal.mode, SpaceModalMode::Edit { .. });
            let title = if is_edit {
                "Edit Profile"
            } else {
                "Create Profile"
            };
            let action_label = if is_edit { "Save" } else { "Create" };
            let current_selected_icon = modal.selected_icon.clone();
            let current_color = modal.theme_draft.color;
            let modal_theme = visual::theme_for_space(&modal.theme_draft);

            const PROFILE_SWATCHES: &[u32] = &[
                0xf5f5f5, // white
                0xf43f5e, // coral red
                0xf97316, // orange
                0xf59e0b, // amber
                0x10b981, // green
                0x3b82f6, // blue
                0x8b5cf6, // purple
                0xec4899, // pink
            ];

            let card_width = 376.0 * UI_SCALE;

            let mut swatch_row = div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap_2();
            for (idx, &swatch) in PROFILE_SWATCHES.iter().enumerate() {
                let is_selected = current_color == swatch;
                swatch_row = swatch_row.child(
                    div()
                        .id(format!("profile-color-swatch-{idx}"))
                        .size(px(28.0 * UI_SCALE))
                        .rounded_full()
                        .p(px(2.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_2()
                        .border_color(if is_selected {
                            gpui_kit::rgba((modal_theme.text << 8) | 0xe8)
                        } else {
                            gpui_kit::rgba(0x00000000)
                        })
                        .hover(|s| {
                            s.border_color(gpui_kit::rgba((modal_theme.text << 8) | 0x80))
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(modal) = &mut this.space_modal {
                                modal.theme_draft.color = swatch;
                                modal.theme_draft.theme_colors = vec![swatch];
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .size_full()
                                .rounded_full()
                                .bg(rgb(swatch))
                                .border_1()
                                .border_color(gpui_kit::rgba(0xffffff22)),
                        ),
                );
            }

            let card = div()
                .id("space-popover-card")
                .occlude()
                .w(px(card_width))
                .bg(visual::glass_modal_surface(modal_theme))
                .border_1()
                .border_color(visual::glass_panel_border(modal_theme))
                .rounded_2xl()
                .shadow_lg()
                .p_5()
                .flex()
                .flex_col()
                .gap_4()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(modal_theme.text))
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(visual::panel_muted(modal_theme)))
                                        .child("Color"),
                                )
                                .child(
                                    div()
                                        .id("space-edit-theme")
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .text_xs()
                                        .text_color(rgb(visual::panel_muted(modal_theme)))
                                        .hover(move |s| {
                                            s.bg(visual::translucent_surface(
                                                modal_theme.surface_hover,
                                                0x40,
                                            ))
                                            .text_color(rgb(modal_theme.text))
                                        })
                                        .active(|s| s.opacity(0.85))
                                        .cursor_pointer()
                                        .child("Custom…")
                                        .on_click(cx.listener(
                                            |this, event: &gpui_kit::ClickEvent, window, cx| {
                                                this.open_theme_editor(
                                                    event.position(),
                                                    true,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        )),
                                ),
                        )
                        .child(swatch_row),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(visual::panel_muted(modal_theme)))
                                .child("Profile name"),
                        )
                        .child(
                            div()
                                .id("space-name-input-container")
                                .w_full()
                                .px_2()
                                .py_1p5()
                                .rounded_lg()
                                .border_1()
                                .border_color(visual::glass_panel_border(modal_theme))
                                .bg(gpui_kit::rgba((modal_theme.base << 8) | 0x90))
                                .cursor_text()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(modal) = &this.space_modal {
                                        modal.name_input.update(cx, |input, cx| {
                                            input.focus(window, cx);
                                        });
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    Input::new(&modal.name_input)
                                        .id("space-name-input")
                                        .w_full()
                                        .appearance(false),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(visual::panel_muted(modal_theme)))
                                .child("Icon"),
                        )
                        .child({
                            let mut icons_grid = div()
                                .id("svg-picker-grid")
                                .max_h(px(96.0 * UI_SCALE))
                                .overflow_y_scroll()
                                .p_1p5()
                                .rounded_lg()
                                .bg(visual::translucent_surface(modal_theme.surface, 0x24))
                                .border_1()
                                .border_color(visual::glass_panel_border(modal_theme))
                                .flex()
                                .flex_wrap()
                                .justify_start()
                                .gap_1p5();
                            for (i, &icon) in SPACE_ICONS.iter().enumerate() {
                                let is_selected = icon == current_selected_icon;
                                let icon_str = icon.to_string();
                                icons_grid = icons_grid.child(
                                    div()
                                        .id(format!("space-icon-choice-{i}"))
                                        .size(px(26.0 * UI_SCALE))
                                        .rounded_lg()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(if is_selected {
                                            visual::translucent_surface(modal_theme.accent, 0x3a)
                                        } else {
                                            visual::translucent_surface(modal_theme.surface, 0x24)
                                        })
                                        .border_1()
                                        .border_color(if is_selected {
                                            gpui_kit::rgba((modal_theme.accent << 8) | 0xff)
                                        } else {
                                            visual::glass_panel_border(modal_theme)
                                        })
                                        .text_color(rgb(modal_theme.accent))
                                        .hover(|s| {
                                            s.bg(visual::translucent_surface(
                                                modal_theme.surface_hover,
                                                0x60,
                                            ))
                                            .text_color(rgb(visual::tint_rgb(
                                                modal_theme.accent,
                                                0xffffff,
                                                0.3,
                                            )))
                                        })
                                        .active(|s| s.opacity(0.85))
                                        .cursor_pointer()
                                        .child(space_switcher::render_space_icon(icon))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(modal) = &mut this.space_modal {
                                                modal.selected_icon = icon_str.clone();
                                            }
                                            cx.notify();
                                        })),
                                );
                            }
                            icons_grid
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .pt_2()
                        .flex_shrink_0()
                        .child(
                            div()
                                .id("popover-cancel-btn")
                                .flex_shrink_0()
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .bg(visual::translucent_surface(modal_theme.surface, 0x28))
                                .border_1()
                                .border_color(visual::glass_panel_border(modal_theme))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(modal_theme.text))
                                .hover(move |s| {
                                    s.bg(visual::translucent_surface(
                                        modal_theme.surface_hover,
                                        0x48,
                                    ))
                                })
                                .active(|s| s.opacity(0.85))
                                .cursor_pointer()
                                .child("Cancel")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.space_modal = None;
                                    this.focus_browser(window, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("popover-commit-btn")
                                .flex_shrink_0()
                                .px_4()
                                .py_1p5()
                                .rounded_lg()
                                .bg(rgb(modal_theme.accent))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(modal_theme.base))
                                .hover(|s| {
                                    s.bg(rgb(visual::tint_rgb(modal_theme.accent, 0xffffff, 0.22)))
                                })
                                .active(|s| s.opacity(0.85))
                                .cursor_pointer()
                                .child(action_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.commit_space_modal(cx);
                                    cx.notify();
                                })),
                        ),
                );

            let animated_card = card.with_spring(
                "space-popover-entrance",
                ui::motion::popover().enter(),
                move |popover, progress| {
                    popover
                        .w(px(card_width * (0.96 + 0.04 * progress)))
                        .opacity(ui::motion::clamp_percentage(progress))
                },
            );

            overlays.push(
                div()
                    .id("space-popover-dismiss-layer")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(gpui_kit::rgba(0x00000070))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.space_modal = None;
                            this.focus_browser(window, cx);
                            cx.notify();
                        }),
                    )
                    .child(animated_card)
                    .into_any_element(),
            );
        }

        if let Some(modal) = &self.folder_modal {
            overlays.push(
                div()
                    .id("folder-popover-dismiss-layer")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.folder_modal = None;
                            this.focus_browser(window, cx);
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            );
            let is_rename = matches!(modal.mode, FolderModalMode::Rename { .. });
            let title = if is_rename {
                "Rename Space"
            } else {
                "New Space"
            };
            let action_label = if is_rename { "Save" } else { "Create" };
            let popover = div()
                .id("folder-popover-card")
                .occlude()
                .absolute()
                .top(px(modal.anchor_y - 12.0 * UI_SCALE))
                .left(px(modal.anchor_x + 12.0 * UI_SCALE))
                .w(px(224.0 * UI_SCALE))
                .bg(visual::glass_panel_surface(theme))
                .border_1()
                .border_color(visual::glass_panel_border(theme))
                .rounded_xl()
                .shadow_lg()
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.text))
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(visual::panel_muted(theme)))
                                .child("Name"),
                        )
                        .child(
                            div()
                                .id("folder-name-input-container")
                                .w_full()
                                .px_0()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(rgb(theme.border))
                                .bg(crate::ui::visual::translucent_surface(theme.surface, 0x30))
                                .cursor_text()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(modal) = &this.folder_modal {
                                        modal.name_input.update(cx, |input, cx| {
                                            input.focus(window, cx);
                                        });
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    Input::new(&modal.name_input)
                                        .id("folder-name-input")
                                        .w_full()
                                        .appearance(false),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .pt_1()
                        .child(
                            div()
                                .id("folder-popover-cancel-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .text_xs()
                                .text_color(rgb(visual::panel_muted(theme)))
                                .hover(move |style| {
                                    style
                                        .bg(crate::ui::visual::translucent_surface(
                                            theme.surface_hover,
                                            0x40,
                                        ))
                                        .text_color(rgb(theme.text))
                                })
                                .active(|s| s.opacity(0.85))
                                .cursor_pointer()
                                .child("Cancel")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.folder_modal = None;
                                    this.focus_browser(window, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("folder-popover-commit-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(rgb(theme.accent))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme.base))
                                .hover(|style| style.bg(rgb(0xb4bcff)))
                                .active(|s| s.opacity(0.85))
                                .cursor_pointer()
                                .child(action_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.commit_folder_modal(cx);
                                    cx.notify();
                                })),
                        ),
                );
            overlays.push(
                popover
                    .with_spring(
                        "folder-popover-entrance",
                        ui::motion::popover().enter(),
                        |popover, progress| {
                            popover
                                .w(px(224.0 * UI_SCALE * (0.96 + 0.04 * progress)))
                                .opacity(ui::motion::clamp_percentage(progress))
                        },
                    )
                    .into_any_element(),
            );
        }

        overlays
    }
}
