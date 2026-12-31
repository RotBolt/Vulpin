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

impl Studio {
    pub(super) fn workbench_header(&self, cx: &Context<Self>) -> Div {
        let bar = div()
            .h(px(44.))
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
                control("workbench-delegate", "Delegate").on_click(cx.listener(|s, _, w, cx| {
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
        let status = div()
            .flex()
            .h(panels::STATUS_HEIGHT)
            .flex_shrink_0()
            .items_center()
            .border_t_1()
            .border_color(ui_color(EDGE))
            .bg(ui_color(PANEL))
            .px_2()
            .gap_2()
            .text_size(px(12.))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(ui_color(DIM))
                    .child(message),
            );
        #[cfg(unix)]
        let status = status.when(self.builds.label() != "Build", |status| {
            status.child(
                control("workbench-build-status", self.builds.label())
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_build(w, cx))),
            )
        });
        status
            .child(
                div().text_color(ui_color(DIM)).child(
                    self.tabs
                        .get(self.active)
                        .map(|tab| language(tab.buffer.path()))
                        .unwrap_or(""),
                ),
            )
            .child(
                control("workbench-tools", "Tools")
                    .when(self.tools_open, |button| button.bg(ui_color(EDGE)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.tools_open = !s.tools_open;
                        cx.notify();
                    })),
            )
    }

    pub(super) fn tool_shelf(&self, cx: &Context<Self>) -> Stateful<Div> {
        let shelf = div()
            .id("workbench-shelf")
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(ui_color(EDGE))
            .bg(ui_color(PANEL))
            .child(
                control("tools-git", "Git").on_click(cx.listener(|s, _, w, cx| {
                    s.tools_open = false;
                    s.toggle_git(w, cx);
                })),
            )
            .child(
                control("tools-terminal", "Terminal").on_click(cx.listener(|s, _, w, cx| {
                    s.tools_open = false;
                    s.terminal(w, cx);
                })),
            );
        #[cfg(unix)]
        let shelf = shelf
            .child(
                control("tools-build", "Build").on_click(cx.listener(|s, _, w, cx| {
                    s.show_build_tasks(w, cx);
                })),
            )
            .child(
                control("tools-kotlin", "Kotlin").on_click(cx.listener(|s, _, w, cx| {
                    s.show_kotlin_tools(w, cx);
                })),
            )
            .child(
                control("tools-devices", "Devices").on_click(cx.listener(|s, _, w, cx| {
                    s.show_devices(w, cx);
                })),
            )
            .child(
                control("tools-preview", "Preview").on_click(cx.listener(|s, _, w, cx| {
                    s.show_preview(w, cx);
                })),
            );
        shelf.child(
            control("tools-preferences", "Preferences").on_click(cx.listener(|s, _, w, cx| {
                s.show_preferences(w, cx);
            })),
        )
    }

    pub(super) fn bottom_visible(&self) -> bool {
        #[cfg(unix)]
        if self.builds.visible {
            return true;
        }
        self.changes.visible || self.visible
    }

    #[cfg(unix)]
    pub(super) fn review_width(&self, viewport: Size<Pixels>, sidebar: Pixels) -> Pixels {
        if !self.agent.visible || self.builds.visible || self.visible {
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
