//! Sidebar Dia-style collapsible space cards and ephemeral Agent space card.

use super::super::*;
use super::SidebarTab;

impl Anarc {
    pub(super) fn render_folders_section(
        &self,
        theme: visual::SpaceTheme,
        active_tab_id: Option<&str>,
        tabs: &[SidebarTab],
        stored_split_pair: Option<&SplitPair>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_space = self.active_space();
        let dragging_folder = cx.has_active_drag() && self.folder_drag_source_id.is_some();
        let dragged_folder_source = self.folder_drag_source_id.as_deref();
        let hovered_folder_id = self.folder_drag_hovered_id.as_deref();
        let hovered_after = self.folder_drag_hover_after;
        let visible_folders: Vec<_> = active_space
            .folders
            .iter()
            .filter(|folder| {
                !(dragging_folder && dragged_folder_source == Some(folder.id.as_str()))
            })
            .cloned()
            .collect();
        let mut folders_section = div()
            .id("folders-section")
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0 * UI_SCALE))
            .on_mouse_exit(cx.listener(|this, _, _, cx| {
                if this.folder_drag_hovered_id.take().is_some() || this.folder_drag_hover_after {
                    this.folder_drag_hover_after = false;
                    cx.notify();
                }
            }));

        for (index, folder) in visible_folders.iter().enumerate() {
            let members = tabs
                .iter()
                .filter(|(id, _, _)| {
                    let is_split =
                        stored_split_pair.is_some_and(|pair| pair.panes().contains(&id.as_str()));
                    let in_folder = active_space
                        .tabs
                        .iter()
                        .find(|tab| tab.id == *id)
                        .is_some_and(|tab| {
                            !tab.is_pinned() && tab.folder.as_deref() == Some(folder.id.as_str())
                        });
                    !is_split && in_folder
                })
                .cloned()
                .collect::<Vec<_>>();
            if dragging_folder {
                let prev_id = index
                    .checked_sub(1)
                    .and_then(|i| visible_folders.get(i))
                    .map(|f| f.id.as_str());
                let slot_active = (hovered_folder_id == Some(folder.id.as_str()) && !hovered_after)
                    || (prev_id.is_some() && hovered_folder_id == prev_id && hovered_after);
                let slot = folder_drop_slot(
                    format!("before-{}", folder.id),
                    folder.id.clone(),
                    false,
                    slot_active,
                    theme,
                    cx,
                );
                let block = render_space_card(
                    folder,
                    members,
                    active_tab_id,
                    self.added_tab.as_ref(),
                    active_space,
                    theme,
                    cx,
                );
                folders_section = folders_section
                    .child(div().w_full().flex().flex_col().child(slot).child(block));
            } else {
                folders_section = folders_section.child(render_space_card(
                    folder,
                    members,
                    active_tab_id,
                    self.added_tab.as_ref(),
                    active_space,
                    theme,
                    cx,
                ));
            }
        }
        if dragging_folder && let Some(last_folder) = visible_folders.last() {
            let slot_active = hovered_folder_id == Some(last_folder.id.as_str()) && hovered_after;
            folders_section = folders_section.child(folder_drop_slot(
                format!("after-{}", last_folder.id),
                last_folder.id.clone(),
                true,
                slot_active,
                theme,
                cx,
            ));
        }

        if let Some(agent_space) = self.agent_space()
            && !agent_space.tabs.is_empty()
        {
            folders_section =
                folders_section.child(self.render_agent_space_card(agent_space, theme, cx));
        }

        folders_section
    }

    fn render_agent_space_card(
        &self,
        agent_space: &Space,
        theme: visual::SpaceTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = agent_space.tabs.len();
        let expanded = self.agent_group_expanded;
        let watching_tab_id = self.watching_agent_tab.as_deref();

        let card_bg = visual::tint_rgb(theme.base, theme.text, 0.045);
        let mut card = div()
            .id("agent-space-card")
            .debug_selector(|| "agent-space-card".into())
            .w_full()
            .rounded(px(10.0 * UI_SCALE))
            .bg(rgb(card_bg))
            .p(px(5.0 * UI_SCALE))
            .flex()
            .flex_col()
            .gap(px(1.0 * UI_SCALE))
            .child(
                div()
                    .id("agent-space-header")
                    .w_full()
                    .h(px(24.0 * UI_SCALE))
                    .px(px(6.0 * UI_SCALE))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap(px(6.0 * UI_SCALE))
                    .cursor_pointer()
                    .group("agent-card-header")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.agent_group_expanded = !this.agent_group_expanded;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(5.0 * UI_SCALE))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(rgb(theme.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.text))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format!("🤖 Agent ({count})")),
                    )
                    .child(
                        div()
                            .id("agent-space-cleanup")
                            .occlude()
                            .size(px(16.0 * UI_SCALE))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .opacity(0.55)
                            .group_hover("agent-card-header", |style| style.opacity(1.0))
                            .text_color(rgb(theme.muted))
                            .hover(move |style| {
                                style
                                    .bg(crate::ui::visual::translucent_surface(
                                        theme.surface_hover,
                                        0x40,
                                    ))
                                    .text_color(rgb(theme.text))
                            })
                            .active(|style| style.opacity(0.8))
                            .child(Icon::new(IconName::X).size(px(11.0 * UI_SCALE)))
                            .on_mouse_down(
                                gpui_kit::MouseButton::Left,
                                cx.listener(|_, _, _, cx| cx.stop_propagation()),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cleanup_agent_space(None, Some(false));
                                cx.stop_propagation();
                                cx.notify();
                            })),
                    ),
            );

        if !agent_space.tabs.is_empty() {
            let count = agent_space.tabs.len();
            let target_h = count as f32 * (26.0 * UI_SCALE)
                + count.saturating_sub(1) as f32 * (3.0 * UI_SCALE);
            let mut body = div()
                .id("agent-space-body")
                .w_full()
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(3.0 * UI_SCALE));
            for tab in &agent_space.tabs {
                let tab_id = tab.id.clone();
                let watch_id = tab.id.clone();
                let close_id = tab.id.clone();
                let is_watching = watching_tab_id == Some(tab.id.as_str());
                let title = if tab.title.trim().is_empty() {
                    tab.url.clone()
                } else {
                    tab.title.clone()
                };
                let favicon = self.engine.get_favicon_image(&tab.id, Some(&tab.url));
                let row_group = format!("agent-tab-row-{tab_id}");
                let close_group = row_group.clone();
                body = body.child(
                    div()
                        .id(format!("agent-tab-{tab_id}"))
                        .w_full()
                        .h(px(26.0 * UI_SCALE))
                        .pl(px(11.0 * UI_SCALE))
                        .pr(px(6.0 * UI_SCALE))
                        .rounded_lg()
                        .flex()
                        .items_center()
                        .gap(px(6.0 * UI_SCALE))
                        .cursor_pointer()
                        .group(row_group)
                        .when(is_watching, |row| {
                            row.bg(crate::ui::visual::translucent_surface(theme.surface, 0x2a))
                        })
                        .when(!is_watching, |row| {
                            row.hover(|row| {
                                row.bg(crate::ui::visual::translucent_surface(
                                    theme.surface_hover,
                                    0x24,
                                ))
                            })
                        })
                        .active(move |row| {
                            row.bg(crate::ui::visual::translucent_surface(theme.surface, 0x48))
                                .opacity(0.86)
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.watch_agent_tab(&watch_id);
                            cx.notify();
                        }))
                        .child(if SettingsSection::from_settings_url(&tab.url).is_some() {
                            crate::ui::sidebar::rows::settings_tab_icon()
                        } else {
                            tab_list::favicon(favicon)
                        })
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(if is_watching { theme.text } else { theme.muted }))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(title),
                        )
                        .when(tab.agent_failed, |row| {
                            row.child(
                                div()
                                    .size(px(5.0 * UI_SCALE))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(rgb(0xf59e0b)),
                            )
                        })
                        .child(
                            div()
                                .id(format!("close-agent-tab-{tab_id}"))
                                .size(px(15.0 * UI_SCALE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(close_group, |style| style.opacity(1.0))
                                .text_color(rgb(theme.muted))
                                .active(|style| style.opacity(0.8))
                                .child(Icon::new(IconName::X).size(px(11.0 * UI_SCALE)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.close_tab_by_id(&close_id);
                                    cx.stop_propagation();
                                    cx.notify();
                                })),
                        ),
                );
            }
            card = card.child(
                body.with_spring(
                    "agent-space-body-reveal",
                    SpringAnimation::new(ui::motion::toggle().config())
                        .to(if expanded { 1.0 } else { 0.0 })
                        .with_epsilon(0.01),
                    move |el, progress| {
                        let progress = ui::motion::clamp_percentage(progress);
                        el.h(px(target_h * progress))
                            .pt(px(6.0 * UI_SCALE * progress))
                            .opacity(progress)
                    },
                ),
            );
        }

        card
    }
}

fn render_space_card(
    folder: &Folder,
    members: Vec<SidebarTab>,
    active_tab_id: Option<&str>,
    added_tab: Option<&(String, String, Instant)>,
    active_space: &Space,
    theme: visual::SpaceTheme,
    cx: &mut Context<Anarc>,
) -> impl IntoElement {
    let folder_id = folder.id.clone();
    let toggle_id = folder.id.clone();
    let add_tab_folder_id = folder.id.clone();
    let menu_folder_id = folder.id.clone();
    let context_id = folder.id.clone();
    let drop_folder_id = folder.id.clone();
    let before_folder_id = folder.id.clone();
    let after_folder_id = folder.id.clone();
    let drag_folder_id = folder.id.clone();
    let folder_name = folder.name.clone();
    let folder_icon = folder.icon.clone();
    let expanded = folder.expanded;
    let header_group = format!("space-card-header-{folder_id}");
    let header_group_add = header_group.clone();
    let header_group_menu = header_group.clone();
    let header_group_chevron = header_group.clone();

    let debug_block_id = folder_id.clone();
    let card_bg = visual::tint_rgb(theme.base, theme.text, 0.045);
    let mut card = div()
        .id(format!("folder-block-{folder_id}"))
        .debug_selector(move || format!("folder-block-{debug_block_id}"))
        .w_full()
        .rounded(px(10.0 * UI_SCALE))
        .bg(rgb(card_bg))
        .p(px(5.0 * UI_SCALE))
        .flex()
        .flex_col()
        .gap(px(1.0 * UI_SCALE))
        .drag_over::<TabDrag>(move |style, _, _, _| {
            style.bg(rgb(visual::tint_rgb(theme.base, theme.text, 0.08)))
        })
        .on_drop::<TabDrag>(cx.listener(move |this, drag: &TabDrag, _window, cx| {
            this.move_tab_to_folder(&drag.tab_id, &drop_folder_id);
            cx.notify();
        }))
        .child(
            div()
                .id(format!("folder-{folder_id}"))
                .debug_selector({
                    let fid = folder_id.clone();
                    move || format!("folder-header-{fid}")
                })
                .relative()
                .w_full()
                .h(px(24.0 * UI_SCALE))
                .cursor_pointer()
                .group(header_group)
                .child(
                    div()
                        .w_full()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(5.0 * UI_SCALE))
                        .px(px(6.0 * UI_SCALE))
                        .rounded_md()
                        .when_some(folder_icon, |row, icon| {
                            row.child(div().text_xs().flex_shrink_0().child(icon))
                        })
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme.text))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(folder_name),
                        )
                        .child(
                            div()
                                .id(format!("space-card-add-tab-{folder_id}"))
                                .size(px(16.0 * UI_SCALE))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(header_group_add, |style| style.opacity(1.0))
                                .text_color(rgb(theme.muted))
                                .hover(move |style| {
                                    style
                                        .bg(crate::ui::visual::translucent_surface(
                                            theme.surface_hover,
                                            0x40,
                                        ))
                                        .text_color(rgb(theme.text))
                                })
                                .active(|style| style.opacity(0.8))
                                .child(Icon::new(IconName::Plus).size(px(11.0 * UI_SCALE)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.add_tab_in_folder(&add_tab_folder_id);
                                    this.address.update(cx, |input, cx| {
                                        input.set_value("", window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.stop_propagation();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id(format!("space-card-menu-{folder_id}"))
                                .size(px(16.0 * UI_SCALE))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(header_group_menu, |style| style.opacity(1.0))
                                .text_color(rgb(theme.muted))
                                .hover(move |style| {
                                    style
                                        .bg(crate::ui::visual::translucent_surface(
                                            theme.surface_hover,
                                            0x40,
                                        ))
                                        .text_color(rgb(theme.text))
                                })
                                .active(|style| style.opacity(0.8))
                                .child(Icon::new(IconName::Ellipsis).size(px(11.0 * UI_SCALE)))
                                .on_click(cx.listener(
                                    move |this, event: &gpui_kit::ClickEvent, window, cx| {
                                        let viewport = window.viewport_size();
                                        let width = 180.0 * UI_SCALE;
                                        let height = 150.0 * UI_SCALE;
                                        let x = f32::from(event.position().x).min(
                                            (f32::from(viewport.width) - width - 8.0).max(8.0),
                                        );
                                        let y = f32::from(event.position().y).min(
                                            (f32::from(viewport.height) - height - 8.0).max(8.0),
                                        );
                                        this.folder_context_menu = Some(FolderContextMenu {
                                            folder_id: menu_folder_id.clone(),
                                            x,
                                            y,
                                            width,
                                            height,
                                        });
                                        cx.stop_propagation();
                                        cx.notify();
                                    },
                                )),
                        )
                        .child(
                            div()
                                .size(px(16.0 * UI_SCALE))
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.0)
                                .group_hover(header_group_chevron, |style| style.opacity(1.0))
                                .text_color(rgb(theme.muted))
                                .child(
                                    Icon::new(if expanded {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    })
                                    .size(px(11.0 * UI_SCALE)),
                                ),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(folder) = this
                        .active_space_mut()
                        .folders
                        .iter_mut()
                        .find(|folder| folder.id == toggle_id)
                    {
                        folder.expanded = !folder.expanded;
                    }
                    this.save_state();
                    cx.notify();
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        let (x, y, width, height) = tab_context_menu_position(event, window);
                        this.folder_context_menu = Some(FolderContextMenu {
                            folder_id: context_id.clone(),
                            x,
                            y,
                            width,
                            height,
                        });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child({
                    let hover_view = cx.weak_entity();
                    let hover_id = before_folder_id.clone();
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .w_full()
                        .h(px(visual::TAB_ROW_HEIGHT * 0.5))
                        .drag_over::<FolderDrag>(move |style, _, _, app| {
                            hover_view
                                .update(app, |this, cx| {
                                    if this.folder_drag_hovered_id.as_deref()
                                        != Some(hover_id.as_str())
                                        || this.folder_drag_hover_after
                                    {
                                        this.folder_drag_hovered_id = Some(hover_id.clone());
                                        this.folder_drag_hover_after = false;
                                        cx.notify();
                                    }
                                })
                                .ok();
                            style
                        })
                        .on_drop::<FolderDrag>(cx.listener(
                            move |this, drag: &FolderDrag, _window, cx| {
                                this.reorder_folder_relative(
                                    &drag.folder_id,
                                    &before_folder_id,
                                    false,
                                );
                                cx.notify();
                            },
                        ))
                })
                .child({
                    let hover_view = cx.weak_entity();
                    let hover_id = after_folder_id.clone();
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .w_full()
                        .h(px(visual::TAB_ROW_HEIGHT * 0.5))
                        .drag_over::<FolderDrag>(move |style, _, _, app| {
                            hover_view
                                .update(app, |this, cx| {
                                    if this.folder_drag_hovered_id.as_deref()
                                        != Some(hover_id.as_str())
                                        || !this.folder_drag_hover_after
                                    {
                                        this.folder_drag_hovered_id = Some(hover_id.clone());
                                        this.folder_drag_hover_after = true;
                                        cx.notify();
                                    }
                                })
                                .ok();
                            style
                        })
                        .on_drop::<FolderDrag>(cx.listener(
                            move |this, drag: &FolderDrag, _window, cx| {
                                this.reorder_folder_relative(
                                    &drag.folder_id,
                                    &after_folder_id,
                                    true,
                                );
                                cx.notify();
                            },
                        ))
                })
                .on_drag(
                    FolderDrag {
                        folder_id: drag_folder_id,
                        expanded,
                    },
                    {
                        let drag_view = cx.weak_entity();
                        move |drag: &FolderDrag, pointer_offset, _window, cx: &mut gpui_kit::App| {
                            drag_view
                                .update(cx, |this, cx| {
                                    this.folder_drag_source_id = Some(drag.folder_id.clone());
                                    this.folder_drag_hovered_id = None;
                                    this.folder_drag_hover_after = false;
                                    this.space_drag_source_id = None;
                                    this.kept_drag_source_id = None;
                                    this.kept_drag_hovered_tab = None;
                                    this.kept_drag_hover_after = false;
                                    this.kept_section_drag_hovered = false;
                                    cx.notify();
                                })
                                .ok();
                            let expanded = drag.expanded;
                            cx.new(|_| FolderDragGhost {
                                expanded,
                                pointer_offset,
                            })
                        }
                    },
                ),
        );

    if !members.is_empty() {
        let count = members.len();
        let target_h =
            count as f32 * (26.0 * UI_SCALE) + count.saturating_sub(1) as f32 * (3.0 * UI_SCALE);
        let mut members_list = div()
            .id(format!("folder-tree-{folder_id}"))
            .w_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(3.0 * UI_SCALE));
        for (id, title, favicon) in &members {
            let is_new = added_tab.is_some_and(|(s, tid, started)| {
                s == &active_space.id
                    && tid == id
                    && started.elapsed() < ui::motion::row_enter().duration()
            });
            let row = section_tab_row(
                id.clone(),
                title.clone(),
                favicon.clone(),
                active_tab_id == Some(id.as_str()),
                true,
                active_space.tabs.iter().any(|tab| {
                    tab.id == *id && SettingsSection::from_settings_url(&tab.url).is_some()
                }),
                true,
                theme,
                5.0 * UI_SCALE,
                cx,
            );
            if is_new {
                members_list =
                    members_list.child(div().w_full().overflow_hidden().child(row).with_spring(
                        format!("folder-tab-enter-{id}"),
                        ui::motion::row_enter().enter(),
                        |el, progress| {
                            let progress = ui::motion::clamp_percentage(progress);
                            el.h(px(26.0 * UI_SCALE * progress)).opacity(progress)
                        },
                    ));
            } else {
                members_list = members_list.child(row);
            }
        }
        card = card.child(
            members_list.with_spring(
                format!("folder-tree-reveal-{folder_id}"),
                SpringAnimation::new(ui::motion::toggle().config())
                    .to(if expanded { 1.0 } else { 0.0 })
                    .with_epsilon(0.01),
                move |el, progress| {
                    let progress = ui::motion::clamp_percentage(progress);
                    el.h(px(target_h * progress))
                        .pt(px(6.0 * UI_SCALE * progress))
                        .opacity(progress)
                },
            ),
        );
    }

    card
}

fn folder_drop_slot(
    slot_id: String,
    anchor: String,
    after: bool,
    active: bool,
    theme: visual::SpaceTheme,
    cx: &mut Context<Anarc>,
) -> impl IntoElement + use<> {
    let hover_view = cx.weak_entity();
    let hover_anchor = anchor.clone();
    div()
        .id(format!("folder-drop-slot-{slot_id}"))
        .flex_none()
        .w_full()
        .rounded_lg()
        .border_1()
        .border_dashed()
        .border_color(rgb(theme.border_hover))
        .drag_over::<FolderDrag>(move |style, _, _, app| {
            hover_view
                .update(app, |this, cx| {
                    if this.folder_drag_hovered_id.as_deref() != Some(hover_anchor.as_str())
                        || this.folder_drag_hover_after != after
                    {
                        this.folder_drag_hovered_id = Some(hover_anchor.clone());
                        this.folder_drag_hover_after = after;
                        cx.notify();
                    }
                })
                .ok();
            style.border_color(rgb(theme.accent))
        })
        .on_drop::<FolderDrag>(cx.listener(move |this, drag: &FolderDrag, _window, cx| {
            this.reorder_folder_relative(&drag.folder_id, &anchor, after);
            cx.notify();
        }))
        .with_spring(
            format!("folder-drop-slot-height-{slot_id}"),
            SpringAnimation::new(crate::ui::motion::tab_reorder().config())
                .to(if active { 1.0 } else { 0.0 })
                .with_epsilon(0.01),
            move |slot, progress| {
                let progress = crate::ui::motion::clamp_percentage(progress);
                slot.h(px(visual::TAB_ROW_HEIGHT * progress))
                    .mb(px(4.0 * UI_SCALE * progress))
                    .opacity(progress)
            },
        )
}
