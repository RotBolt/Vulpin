use super::*;
use strand::git;

#[derive(Default)]
pub(super) struct Changes {
    pub visible: bool,
    loading: bool,
    label: String,
    files: Vec<git::Change>,
}

impl Studio {
    pub(super) fn toggle_project(&mut self, cx: &mut Context<Self>) {
        self.show_project = self.changes.visible || !self.show_project;
        self.changes.visible = false;
        cx.notify();
    }

    pub(super) fn toggle_git(&mut self, cx: &mut Context<Self>) {
        self.show_project = !self.show_project || !self.changes.visible;
        self.changes.visible = self.show_project;
        if self.changes.visible {
            self.refresh_changes(cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_changes(&mut self, cx: &mut Context<Self>) {
        if self.changes.loading {
            return;
        }
        self.changes.loading = true;
        self.changes.label = "Checking Git…".into();
        self.changes.files.clear();
        cx.notify();
        let root = self.project.0.clone();
        let task = cx
            .background_executor()
            .spawn(async move { git::status(&root) });
        cx.spawn(async move |me, cx| {
            let status = task.await;
            let _ = me.update(cx, |s, cx| {
                let changes = &mut s.changes;
                changes.loading = false;
                changes.label = match status {
                    Ok(Some(status)) => {
                        changes.files = status.changes;
                        format!("{}  ·  {} changes", status.branch, changes.files.len())
                    }
                    Ok(None) => "Open a Git worktree root".into(),
                    Err(e) => e.to_string(),
                };
                cx.notify()
            });
        })
        .detach();
    }
}

impl Changes {
    pub(super) fn panel(&self, cx: &Context<Studio>) -> Div {
        let mut entries = div().id("changes").flex_1().min_h_0().overflow_y_scroll();
        // Bound layout work on large checkouts. Full status remains available in the library.
        for (i, change) in self.files.iter().take(200).enumerate() {
            let path = change.path.clone();
            let color = if change.conflicted() {
                0xf09a85
            } else if change.staged() {
                0x91d5ab
            } else {
                BLUE
            };
            let code = String::from_utf8_lossy(&change.xy).replace('.', " ");
            entries = entries.child(
                div()
                    .id(("change", i))
                    .test_support()
                    .h(px(27.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(EDGE)))
                    .child(
                        div()
                            .font_family("Menlo")
                            .text_color(rgb(color))
                            .w(px(22.))
                            .flex_shrink_0()
                            .child(code),
                    )
                    .child(div().truncate().child(path.display().to_string()))
                    .on_click(cx.listener(move |s, _, w, cx| s.open(path.clone(), w, cx))),
            );
        }
        if self.files.len() > 200 {
            entries = entries.child(
                div()
                    .px_3()
                    .text_color(rgb(DIM))
                    .child("Showing first 200 paths"),
            );
        }
        div()
            .w(px(278.))
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(EDGE))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(39.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Git changes")
                    .child(
                        action("Refresh")
                            .on_click(cx.listener(|s, _, _, cx| s.refresh_changes(cx))),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_2()
                    .text_color(rgb(BLUE))
                    .child(self.label.clone()),
            )
            .child(entries)
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(rgb(DIM))
                    .child("Index / disk   ·   ?? untracked"),
            )
    }
}
