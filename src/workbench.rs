//! The editor is the default surface. Tools appear when opened or needed.
use super::*;
use gpui_kit::base::Button;

pub(crate) fn control(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    let label = label.into();
    Button::new(id)
        .accessibility_label(label.clone())
        .px_2()
        .h(px(28.))
        .flex()
        .items_center()
        .flex_shrink_0()
        .rounded_sm()
        .text_color(ui_color(INK))
        .hover(|s| s.bg(ui_color(EDGE)))
        .child(label)
}

pub(crate) fn choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Button {
    control(id, label)
        .border_1()
        .border_color(rgba(0x00000000))
        .selected(active)
        .styles(|styles| {
            styles.selected(|s| {
                s.border_color(ui_color(BLUE))
                    .bg(ui_color(0x324561))
                    .text_color(ui_color(INK))
            })
        })
}

pub(crate) fn outlined(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    control(id, label).border_1().border_color(ui_color(EDGE))
}

impl Studio {
    pub(super) fn workbench_header(&self, cx: &Context<Self>) -> Div {
        let bar = div()
            .h(panels::HEADER_HEIGHT)
            .flex_shrink_0()
            .flex()
            .items_center()
            .px_3()
            .gap_2()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(div().text_color(ui_color(BLUE)).child("◩"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name(&self.project.0)),
            )
            .child(
                control("tools-files", "Project")
                    .when(self.show_project, |d| d.bg(ui_color(EDGE)))
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_project(cx))),
            )
            .child(div().flex_1())
            .child(
                control("workbench-commands", "Commands").on_click(cx.listener(|s, _, w, cx| {
                    s.show_palette(w, cx);
                })),
            );
        #[cfg(unix)]
        let bar = bar
            .child(
                control("workbench-delegate", "Activity").on_click(cx.listener(|s, _, w, cx| {
                    s.toggle_agent(w, cx);
                })),
            )
            .when(self.agent.has_proposal(), |bar| {
                bar.child(
                    control("workbench-review", "Review 1")
                        .bg(ui_color(0x352f27))
                        .text_color(ui_color(0xecc585))
                        .on_click(cx.listener(|s, _, w, cx| s.show_agent(w, cx))),
                )
            });
        bar
    }

    pub(super) fn workbench_status(&self, cx: &Context<Self>) -> Div {
        let message = self.tabs.get(self.active).map_or_else(
            || self.status.clone(),
            |tab| {
                if Path::new(&self.status) == tab.buffer.path() {
                    if tab.buffer.dirty() {
                        "Unsaved changes".into()
                    } else {
                        String::new()
                    }
                } else {
                    self.status.clone()
                }
            },
        );
        div()
            .flex()
            .h(panels::STATUS_HEIGHT)
            .flex_shrink_0()
            .items_center()
            .bg(ui_color(BG))
            .px_2()
            .gap_2()
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ui_color(DIM))
                    .child(message),
            )
            .child(self.tool_shelf(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_right()
                    .truncate()
                    .text_color(ui_color(DIM))
                    .child(
                        self.tabs
                            .get(self.active)
                            .map(|tab| language(tab.buffer.path()))
                            .unwrap_or(""),
                    ),
            )
    }

    pub(super) fn tool_shelf(&self, cx: &Context<Self>) -> Stateful<Div> {
        let shelf = div()
            .id("workbench-shelf")
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .rounded_full()
            .border_1()
            .border_color(ui_color(EDGE))
            .bg(ui_color(PANEL))
            .child(
                choice("tools-git", "Git", self.changes.visible).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.toggle_git(w, cx);
                    },
                )),
            )
            .child(
                choice("tools-terminal", "Terminal", self.visible).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.terminal(w, cx);
                    },
                )),
            );
        #[cfg(unix)]
        let shelf = shelf
            .child(
                choice(
                    "tools-build",
                    self.builds.label(),
                    self.builds.active_tool() == Some("Build"),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.show_build_tasks(w, cx);
                })),
            )
            .child(
                choice(
                    "tools-kotlin",
                    "Kotlin",
                    self.builds.active_tool() == Some("Kotlin"),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.show_kotlin_tools(w, cx);
                })),
            )
            .child(
                choice(
                    "tools-devices",
                    "Devices",
                    self.builds.active_tool() == Some("Devices"),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.show_devices(w, cx);
                })),
            )
            .child(
                choice(
                    "tools-preview",
                    "Preview",
                    self.builds.active_tool() == Some("Preview"),
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    s.show_preview(w, cx);
                })),
            );
        shelf.child(
            choice("tools-preferences", "Preferences", self.show_preferences).on_click(
                cx.listener(|s, _, w, cx| {
                    s.show_preferences(w, cx);
                }),
            ),
        )
    }

    pub(super) fn tool_visible(&self) -> bool {
        #[cfg(unix)]
        if self.builds.visible {
            return true;
        }
        self.changes.visible || self.visible
    }

    pub(super) fn project_width(&self, viewport: Size<Pixels>) -> Pixels {
        if self.show_project {
            self.panels.extent(Panel::Project, viewport)
        } else {
            px(0.)
        }
    }

    pub(super) fn tool_width(&self, viewport: Size<Pixels>, sidebar: Pixels) -> Pixels {
        let available = size(viewport.width - sidebar, viewport.height);
        if !self.tool_visible() || available.width < px(640.) {
            px(0.)
        } else {
            self.panels.extent(Panel::Tool, available)
        }
    }

    #[cfg(unix)]
    pub(super) fn review_width(&self, viewport: Size<Pixels>, sidebar: Pixels) -> Pixels {
        if !self.agent.visible || self.tool_visible() {
            return px(0.);
        }
        let available = size(viewport.width - sidebar, viewport.height);
        let min = if self.split.is_some() {
            px(990.)
        } else {
            px(728.)
        };
        if available.width < min {
            return px(0.);
        }
        self.panels.extent(Panel::Review, available)
    }
}
