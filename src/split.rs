//! A pair of distinct tabs. Only the active pane changes when opening a file.
use super::*;

pub(super) struct Split {
    pub other: Option<usize>,
    pub right_active: bool,
}

impl Studio {
    pub(super) fn toggle_split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        if self.split.take().is_none() {
            self.split = Some(Split {
                other: (self.tabs.len() > 1).then(|| (self.active + 1) % self.tabs.len()),
                right_active: false,
            });
        }
        self.select(self.active, w, cx);
        if self.split.is_some() && self.tabs.len() == 1 {
            self.show_picker(Mode::Files, w, cx);
        }
    }

    pub(super) fn focus_other(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(split) = &self.split {
            if let Some(i) = split.other {
                self.select(i, w, cx)
            } else {
                self.show_picker(Mode::Files, w, cx)
            }
        }
    }

    pub(super) fn select_pane(&mut self, next: usize) {
        if let Some(split) = &mut self.split
            && next != self.active
            && (split.other.is_none() || split.other == Some(next))
        {
            split.other = Some(self.active);
            split.right_active = !split.right_active;
        }
    }

    fn pane(&self, i: usize, cx: &Context<Self>) -> Div {
        let t = &self.tabs[i];
        let active = self.active == i;
        let mut pane = div()
            .relative()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col();
        if self.split.is_some() {
            pane = pane.child(
                div()
                    .id(("pane", i))
                    .test_support()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .h(px(30.))
                    .flex_shrink_0()
                    .bg(ui_color(if active { 0x293245 } else { PANEL }))
                    .border_t_1()
                    .border_color(ui_color(if active { BLUE } else { EDGE }))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(ui_color(if active { INK } else { DIM }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .flex_shrink_0()
                            .max_w(relative(0.58))
                            .child(name(t.buffer.path())),
                    )
                    .when_some(
                        t.buffer
                            .path()
                            .parent()
                            .filter(|path| !path.as_os_str().is_empty()),
                        |pane, path| {
                            pane.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(ui_color(DIM))
                                    .child(path.display().to_string()),
                            )
                        },
                    )
                    .when(t.buffer.dirty(), |d| d.child("●"))
                    .on_click(cx.listener(move |s, _, w, cx| s.select(i, w, cx))),
            );
        }
        pane.child(
            div()
                .capture_any_mouse_down(cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if e.button == MouseButton::Left
                        && (s.active != i
                            || s.palette.is_some()
                            || s.picker.is_some()
                            || s.crumbs.is_some())
                    {
                        s.select(i, w, cx);
                    }
                }))
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .font_family(panels::MONO)
                .text_size(px(14.))
                .child(Editor::new(&t.state).h(relative(1.)).bordered(false)),
        )
    }

    pub(super) fn editors(
        &self,
        mut size: Size<Pixels>,
        sidebar: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let Some(split) = &self.split else {
            return self.pane(self.active, cx).flex_1();
        };
        let (left, right) = if split.right_active {
            (split.other.unwrap_or(self.active), Some(self.active))
        } else {
            (self.active, split.other)
        };
        size.width -= sidebar;
        let first = self.panels.extent(Panel::Split, size);
        let second = if let Some(i) = right {
            self.pane(i, cx)
        } else {
            div().flex().items_center().justify_center().child(
                action("Choose second file")
                    .on_click(cx.listener(|s, _, w, cx| s.show_picker(Mode::Files, w, cx))),
            )
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(
                self.pane(left, cx)
                    .w(first)
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(ui_color(EDGE))
                    .child(Panel::Split.handle(cx)),
            )
            .child(second.flex_1())
    }
}
