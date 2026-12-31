//! Resolve individual marker blocks into a preview. Only the editor can write
//! a file. Staging always starts from a fresh review of the saved result.
use super::*;
use gpui_kit::component::scroll::Scrollbar;
use std::{ops::Range, sync::Arc};
use strand::git::{
    Change,
    conflicts::{self, Choice, Review},
};

const AMBER: u32 = 0xecc585;
const GREEN: u32 = 0x99e3b2;

pub(super) struct Resolution {
    review: Arc<Review>,
    draft: Option<String>,
    blocks: Vec<Range<usize>>,
    current: usize,
    panes: [Pane; 3],
    message: String,
}

impl Studio {
    // A change event can lag a click. Check the live text and last saved
    // snapshot, both when opening a review and before using its result.
    fn conflict_blocker(
        &self,
        path: &Path,
        working: Option<&str>,
        cx: &Context<Self>,
    ) -> Option<&'static str> {
        let tab = self.tabs.iter().find(|t| t.buffer.path() == path)?;
        if tab
            .buffer
            .saved_text()
            .is_none_or(|saved| tab.state.read(cx).text() != saved)
        {
            return Some("Save your edits before resolving this conflict");
        }
        if working.is_some() && tab.buffer.saved_text() != working {
            return Some("File changed on disk. Close the old tab and refresh Git.");
        }
        None
    }

    pub(super) fn review_conflict(
        &mut self,
        change: Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.changes.loading {
            return;
        }
        if let Some(message) = self.conflict_blocker(&change.path, None, cx) {
            self.status = format!("{} · {message}", change.path.display());
            cx.notify();
            return;
        }
        self.open_request += 1;
        let request = self.open_request;
        self.status = "Reading conflict…".into();
        self.changes.loading = true;
        cx.notify();
        let root = self.project.0.clone();
        let task = cx
            .background_executor()
            .spawn(async move { conflicts::review(&root, &change) });
        cx.spawn_in(w, async move |me, cx| {
            let result = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                s.changes.loading = false;
                if std::mem::take(&mut s.changes.refresh_pending) {
                    s.status = "Git changed. Review the refreshed file.".into();
                    s.refresh_changes(cx);
                    return;
                }
                if request != s.open_request || !s.changes.visible {
                    return;
                }
                match result {
                    Ok(review) => {
                        if let Some(message) =
                            s.conflict_blocker(&review.path, Some(&review.working), cx)
                        {
                            s.status = message.into();
                        } else {
                            s.picker = None;
                            s.crumbs = None;
                            s.palette = None;
                            s.confirm = false;
                            s.root_focus.focus(w, cx);
                            s.resolution = Some(Resolution::new(review));
                        }
                    }
                    Err(e) => s.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn leave_resolution(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.changes.updating_index {
            self.resolution = None;
            self.select(self.active, w, cx);
        }
    }

    fn use_resolution(&mut self, stage: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.resolution else { return };
        if self.changes.loading {
            return;
        }
        let review = view.review.clone();
        if let Some(message) = self.conflict_blocker(&review.path, Some(&review.working), cx) {
            self.leave_resolution(w, cx);
            self.status = message.into();
            return;
        }
        if !stage {
            let draft = self.resolution.take().and_then(|v| v.draft);
            self.mount(
                File {
                    path: review.path.clone(),
                    saved: review.working.clone(),
                },
                w,
                cx,
            );
            if let Some(text) = draft {
                let tab = &mut self.tabs[self.active];
                tab.state
                    .update(cx, |editor, cx| editor.replace_all(text, w, cx));
                tab.buffer.changed();
            }
            self.status = "Save the result, then choose Resolve in Git to review and stage".into();
            cx.notify();
            return;
        }
        if view.draft.is_some() || conflicts::has_markers(&review.working) {
            return;
        }
        self.changes.loading = true;
        self.changes.updating_index = true;
        cx.notify();
        let root = self.project.0.clone();
        let task = cx.background_executor().spawn(async move {
            match conflicts::stage(&root, &review) {
                Ok(()) => format!("Staged resolution for {}", review.path.display()),
                Err(e) => format!("Index unchanged · {e}"),
            }
        });
        cx.spawn_in(w, async move |me, cx| {
            let message = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                s.changes.loading = false;
                s.changes.updating_index = false;
                s.changes.refresh_pending = false;
                s.leave_resolution(w, cx);
                s.status = message;
                s.refresh_changes(cx);
            });
        })
        .detach();
    }
}

// Only the visible rows need display strings. Byte offsets refer to one of
// the Git blobs, the saved file or the in-memory draft.
struct Pane {
    rows: Vec<Range<usize>>,
    columns: usize,
    scroll: UniformListScrollHandle,
}

impl Pane {
    fn new(text: &str) -> Self {
        let mut start = 0;
        let mut columns = 0;
        let rows = text
            .split_inclusive('\n')
            .map(|line| {
                let content = line.trim_end_matches(['\n', '\r']);
                let range = start..start + content.len();
                start += line.len();
                columns = columns.max(
                    content
                        .chars()
                        .map(|c| match c {
                            '\t' => 4,
                            c if c.is_ascii() => 1,
                            _ => 2,
                        })
                        .sum::<usize>(),
                );
                range
            })
            .collect();
        Self {
            rows,
            columns,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl Resolution {
    fn new(review: Review) -> Self {
        let panes = [
            Pane::new(&review.ours),
            Pane::new(&review.theirs),
            Pane::new(&review.working),
        ];
        let mut view = Self {
            review: Arc::new(review),
            draft: None,
            blocks: Vec::new(),
            current: 0,
            panes,
            message: String::new(),
        };
        view.scan(0);
        view
    }

    fn text(&self, pane: usize) -> &str {
        match pane {
            0 => &self.review.ours,
            1 => &self.review.theirs,
            _ => self.draft.as_deref().unwrap_or(&self.review.working),
        }
    }

    fn scan(&mut self, fallback: usize) {
        match conflicts::blocks(self.text(2)) {
            Ok(blocks) => {
                self.blocks = blocks;
                self.message = if !self.blocks.is_empty() {
                    "Choose a side for the highlighted block or edit the result manually."
                } else if self.draft.is_some() {
                    "Preview only. Open in editor and save before staging."
                } else {
                    "Review the saved result before updating the index."
                }
                .into();
            }
            Err(e) => {
                self.blocks.clear();
                self.message = e.to_string();
            }
        }
        self.current = self.current.min(self.blocks.len().saturating_sub(1));
        let start = self.blocks.get(self.current).map_or(fallback, |b| b.start);
        let row = self.panes[2].rows.partition_point(|r| r.start < start);
        for pane in &self.panes {
            if !pane.rows.is_empty() {
                pane.scroll.scroll_to_item_strict(
                    row.saturating_sub(2).min(pane.rows.len() - 1),
                    ScrollStrategy::Top,
                );
            }
        }
    }

    fn choose(&mut self, choice: Choice) {
        let Some(range) = self.blocks.get(self.current).cloned() else {
            return;
        };
        match conflicts::resolve(&self.text(2)[range.clone()], choice) {
            Ok(replacement) => {
                let draft = self
                    .draft
                    .get_or_insert_with(|| self.review.working.clone());
                let offset = range.start;
                draft.replace_range(range, &replacement);
                self.panes[2] = Pane::new(draft);
                self.scan(offset);
            }
            Err(e) => self.message = e.to_string(),
        }
    }

    fn pane(&self, i: usize, available: Pixels, cx: &Context<Studio>) -> Div {
        let (title, color) = match i {
            0 => ("Ours    ·    Git stage 2", BLUE),
            1 => ("Theirs    ·    Git stage 3", GREEN),
            _ if self.draft.is_some() => ("Result    ·    Preview", AMBER),
            _ => ("Result    ·    Saved file", INK),
        };
        let pane = &self.panes[i];
        let fonts = cx.text_system();
        let cell = fonts
            .advance(fonts.resolve_font(&font(panels::MONO)), px(13.), '0')
            .map_or(px(8.), |s| s.width);
        let width = available.max(cell * pane.columns + px(75.));
        let list = uniform_list(
            ("conflict-pane", i),
            pane.rows.len(),
            cx.processor(move |s, range: Range<usize>, _, _| {
                let Some(view) = &s.resolution else {
                    return vec![];
                };
                range
                    .filter_map(|j| {
                        let row = view.panes[i].rows.get(j)?;
                        let text = &view.text(i)[row.clone()];
                        let active = i == 2
                            && view
                                .blocks
                                .get(view.current)
                                .is_some_and(|r| r.contains(&row.start));
                        let (fg, bg) = if i == 2 && conflicts::has_markers(text) {
                            (AMBER, if active { 0x503831 } else { 0x352f27 })
                        } else if active {
                            (INK, 0x2d3038)
                        } else {
                            (INK, BG)
                        };
                        Some(
                            div()
                                .flex()
                                .items_center()
                                .h(px(22.))
                                .min_w(width)
                                .whitespace_nowrap()
                                .bg(ui_color(bg))
                                .text_color(ui_color(fg))
                                .font_family(panels::MONO)
                                .child(
                                    div()
                                        .w(px(58.))
                                        .flex_shrink_0()
                                        .pr_3()
                                        .text_right()
                                        .text_color(ui_color(DIM))
                                        .child((j + 1).to_string()),
                                )
                                .child(text.replace('\t', "    ")),
                        )
                    })
                    .collect()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&pane.scroll)
        .size_full();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .when(i == 1, |d| d.border_l_1().border_color(ui_color(EDGE)))
            .child(
                div()
                    .bg(ui_color(0x292d35))
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_color(ui_color(color))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_color(ui_color(DIM))
                            .child(format!("{} lines", pane.rows.len())),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .child(list)
                    .child(Scrollbar::new(&pane.scroll).viewport_from_layout()),
            )
    }

    pub(super) fn render(&self, s: &Studio, width: Pixels, cx: &Context<Studio>) -> Div {
        let busy = s.changes.updating_index;
        let mut tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .bg(ui_color(PANEL))
            .border_t_1()
            .border_color(ui_color(EDGE));
        let count = self.blocks.len();
        if count > 0 {
            tools = tools.child(
                div()
                    .text_color(ui_color(AMBER))
                    .child(format!("Block {} / {count}", self.current + 1)),
            );
            if count > 1 {
                for (label, step) in [("Previous", count - 1), ("Next", 1)] {
                    tools = tools.child(action(label).on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(v) = &mut s.resolution {
                            v.current = (v.current + step) % count;
                            v.scan(0);
                            cx.notify();
                        }
                    })));
                }
            }
            for (label, choice, color) in [
                ("Use ours", Choice::Ours, BLUE),
                ("Use theirs", Choice::Theirs, GREEN),
                ("Use both", Choice::Both, INK),
            ] {
                tools = tools.child(action(label).text_color(ui_color(color)).on_click(
                    cx.listener(move |s, _, _, cx| {
                        if let Some(v) = &mut s.resolution {
                            v.choose(choice);
                            cx.notify();
                        }
                    }),
                ));
            }
        } else {
            let label = if conflicts::has_markers(self.text(2)) {
                "Check conflict markers"
            } else {
                "No conflict markers"
            };
            tools = tools.child(div().text_color(ui_color(DIM)).child(label));
        }
        tools = tools.child(div().flex_1());
        if busy {
            tools = tools.child("Staging…");
        } else {
            if self.draft.is_some() {
                tools =
                    tools.child(action("Reset preview").on_click(cx.listener(|s, _, _, cx| {
                        if let Some(v) = &mut s.resolution {
                            v.draft = None;
                            v.panes[2] = Pane::new(&v.review.working);
                            v.current = 0;
                            v.scan(0);
                            cx.notify();
                        }
                    })));
            }
            tools = tools.child(
                action("Open in editor")
                    .bg(ui_color(0x324561))
                    .on_click(cx.listener(|s, _, w, cx| s.use_resolution(false, w, cx))),
            );
            if self.draft.is_none() && !conflicts::has_markers(&self.review.working) {
                tools = tools.child(
                    action("Stage resolution")
                        .bg(ui_color(0x234a39))
                        .text_color(ui_color(GREEN))
                        .on_click(cx.listener(|s, _, w, cx| s.use_resolution(true, w, cx))),
                );
            }
        }
        div()
            .track_focus(&s.root_focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(ui_color(BG))
            .text_color(ui_color(INK))
            .text_size(px(13.))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.leave_resolution(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .h(px(46.))
                    .flex_shrink_0()
                    .px_3()
                    .bg(ui_color(PANEL))
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(!busy, |d| {
                        d.child(
                            action("‹ Back")
                                .on_click(cx.listener(|s, _, w, cx| s.leave_resolution(w, cx))),
                        )
                    })
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Resolve conflict"),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(ui_color(DIM))
                            .child(self.review.path.display().to_string()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.pane(0, width * 0.5, cx))
                    .child(self.pane(1, width * 0.5, cx)),
            )
            .child(tools)
            .child(self.pane(2, width, cx))
            .child(
                div()
                    .h(panels::STATUS_HEIGHT)
                    .flex_shrink_0()
                    .px_3()
                    .bg(ui_color(PANEL))
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(ui_color(DIM))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(self.message.clone()),
                    )
                    .child(if self.draft.is_some() {
                        "Esc discards preview"
                    } else {
                        "Esc to return"
                    }),
            )
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;
    use std::{fs, process::Command};

    #[gpui_kit::test]
    fn review_blocks_guard_dirty_tab_and_stage_saved_result(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A.kt");
        let git = |args: &[&str]| {
            let mut cmd = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key.as_encoded_bytes().starts_with(b"GIT_") {
                    cmd.env_remove(key);
                }
            }
            let out = cmd
                .current_dir(dir.path())
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args([
                    "-c",
                    "user.name=Strand",
                    "-c",
                    "user.email=strand@example.invalid",
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(i32::from(args[0] == "merge")),
                "{out:?}"
            );
            out.stdout
        };
        git(&["init", "-b", "main"]);
        git(&["commit", "--allow-empty", "-m", "Empty"]);
        git(&["checkout", "-b", "other"]);
        fs::write(&file, "val a = 2\n").unwrap();
        git(&["add", "A.kt"]);
        git(&["commit", "-m", "Other"]);
        git(&["checkout", "main"]);
        fs::write(&file, "val a = 1\n").unwrap();
        git(&["add", "A.kt"]);
        git(&["commit", "-m", "Main"]);
        git(&["merge", "other"]);
        let before = fs::read(&file).unwrap();
        let project = Project::open(dir.path()).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let v = cx.new(|cx| Studio::new(project, w, cx));
                view = Some(v.clone());
                base::Root::new(v, w, cx)
            },
        );
        let v = view.unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("workbench-tools", cx);
            w.click("tools-git", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click(("resolve", 0usize), cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("Use both", cx);
            assert_eq!(
                v.read(cx).resolution.as_ref().unwrap().text(2),
                "val a = 1\nval a = 2\n"
            );
            w.click("Reset preview", cx);
            w.click("Use theirs", cx);
            w.click("Open in editor", cx);
            assert_eq!(v.read(cx).tabs[0].state.read(cx).value(), "val a = 2\n");
            assert_eq!(fs::read(&file).unwrap(), before);
            w.click(("resolve", 0usize), cx);
            assert!(v.read(cx).status.contains("Save your edits"));
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-s"
                } else {
                    "ctrl-s"
                },
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&file).unwrap(), "val a = 2\n");
        assert!(!git(&["ls-files", "-u"]).is_empty());
        cx.update_window(h.into(), |_, w, cx| w.click(("resolve", 0usize), cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click("Stage resolution", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(git(&["ls-files", "-u"]).is_empty());
        assert_eq!(git(&["show", ":A.kt"]), b"val a = 2\n");
    }
}
