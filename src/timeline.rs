//! Repository history and source attribution share the same pinned patch view.
use super::*;
use gpui_kit::component::scroll::Scrollbar;
use std::ops::Range;
use strand::git::{blame, log};

enum Read {
    Log,
    Blame(PathBuf),
    Files(String),
    Patch(String, log::ChangedFile),
}

enum Data {
    Log(Vec<log::Commit>),
    Lines(Vec<blame::Line>),
    Files(Vec<log::ChangedFile>),
    Patch(String),
}

impl Read {
    fn load(self, root: &Path) -> std::io::Result<Data> {
        match self {
            Self::Log => log::list(root).map(Data::Log),
            Self::Blame(path) => blame::lines(root, &path).map(Data::Lines),
            Self::Files(oid) => log::files(root, &oid).map(Data::Files),
            Self::Patch(oid, file) => log::patch(root, &oid, &file).map(Data::Patch),
        }
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    source: Option<PathBuf>,
    lines: Vec<blame::Line>,
    columns: usize,
    line_scroll: UniformListScrollHandle,
    origin: Option<usize>,
    commits: Vec<log::Commit>,
    commit: usize,
    files: Vec<log::ChangedFile>,
    file: usize,
    file_scroll: UniformListScrollHandle,
    pub diff: Option<diff::Diff>,
    message: String,
    pending: Option<Read>,
}

impl Studio {
    pub(super) fn repo_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.start_timeline(None, w, cx);
    }

    pub(super) fn blame(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.start_timeline(Some(tab.buffer.path().to_owned()), w, cx);
        }
    }

    fn start_timeline(&mut self, source: Option<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        self.crumbs = None;
        self.palette = None;
        self.picker = None;
        self.confirm = false;
        self.root_focus.focus(w, cx);
        let read = source.clone().map_or(Read::Log, Read::Blame);
        self.timeline = Some(Timeline {
            source,
            ..Default::default()
        });
        self.queue_timeline(read, cx);
    }

    fn back_timeline(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.timeline
            && view.origin.take().is_some()
        {
            self.open_request += 1;
            view.pending = None;
            view.diff = None;
            view.files.clear();
            view.commits.clear();
            cx.notify();
            return;
        }
        self.timeline = None;
        self.select(self.active, w, cx);
    }

    fn line_origin(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(v) = &mut self.timeline else { return };
        let Some(line) = v.lines.get(i) else { return };
        if line.oid.is_empty() {
            return;
        }
        v.origin = Some(i);
        v.commits = vec![log::Commit {
            oid: line.oid.clone(),
            author: line.author.clone(),
            date: line.date.clone(),
            subject: line.subject.clone(),
        }];
        self.pick_commit(0, cx);
    }

    fn pick_commit(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(v) = &mut self.timeline else { return };
        let Some(entry) = v.commits.get(index) else {
            return;
        };
        let oid = entry.oid.clone();
        v.commit = index;
        v.files.clear();
        v.file_scroll = UniformListScrollHandle::new();
        self.queue_timeline(Read::Files(oid), cx);
    }

    fn pick_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(v) = &mut self.timeline else { return };
        let Some(file) = v.files.get(index).cloned() else {
            return;
        };
        v.file = index;
        v.file_scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        let id = v.commits[v.commit].oid.clone();
        self.queue_timeline(Read::Patch(id, file), cx);
    }

    fn queue_timeline(&mut self, read: Read, cx: &mut Context<Self>) {
        let Some(v) = &mut self.timeline else { return };
        self.open_request += 1;
        v.pending = Some(read);
        v.diff = None;
        v.message = "Reading Git…".into();
        cx.notify();
        self.pump_timeline(cx);
    }

    // Obsolete reads finish without updating the screen. Keep only the latest
    // queued selection, including when the user leaves and reopens the view.
    fn pump_timeline(&mut self, cx: &mut Context<Self>) {
        if self.reading_timeline {
            return;
        }
        let Some(read) = self.timeline.as_mut().and_then(|v| v.pending.take()) else {
            return;
        };
        self.reading_timeline = true;
        let id = self.open_request;
        let root = self.project.0.clone();
        let task = cx
            .background_executor()
            .spawn(async move { read.load(&root) });
        cx.spawn(async move |me, cx| {
            let result = task.await;
            let _ = me.update(cx, |s, cx| {
                s.reading_timeline = false;
                if id == s.open_request
                    && let Some(v) = s.timeline.as_mut()
                {
                    match result {
                        Ok(Data::Log(entries)) => {
                            v.commits = entries;
                            if v.commits.is_empty() {
                                v.message = "No commits on this branch yet".into()
                            } else {
                                s.pick_commit(0, cx);
                            }
                        }
                        Ok(Data::Lines(lines)) => {
                            v.columns = lines
                                .iter()
                                .map(|l| {
                                    l.text
                                        .chars()
                                        .map(|c| match c {
                                            '\t' => 4,
                                            c if c.is_ascii() => 1,
                                            _ => 2,
                                        })
                                        .sum::<usize>()
                                })
                                .max()
                                .unwrap_or_default();
                            v.lines = lines;
                            v.message = "This file is empty".into();
                        }
                        Ok(Data::Files(files)) => {
                            v.files = files;
                            if v.files.is_empty() {
                                v.message = "This commit changed no files".into()
                            } else if let Some(line) = v.origin.and_then(|i| v.lines.get(i)) {
                                if let Some(index) =
                                    v.files.iter().position(|f| f.path == line.path)
                                {
                                    s.pick_file(index, cx);
                                } else {
                                    v.message =
                                        "No first-parent patch for this line. Choose another file."
                                            .into();
                                }
                            } else {
                                s.pick_file(0, cx);
                            }
                        }
                        Ok(Data::Patch(text)) => v.diff = Some(diff::Diff::new(&text)),
                        Err(error) => v.message = error.to_string(),
                    }
                    cx.notify();
                }
                s.pump_timeline(cx);
            });
        })
        .detach();
    }
}

fn section(title: &str, count: usize) -> Div {
    div()
        .px_3()
        .py_2()
        .flex_shrink_0()
        .bg(ui_color(0x292d35))
        .font_weight(FontWeight::SEMIBOLD)
        .child(format!("{title}    {count}"))
}

impl Timeline {
    fn notice(&self) -> Div {
        div()
            .flex_1()
            .p_4()
            .text_color(ui_color(DIM))
            .child(self.message.clone())
    }

    fn source_rows(&self, cx: &Context<Studio>) -> Div {
        if self.lines.is_empty() {
            return self.notice();
        }
        let fonts = cx.text_system();
        let cell = fonts
            .advance(fonts.resolve_font(&font(panels::MONO)), px(13.), '0')
            .map_or(px(8.), |s| s.width);
        let width = px(406.) + cell * self.columns;
        let list = uniform_list(
            "blame-lines",
            self.lines.len(),
            cx.processor(move |s, range: Range<usize>, _, cx| {
                let Some(v) = &s.timeline else { return vec![] };
                range
                    .filter_map(|i| {
                        let line = v.lines.get(i)?;
                        let local = line.oid.is_empty();
                        let color = if local { 0xecc585 } else { BLUE };
                        let text = line.text.replace('\t', "    ");
                        Some(
                            div()
                                .id(("blame", i))
                                .min_w(width)
                                .test_support()
                                .flex()
                                .items_center()
                                .h(px(24.))
                                .whitespace_nowrap()
                                .when(!local, |d| {
                                    d.cursor_pointer().on_click(
                                        cx.listener(move |s, _, _, cx| s.line_origin(i, cx)),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .px_3()
                                        .h_full()
                                        .w(px(334.))
                                        .flex_shrink_0()
                                        .bg(ui_color(if local { 0x352f27 } else { PANEL }))
                                        .border_r_1()
                                        .border_color(ui_color(EDGE))
                                        .hover(|d| d.bg(ui_color(0x324561)))
                                        .child(
                                            div()
                                                .w(px(72.))
                                                .font_family(panels::MONO)
                                                .text_color(ui_color(color))
                                                .child(if local {
                                                    "Working".to_string()
                                                } else {
                                                    line.oid[..8].to_owned()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(line.author.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_color(ui_color(DIM))
                                                .child(line.date.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(52.))
                                        .flex_shrink_0()
                                        .text_right()
                                        .pr_3()
                                        .font_family(panels::MONO)
                                        .text_color(ui_color(DIM))
                                        .child((i + 1).to_string()),
                                )
                                .child(
                                    div()
                                        .font_family(panels::MONO)
                                        .text_color(ui_color(if local { 0xecc585 } else { INK }))
                                        .child(text),
                                ),
                        )
                    })
                    .collect()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.line_scroll)
        .size_full();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .child(list)
            .child(Scrollbar::new(&self.line_scroll).viewport_from_layout())
    }

    fn commit_list(&self, cx: &Context<Studio>) -> Div {
        let mut pane = div().flex().flex_col().min_h_0();
        if self.origin.is_none() {
            pane = pane.flex_1();
        }
        pane.child(section(
            if self.origin.is_some() {
                "Source commit"
            } else {
                "Commits"
            },
            self.commits.len(),
        ))
        .child(
            div()
                .id("commit-list")
                .min_h_0()
                .overflow_y_scroll()
                .children(self.commits.iter().enumerate().map(|(i, c)| {
                    div()
                        .id(("commit", i))
                        .test_support()
                        .px_3()
                        .py_2()
                        .cursor_pointer()
                        .border_b_1()
                        .border_color(ui_color(EDGE))
                        .when(i == self.commit, |d| d.bg(ui_color(0x324561)))
                        .when(i != self.commit, |d| d.hover(|d| d.bg(ui_color(EDGE))))
                        .child(div().truncate().child(c.subject.clone()))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .mt_1()
                                .text_size(px(12.))
                                .text_color(ui_color(DIM))
                                .child(
                                    div()
                                        .font_family(panels::MONO)
                                        .text_color(ui_color(BLUE))
                                        .child(c.oid[..8].to_owned()),
                                )
                                .child(div().flex_1().min_w_0().truncate().child(c.author.clone()))
                                .child(c.date.clone()),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| s.pick_commit(i, cx)))
                })),
        )
    }

    fn history(&self, width: Pixels, cx: &Context<Studio>) -> Div {
        let sidebar = px(318.).min(width * 0.4);
        let files = uniform_list(
            "commit-files",
            self.files.len(),
            cx.processor(|s, range: Range<usize>, _, cx| {
                let Some(v) = &s.timeline else { return vec![] };
                range
                    .filter_map(|i| {
                        let f = v.files.get(i)?;
                        let color = match f.status.as_str() {
                            "A" => 0x99e3b2,
                            "D" => 0xffb2a1,
                            _ => BLUE,
                        };
                        Some(
                            div()
                                .id(("commit-path", i))
                                .test_support()
                                .h(px(30.))
                                .px_3()
                                .flex()
                                .gap_2()
                                .items_center()
                                .cursor_pointer()
                                .when(i == v.file, |d| d.bg(ui_color(0x324561)))
                                .when(i != v.file, |d| d.hover(|d| d.bg(ui_color(EDGE))))
                                .child(
                                    div()
                                        .font_family(panels::MONO)
                                        .text_color(ui_color(color))
                                        .child(f.status.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(f.path.display().to_string()),
                                )
                                .on_click(cx.listener(move |s, _, _, cx| s.pick_file(i, cx))),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.file_scroll)
        .size_full();
        let sidebar_view = div()
            .w(sidebar)
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(ui_color(PANEL))
            .border_r_1()
            .border_color(ui_color(EDGE))
            .child(self.commit_list(cx))
            .child(section("Changed files", self.files.len()))
            .child(
                div()
                    .relative()
                    .min_h_0()
                    .when(self.origin.is_some(), |d| d.flex_1())
                    .when(self.origin.is_none(), |d| d.h(px(180.)))
                    .child(files)
                    .child(Scrollbar::vertical(&self.file_scroll).viewport_from_layout()),
            );
        let mut content = div().flex_1().min_w_0().flex().flex_col();
        if let Some(file) = self.files.get(self.file) {
            let path = match &file.original_path {
                Some(p) => format!("{} → {}", p.display(), file.path.display()),
                None => file.path.display().to_string(),
            };
            content = content.child(
                div()
                    .px_3()
                    .py_2()
                    .bg(ui_color(PANEL))
                    .text_color(ui_color(INK))
                    .truncate()
                    .child(path),
            );
        }
        content = content.child(match &self.diff {
            Some(d) => d.render(width - sidebar, cx),
            None => self.notice(),
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(sidebar_view)
            .child(content)
    }

    pub(super) fn render(&self, s: &Studio, width: Pixels, cx: &Context<Studio>) -> Div {
        let source = self.source.clone();
        let blame = source.is_some() && self.origin.is_none();
        let title = match (&source, self.origin) {
            (Some(p), None) => format!("Git blame    /    {}", p.display()),
            (Some(p), Some(i)) => format!("Line {}    /    {}", i + 1, p.display()),
            _ => format!("Repository history    /    {}", name(&s.project.0)),
        };
        let note = if blame {
            format!(
                "{} lines   ·   Saved file only   ·   Select a committed line to view its patch",
                self.lines.len()
            )
        } else if let Some(c) = self.commits.get(self.commit) {
            format!(
                "{}    ·    {}    ·    {}",
                &c.oid[..10],
                c.subject,
                c.author
            )
        } else {
            "Latest 100 commits reachable from HEAD".into()
        };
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
                    s.back_timeline(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .h(px(46.))
                    .flex_shrink_0()
                    .bg(ui_color(PANEL))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .child(
                        action("‹ Back")
                            .on_click(cx.listener(|s, _, w, cx| s.back_timeline(w, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(self.origin.is_none(), |d| {
                        d.child(action("Refresh").on_click(
                            cx.listener(move |s, _, w, cx| s.start_timeline(source.clone(), w, cx)),
                        ))
                    }),
            )
            .child(if blame {
                self.source_rows(cx)
            } else {
                self.history(width, cx)
            })
            .child(
                div()
                    .h(panels::STATUS_HEIGHT)
                    .flex_shrink_0()
                    .bg(ui_color(PANEL))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(ui_color(DIM))
                    .child(div().flex_1().min_w_0().truncate().child(note))
                    .child("Read only    ·    Esc to return"),
            )
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;
    use std::{fs, path::Path, process::Command};
    #[gpui_kit::test]
    fn inspect_commit_and_line_then_return_to_live_tab(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("strand-attribution-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let mut cmd = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key.as_encoded_bytes().starts_with(b"GIT_") {
                    cmd.env_remove(key);
                }
            }
            let out = cmd
                .current_dir(&root)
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
            assert!(out.status.success(), "{out:?}");
        };
        git(&["init", "-b", "main"]);
        fs::write(root.join("A.kt"), "val a = 1\n").unwrap();
        fs::write(root.join("Z.kt"), "val z = 2\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "Initial"]);
        git(&["mv", "Z.kt", "New.kt"]);
        git(&["commit", "-m", "Rename"]);
        fs::write(root.join("New.kt"), "val z = 2\nval local = 3\n").unwrap();
        let project = Project::open(&root).unwrap();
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
            assert!(!v.read(cx).show_project);
            w.click("workbench-tools", cx);
            w.click("tools-files", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("row", 1usize), cx);
            w.click("workbench-tools", cx);
            w.click("tools-git", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.input("// ", cx);
            w.click("Repository history", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let t = v.read(cx).timeline.as_ref().unwrap();
            assert_eq!(t.commits.len(), 2);
            assert_eq!(t.files[0].status, "R");
            w.click(("commit", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("commit-path", 1usize), cx);
            w.click(("commit-path", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(v.read(cx).timeline.as_ref().unwrap().file, 0);
            w.click("Side by side", cx);
            w.press("escape", cx);
            w.click("workbench-commands", cx);
            w.input("Git Blame", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let t = v.read(cx).timeline.as_ref().unwrap();
            assert_eq!(t.lines[0].text, "val z = 2");
            assert!(t.lines[1].oid.is_empty());
            w.click(("blame", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let t = v.read(cx).timeline.as_ref().unwrap();
            assert_eq!(t.files[t.file].path, Path::new("Z.kt"));
            assert!(t.diff.is_some());
            w.press("escape", cx);
            w.find(("blame", 0usize));
            w.press("escape", cx);
            assert!(v.read(cx).timeline.is_none());
            assert!(v.read(cx).tabs[0].state.read(cx).value().starts_with("// "));
        })
        .unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
