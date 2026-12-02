//! Sidebar folders section with git-tree connectors.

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
            .filter(|folder| !(dragging_folder && dragged_folder_source == Some(folder.id.as_str())))
            .cloned()
            .collect();
        let mut folders_section = div()
            .id("folders-section")
            .flex_none()
            .w_full()
            .mt_2()
            .flex()
            .flex_col()
            .gap_1()
            .on_mouse_exit(cx.listener(|this, _, _, cx| {
                if this.folder_drag_hovered_id.take().is_some() || this.folder_drag_hover_after {
                    this.folder_drag_hover_after = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .child(
                        div()
                            .text_color(rgb(theme.muted))
                            .child(Icon::new(IconName::Folder).size(px(12.0 * UI_SCALE))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.muted))
                            .child("Spaces"),
                    )
                    .child(
                        div()
                            .id("new-folder-button")
                            .size(px(18.0 * UI_SCALE))
                            .rounded_md()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(theme.muted))
                            .hover(move |style| {
                                style
                                    .bg(crate::ui::visual::translucent_surface(
                                        theme.surface_hover,
                                        0x40,
                                    ))
                                    .text_color(rgb(theme.text))
                            })
                            .child(Icon::new(IconName::FolderPlus).size(px(13.0 * UI_SCALE)))
                            .on_click(cx.listener(
                                |this, event: &gpui_kit::ClickEvent, window, cx| {
                                    this.open_create_folder_modal(
                                        None,
                                        event.position(),
                                        window,
                                        cx,
                                    );
                                    cx.notify();
                                },
                            )),
                    ),
            );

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
                let block = render_folder_block(folder, members, active_tab_id, theme, cx);
                folders_section = folders_section.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .child(slot)
                        .child(block),
                );
            } else {
                folders_section = folders_section.child(render_folder_block(
                    folder,
                    members,
                    active_tab_id,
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
        folders_section
    }
}

fn render_folder_block(
    folder: &Folder,
    members: Vec<SidebarTab>,
    active_tab_id: Option<&str>,
    theme: visual::SpaceTheme,
    cx: &mut Context<Anarc>,
) -> impl IntoElement {
    let folder_id = folder.id.clone();
    let toggle_id = folder.id.clone();
    let context_id = folder.id.clone();
    let drop_folder_id = folder.id.clone();
    let before_folder_id = folder.id.clone();
    let after_folder_id = folder.id.clone();
    let drag_folder_id = folder.id.clone();
    let folder_name = folder.name.clone();
    let expanded = folder.expanded;

    let mut folder_block = div()
        .id(format!("folder-block-{folder_id}"))
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(format!("folder-{folder_id}"))
                .relative()
                .w_full()
                .h(px(visual::TAB_ROW_HEIGHT))
                .cursor_pointer()
                .active(|style| style.opacity(0.92))
                .child(
                    div()
                        .w_full()
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(px(visual::SIDEBAR_ROW_GAP))
                        .px(px(visual::SIDEBAR_ROW_PADDING_X))
                        .rounded_lg()
                        .hover(|row| {
                            row.bg(crate::ui::visual::translucent_surface(
                                theme.surface_hover,
                                0x40,
                            ))
                        })
                        .child(
                            div().text_color(rgb(theme.muted)).child(
                                Icon::new(if expanded {
                                    IconName::FolderOpen
                                } else {
                                    IconName::Folder
                                })
                                .size(px(14.0 * UI_SCALE)),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .text_color(rgb(theme.text))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(folder_name),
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
                .drag_over::<TabDrag>(move |style, _, _, _| {
                    style.bg(crate::ui::visual::translucent_surface(theme.surface, 0x30))
                })
                .on_drop::<TabDrag>(cx.listener(move |this, drag: &TabDrag, _window, cx| {
                    this.move_tab_to_folder(&drag.tab_id, &drop_folder_id);
                    cx.notify();
                }))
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

    if expanded && !members.is_empty() {
        // Git-tree style connector: a vertical line drops from the
        // folder row and a short tick branches into each tab.
        let tree_indent = visual::SIDEBAR_ROW_PADDING_X + 7.0 * UI_SCALE;
        let mut members_tree = div()
            .id(format!("folder-tree-{folder_id}"))
            .relative()
            .w_full()
            .flex()
            .flex_col();
        for (id, title, favicon) in &members {
            members_tree = members_tree.child(
                div()
                    .relative()
                    .w_full()
                    .child(section_tab_row(
                        id.clone(),
                        title.clone(),
                        favicon.clone(),
                        active_tab_id == Some(id.as_str()),
                        false,
                        theme,
                        tree_indent,
                        cx,
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(px(tree_indent - UI_SCALE))
                            .top(px(visual::TAB_ROW_HEIGHT / 2.0))
                            .w(px(visual::SIDEBAR_ROW_PADDING_X + UI_SCALE))
                            .h(px(1.0))
                            .bg(rgb(theme.border)),
                    ),
            );
        }
        members_tree = members_tree.child(
            div()
                .absolute()
                .left(px(tree_indent))
                .top_0()
                .w(px(1.0 * UI_SCALE))
                .h(px(
                    visual::TAB_ROW_HEIGHT * members.len() as f32 - visual::TAB_ROW_HEIGHT / 2.0
                ))
                .bg(rgb(theme.border)),
        );
        folder_block = folder_block.child(members_tree);
    }

    folder_block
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
