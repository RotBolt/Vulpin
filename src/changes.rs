use super::*;
use vulpin::git;

#[derive(Default)]
pub(super) struct Changes {
    pub visible: bool,
    pub updating_index: bool,
    pub loading: bool,
    branch: Option<String>,
    pub(super) refresh_pending: bool,
    label: String,
    files: Vec<git::Change>,
    review: Option<(usize, Vec<git::Hunk>)>,
}

impl Studio {
    pub(super) fn toggle_project(&mut self, cx: &mut Context<Self>) {
        self.show_project = !self.show_project;
        if self.show_project {
            if !self.folders.contains_key(Path::new("")) {
                self.scan(PathBuf::new(), cx);
            }
            if let Some(path) = self
                .tabs
                .get(self.active)
                .map(|tab| tab.buffer.path().to_owned())
            {
                self.reveal_in_project(&path, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn reveal_in_project(&mut self, path: &Path, cx: &mut Context<Self>) {
        for folder in path
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            if self.expanded.insert(folder.to_owned()) && !self.folders.contains_key(folder) {
                self.scan(folder.to_owned(), cx);
            }
        }
    }

    pub(super) fn toggle_git(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.changes.visible = !self.changes.visible;
        if self.changes.visible {
            self.visible = false;
            #[cfg(unix)]
            {
                self.builds.visible = false;
                self.agent.visible = false;
            }
            self.refresh_changes(cx);
        }
        if let Some(tab) = self.tabs.get(self.active) {
            tab.state.update(cx, |editor, cx| editor.focus(w, cx));
        } else {
            self.root_focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_changes(&mut self, cx: &mut Context<Self>) {
        if self.changes.loading {
            self.changes.refresh_pending = true;
        } else {
            self.check_git(None, cx);
        }
    }

    fn review_hunks(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.changes.loading {
            return;
        }
        if self.changes.review.take().is_some_and(|(row, _)| row == i) {
            cx.notify();
            return;
        }
        let Some(change) = self.changes.files.get(i).cloned() else {
            return;
        };
        let root = self.project.0.clone();
        self.changes.loading = true;
        self.status = "Reading saved changes…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { git::hunks(&root, &change) });
        cx.spawn(async move |me, cx| {
            let result = task.await;
            let _ = me.update(cx, |s, cx| {
                s.changes.loading = false;
                if std::mem::take(&mut s.changes.refresh_pending) {
                    s.status = "Review closed after refresh".into();
                    s.refresh_changes(cx);
                    return;
                }
                match result {
                    Ok(hunks) => {
                        s.status = format!("Reviewing {}", s.changes.files[i].path.display());
                        s.changes.review = Some((i, hunks));
                    }
                    Err(e) => s.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn change_index(
        &mut self,
        selected: &git::Change,
        hunk: Option<git::Hunk>,
        cx: &mut Context<Self>,
    ) {
        if self.changes.loading || !self.changes.files.contains(selected) {
            return;
        }
        if self.tabs.iter().any(|tab| {
            let path = tab.buffer.path();
            (path == selected.path || Some(path) == selected.original_path.as_deref())
                // A click can arrive before the editor's change notification.
                && (tab.buffer.dirty() || tab.buffer.saved_text()
                    .is_none_or(|saved| tab.state.read(cx).text() != saved))
        }) {
            self.status = format!(
                "Save edits to {} before changing the index",
                selected.path.display()
            );
            cx.notify();
            return;
        }
        self.check_git(Some((selected.clone(), hunk)), cx);
    }

    fn check_git(
        &mut self,
        selected: Option<(git::Change, Option<git::Hunk>)>,
        cx: &mut Context<Self>,
    ) {
        self.changes.loading = true;
        self.changes.updating_index = selected.is_some();
        self.changes.label = if selected.is_some() {
            "Updating index…"
        } else {
            "Checking Git…"
        }
        .into();
        self.changes.files.clear();
        self.changes.branch = None;
        self.changes.review = None;
        cx.notify();
        let root = self.project.0.clone();
        let task = cx.background_executor().spawn(async move {
            let message = selected.map(|(change, hunk)| {
                let result = if let Some(hunk) = hunk {
                    git::apply_hunk(&root, &change, &hunk).map(|_| {
                        if hunk.staged() {
                            "Unstaged hunk in"
                        } else {
                            "Staged hunk in"
                        }
                    })
                } else if change.can_stage() {
                    git::stage(&root, &change).map(|_| "Staged")
                } else {
                    git::unstage(&root, &change).map(|_| "Unstaged")
                };
                match result {
                    Ok(verb) => format!("{verb} {}", change.path.display()),
                    Err(e) => format!("Index unchanged · {e}"),
                }
            });
            (message, git::status(&root))
        });
        cx.spawn(async move |me, cx| {
            let (message, status) = task.await;
            let _ = me.update(cx, |s, cx| {
                if let Some(message) = message {
                    s.status = message;
                }
                let changes = &mut s.changes;
                changes.loading = false;
                changes.updating_index = false;
                if std::mem::take(&mut changes.refresh_pending) {
                    s.refresh_changes(cx);
                    return;
                }
                changes.label = match status {
                    Ok(Some(status)) => {
                        changes.branch = Some(status.branch.clone());
                        changes.files = status.changes;
                        if changes.files.is_empty() {
                            format!("{}  ·  Clean working tree", status.branch)
                        } else {
                            status.branch
                        }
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
    fn hunk_row(change: &git::Change, index: usize, hunk: &git::Hunk, cx: &Context<Studio>) -> Div {
        let mut lines = hunk.text().lines();
        let verb = if hunk.staged() {
            "Unstage hunk"
        } else {
            "Stage hunk"
        };
        let selected = change.clone();
        let patch = hunk.clone();
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .justify_between()
            .px_2()
            .h(px(30.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ui_color(DIM))
                    .child(lines.next().unwrap_or_default().to_string()),
            )
            .child(
                div()
                    .id((verb, index))
                    .test_support()
                    .flex_shrink_0()
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .hover(|d| d.bg(ui_color(EDGE)))
                    .text_color(ui_color(BLUE))
                    .child(verb)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.change_index(&selected, Some(patch.clone()), cx)
                    })),
            );
        div().bg(ui_color(BG)).pb_1().child(header).child(
            div()
                .id(("patch", index))
                .overflow_x_scroll()
                .font_family(panels::MONO)
                .text_size(px(12.))
                .line_height(px(18.))
                .whitespace_nowrap()
                .children(lines.map(|line| {
                    let (fg, bg) = if line.starts_with('+') {
                        (0x99e3b2, 0x20382e)
                    } else if line.starts_with('-') {
                        (0xffb2a1, 0x402a2d)
                    } else {
                        (DIM, BG)
                    };
                    div()
                        .px_2()
                        .text_color(ui_color(fg))
                        .bg(ui_color(bg))
                        .child(line.to_string())
                })),
        )
    }

    pub(super) fn panel(&self, active: Option<&Path>, cx: &Context<Studio>) -> Div {
        let mut entries = div().id("changes").flex_1().min_h_0().overflow_y_scroll();
        let mut staged = Vec::new();
        let mut conflicts = Vec::new();
        let mut unstaged = Vec::new();
        let mut protected = Vec::new();
        let mut partial = Vec::new();
        for (i, change) in self.files.iter().take(200).enumerate() {
            if change.conflicted() {
                conflicts.push(i);
            } else if change.can_unstage() {
                staged.push(i);
            } else if change.can_stage() {
                unstaged.push(i);
            } else if change.supports_hunks() {
                partial.push(i);
            } else {
                protected.push(i);
            }
        }
        for (title, group, color) in [
            ("Conflicts", conflicts, 0xecc585),
            ("Staged", staged, 0x91d5ab),
            ("Changes", unstaged, BLUE),
            ("Partially staged", partial, 0xecc585),
            ("Review in Git", protected, 0xf09a85),
        ] {
            if group.is_empty() {
                continue;
            }
            entries = entries.child(
                div()
                    .px_3()
                    .py_2()
                    .mt_1()
                    .border_t_1()
                    .border_color(ui_color(EDGE))
                    .text_color(ui_color(DIM))
                    .child(format!("{title}    {}", group.len())),
            );
            for i in group {
                let change = &self.files[i];
                let path = change.path.clone();
                let label = match &change.original_path {
                    Some(old) => format!("{} → {}", old.display(), path.display()),
                    None => path.display().to_string(),
                };
                let code = String::from_utf8_lossy(&change.xy).replace('.', "");
                let mut row = div()
                    .flex()
                    .items_center()
                    .h(px(29.))
                    .pl_3()
                    .pr_2()
                    .gap_1()
                    .hover(|d| d.bg(ui_color(EDGE)))
                    .child(
                        div()
                            .font_family(panels::MONO)
                            .text_color(ui_color(color))
                            .w(px(21.))
                            .flex_shrink_0()
                            .child(code),
                    )
                    .child(
                        div()
                            .id(("change", i))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .cursor_pointer()
                            .child(label.escape_debug().to_string())
                            .on_click(cx.listener(move |s, _, w, cx| s.open(path.clone(), w, cx))),
                    );
                let review = self.review.as_ref().filter(|(row, _)| *row == i);
                if !change.conflicted() {
                    let path = change.path.clone();
                    row = row.child(
                        div()
                            .id(("file-diff", i))
                            .test_support()
                            .cursor_pointer()
                            .flex_shrink_0()
                            .px_1()
                            .py_1()
                            .rounded_sm()
                            .hover(|d| d.bg(ui_color(BG)))
                            .child("Diff")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.inspect_file(path.clone(), false, w, cx)
                            })),
                    );
                }
                if change.supports_hunks() {
                    row = row.child(
                        div()
                            .id(("diff", i))
                            .test_support()
                            .cursor_pointer()
                            .flex_shrink_0()
                            .text_color(ui_color(if review.is_some() { BLUE } else { INK }))
                            .px_1()
                            .py_1()
                            .rounded_sm()
                            .hover(|d| d.bg(ui_color(BG)))
                            .child(if review.is_some() { "Hide" } else { "Hunks" })
                            .on_click(cx.listener(move |s, _, _, cx| s.review_hunks(i, cx))),
                    );
                }
                if change.can_stage() || change.can_unstage() {
                    let verb = if change.can_stage() {
                        "Stage"
                    } else {
                        "Unstage"
                    };
                    let selected = change.clone();
                    row = row.child(
                        div()
                            .id((verb, i))
                            .test_support()
                            .flex_shrink_0()
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .hover(|d| d.bg(ui_color(BG)))
                            .text_color(ui_color(color))
                            .child(verb)
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.change_index(&selected, None, cx)),
                            ),
                    );
                } else if change.conflicted() && matches!(&change.xy, b"AA" | b"UU") {
                    let selected = change.clone();
                    row = row.child(
                        div()
                            .id(("resolve", i))
                            .test_support()
                            .cursor_pointer()
                            .flex_shrink_0()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .hover(|d| d.bg(ui_color(BG)))
                            .text_color(ui_color(color))
                            .child("Resolve")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.review_conflict(selected.clone(), w, cx)
                            })),
                    );
                } else if !change.supports_hunks() {
                    let reason = if change.conflicted() {
                        "Review in Git"
                    } else if change.staged() && change.unstaged() {
                        "Partial"
                    } else {
                        "Read only"
                    };
                    row = row.child(
                        div()
                            .text_color(ui_color(DIM))
                            .flex_shrink_0()
                            .child(reason),
                    );
                }
                entries = entries.child(row);
                if let Some((_, hunks)) = review {
                    entries = entries.children(
                        hunks
                            .iter()
                            .enumerate()
                            .map(|(j, h)| Self::hunk_row(change, j, h, cx)),
                    );
                }
            }
        }
        if self.files.len() > 200 {
            entries = entries.child(
                div()
                    .px_3()
                    .text_color(ui_color(DIM))
                    .child(format!("Showing 200 of {} paths", self.files.len())),
            );
        }
        let next = self
            .files
            .iter()
            .filter(|change| !change.conflicted() || matches!(&change.xy, b"AA" | b"UU"))
            .min_by_key(|change| {
                let current = active.is_some_and(|path| path == change.path);
                (!current, !change.conflicted(), !change.unstaged())
            })
            .cloned();
        let header = div()
            .min_h(px(38.))
            .py_1()
            .flex_wrap()
            .flex_shrink_0()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Git"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(ui_color(BLUE))
                    .child(self.label.clone()),
            )
            .child(div().flex_1())
            .when_some(next, |header, change| {
                let label = if change.conflicted() {
                    "Review conflict"
                } else {
                    "Review change"
                };
                header.child(
                    workbench::control("git-review-next", label)
                        .accessibility_label(format!("{label}: {}", change.path.display()))
                        .bg(ui_color(0x324561))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if change.conflicted() {
                                s.review_conflict(change.clone(), w, cx);
                            } else {
                                s.inspect_file(
                                    change.path.clone(),
                                    change.staged() && !change.unstaged(),
                                    w,
                                    cx,
                                );
                            }
                        })),
                )
            })
            .child(action("Refresh").on_click(cx.listener(|s, _, _, cx| s.refresh_changes(cx))))
            .child(action("Hide").on_click(cx.listener(|s, _, w, cx| s.toggle_git(w, cx))));
        div()
            .flex_shrink_0()
            .size_full()
            .min_h_0()
            .bg(ui_color(PANEL))
            .flex()
            .flex_col()
            .child(header)
            .child(entries)
            .when(self.branch.is_some(), |panel| {
                panel.child(
                    div()
                        .flex_shrink_0()
                        .px_2()
                        .py_1()
                        .border_t_1()
                        .border_color(ui_color(EDGE))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            action("Repository history")
                                .on_click(cx.listener(|s, _, w, cx| s.repo_history(w, cx))),
                        )
                        .child(
                            action("Branches").on_click(
                                cx.listener(|s, _, w, cx| s.open_repository(false, w, cx)),
                            ),
                        )
                        .child(
                            action("Review commit").on_click(
                                cx.listener(|s, _, w, cx| s.open_repository(true, w, cx)),
                            ),
                        ),
                )
            })
    }
}
