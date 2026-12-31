//! Full-window Git tasks. The editor is unmounted from the view while reviewing
//! a snapshot, but tabs and their edit histories stay owned by Studio.
use super::*;
use gpui_kit::component::input::{Input, InputState};
use std::io;
use strand::git::{branches, commits, trees};

#[derive(Default)]
struct Windows(HashMap<PathBuf, usize>);
impl Global for Windows {}

pub(super) fn register(root: &Path, cx: &mut Context<Studio>) {
    *cx.default_global::<Windows>()
        .0
        .entry(root.to_owned())
        .or_default() += 1;
    cx.on_release(|s, cx| {
        let windows = &mut cx.default_global::<Windows>().0;
        if let Some(n) = windows.get_mut(&s.project.0) {
            *n -= 1;
            if *n == 0 {
                windows.remove(&s.project.0);
            }
        }
    })
    .detach();
}

enum Page {
    Commit(commits::Review),
    Branches {
        names: Vec<String>,
        trees: Vec<trees::Tree>,
    },
}

pub(super) struct Screen {
    page: Option<Page>,
    input: Entity<InputState>,
    pub busy: bool,
    confirm: Option<usize>,
}

enum Job {
    Review,
    List,
    Commit(commits::Review, String),
    Switch(String, bool),
    Add(String),
    Open(PathBuf),
    Remove(trees::Tree),
}

enum Outcome {
    Show(Page),
    Done(String),
    Window(Project),
}

impl Job {
    fn run(self, root: &Path) -> io::Result<Outcome> {
        match self {
            Self::Review => Ok(Outcome::Show(Page::Commit(commits::review(root)?))),
            Self::List => Ok(Outcome::Show(Page::Branches {
                names: branches::list(root)?,
                trees: trees::list(root)?,
            })),
            Self::Commit(plan, message) => {
                let id = commits::commit(root, &plan, &message)?;
                Ok(Outcome::Done(format!(
                    "Committed {} on {} · {}",
                    &id[..8],
                    plan.branch(),
                    message.trim()
                )))
            }
            Self::Switch(name, create) => {
                branches::switch(root, &name, create)?;
                Ok(Outcome::Done(format!("Switched to {name}")))
            }
            Self::Add(branch) => Ok(Outcome::Window(Project::open(trees::create(
                root, &branch,
            )?)?)),
            Self::Open(path) => Ok(Outcome::Window(Project::open(path)?)),
            Self::Remove(tree) => {
                trees::remove(root, &tree)?;
                Ok(Outcome::Done(format!(
                    "Removed checkout · kept branch {}",
                    tree.branch
                )))
            }
        }
    }
}

impl Studio {
    pub(super) fn open_repository(&mut self, commit: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.changes.loading || self.repository.is_some() {
            return;
        }
        self.open_request += 1;
        self.picker = None;
        self.crumbs = None;
        self.palette = None;
        self.confirm = false;
        self.root_focus.focus(w, cx);
        let input = cx.new(|cx| {
            InputState::new(w, cx).placeholder(if commit {
                "Commit message"
            } else {
                "New branch name"
            })
        });
        self.repository = Some(Screen {
            page: None,
            input,
            busy: false,
            confirm: None,
        });
        self.run_git_job(if commit { Job::Review } else { Job::List }, w, cx);
    }

    fn finish_git_job(&mut self, message: String, w: &mut Window, cx: &mut Context<Self>) {
        self.repository = None;
        self.select(self.active, w, cx);
        self.status = message;
        self.refresh_changes(cx);
    }

    fn run_git_job(&mut self, job: Job, w: &mut Window, cx: &mut Context<Self>) {
        let Some(screen) = &mut self.repository else {
            return;
        };
        if screen.busy {
            return;
        }
        let project = self.project.clone();
        let switching = matches!(job, Job::Switch(..));
        let windows = &cx.default_global::<Windows>().0;
        if let Job::Remove(tree) = &job
            && windows.keys().any(|root| root.starts_with(&tree.path))
        {
            self.status = "Close the worktree window before removing it".into();
            cx.notify();
            return;
        }
        if switching {
            #[cfg(unix)]
            if self.builds.busy() {
                self.status = "Finish or cancel the Gradle task before switching branches".into();
                cx.notify();
                return;
            }
            if windows
                .iter()
                .any(|(p, n)| p.starts_with(&project.0) && (p != &project.0 || *n > 1))
            {
                self.status = "Close other windows for this checkout before switching".into();
                cx.notify();
                return;
            }
            if self.tabs.iter().any(|t| {
                t.buffer.dirty()
                    || t.buffer
                        .saved_text()
                        .is_none_or(|text| t.state.read(cx).text() != text)
            }) {
                self.status = "Save or close modified tabs before switching branches".into();
                cx.notify();
                return;
            }
        }
        let mut paths = Vec::new();
        if switching {
            paths.extend(self.tabs.iter().map(|t| t.buffer.path().to_owned()));
        }
        screen.busy = true;
        screen.confirm = None;
        self.status = "Working with Git…".into();
        self.root_focus.focus(w, cx);
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = job.run(&project.0);
            // A post-checkout hook can fail after Git already moved HEAD.
            let files = paths
                .into_iter()
                .map(|p| project.read(&p))
                .collect::<Vec<_>>();
            (result, files)
        });
        cx.spawn_in(w, async move |me, cx| {
            let (result, files) = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                if switching {
                    s.reload_checkout(files, w, cx);
                }
                let Some(screen) = &mut s.repository else {
                    return;
                };
                screen.busy = false;
                match result {
                    Ok(Outcome::Show(page)) => {
                        s.status = match page {
                            Page::Commit(_) => {
                                "Only the staged changes shown here will be committed".into()
                            }
                            Page::Branches { .. } => {
                                "Switching requires clean files, a clean index and saved tabs"
                                    .into()
                            }
                        };
                        screen.page = Some(page);
                        screen.input.update(cx, |input, cx| input.focus(w, cx));
                        cx.notify();
                    }
                    Ok(Outcome::Done(message)) => s.finish_git_job(message, w, cx),
                    Ok(Outcome::Window(project)) => {
                        s.finish_git_job("Opened worktree in a new window".into(), w, cx);
                        launch(project, None, cx);
                    }
                    Err(error) if screen.page.is_none() || switching => {
                        s.finish_git_job(error.to_string(), w, cx)
                    }
                    Err(error) => {
                        s.status = error.to_string();
                        screen.input.update(cx, |input, cx| input.focus(w, cx));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn reload_checkout(
        &mut self,
        files: Vec<io::Result<File>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_request += 1;
        self.scan_generation += 1;
        #[cfg(unix)]
        {
            self.clear_preview(w, cx);
            self.builds = builds::Builds::default();
        }
        self.folders.clear();
        self.scan(PathBuf::new(), cx);
        for path in self.expanded.clone() {
            self.scan(path, cx);
        }
        let selected = self
            .tabs
            .get(self.active)
            .map(|t| t.buffer.path().to_owned());
        let split = self.split.take().and_then(|s| {
            Some((
                s.right_active,
                self.tabs.get(s.other?)?.buffer.path().to_owned(),
            ))
        });
        let old = std::mem::take(&mut self.tabs);
        let mut files = files.into_iter();
        for tab in old {
            let current = files.next();
            // Preserve undo history for unchanged files and never discard a
            // late edit, even if a notification arrived during checkout.
            let live = tab.state.read(cx).text();
            if tab.buffer.dirty()
                || tab.buffer.saved_text().is_none_or(|text| live != text)
                || current
                    .as_ref()
                    .is_none_or(|f| f.as_ref().is_ok_and(|f| live == f.saved.as_str()))
            {
                self.tabs.push(tab);
            } else if let Some(Ok(file)) = current {
                self.mount(file, w, cx);
            }
        }
        self.active = self
            .tabs
            .iter()
            .position(|t| Some(t.buffer.path()) == selected.as_deref())
            .unwrap_or(0);
        if let Some((right_active, path)) = split
            && let Some(other) = self.tabs.iter().position(|t| t.buffer.path() == path)
            && other != self.active
        {
            self.split = Some(split::Split {
                other: Some(other),
                right_active,
            });
        }
    }
}

fn primary(label: &'static str) -> impl StatefulInteractiveElement + IntoElement {
    div()
        .id(label)
        .test_support()
        .cursor_pointer()
        .rounded_sm()
        .px_3()
        .py_1()
        .bg(ui_color(BLUE))
        .text_color(ui_color(BG))
        .hover(|d| d.bg(ui_color(0xabc7ff)))
        .child(label)
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(15.))
        .child(text.into())
}

impl Screen {
    pub(super) fn render(&self, studio: &Studio, cx: &Context<Studio>) -> Div {
        let title = match self.page {
            Some(Page::Branches { .. }) => "Branches and worktrees",
            Some(Page::Commit(_)) => "Review commit",
            None => "Git",
        };
        let mut body = div()
            .track_focus(&studio.root_focus)
            .size_full()
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && s.repository.as_ref().is_some_and(|r| !r.busy) {
                    s.finish_git_job("Ready".into(), w, cx);
                    cx.stop_propagation();
                }
            }))
            .text_size(px(13.))
            .bg(ui_color(BG))
            .text_color(ui_color(INK))
            .child(
                div()
                    .h(px(48.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .bg(ui_color(PANEL))
                    .child(
                        div()
                            .text_color(ui_color(BLUE))
                            .font_weight(FontWeight::BOLD)
                            .child("◩  Vulpin"),
                    )
                    .child(
                        div()
                            .text_color(ui_color(DIM))
                            .child(name(&studio.project.0)),
                    )
                    .child(heading(title))
                    .child(div().flex_1())
                    .when(!self.busy, |d| {
                        d.child(action("Back to changes").on_click(
                            cx.listener(|s, _, w, cx| s.finish_git_job("Ready".into(), w, cx)),
                        ))
                    }),
            );
        body = body.child(if self.busy {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child("Working with Git…")
        } else {
            match self.page.as_ref().expect("loaded Git page") {
                Page::Commit(plan) => self.commit_page(plan, cx),
                Page::Branches { names, trees } => self.branches_page(studio, names, trees, cx),
            }
        });
        body.child(
            div()
                .flex_shrink_0()
                .bg(ui_color(PANEL))
                .px_4()
                .py_2()
                .text_color(ui_color(DIM))
                .child(studio.status.clone()),
        )
    }

    fn commit_page(&self, plan: &commits::Review, cx: &Context<Studio>) -> Div {
        let mut diff = div()
            .id("staged-diff")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_scroll()
            .py_2()
            .font_family(panels::MONO)
            .text_size(px(13.))
            .line_height(px(21.))
            .whitespace_nowrap();
        let mut added = 0;
        let mut deleted = 0;
        let mut files = 0;
        let mut in_hunk = false;
        for line in plan.patch().lines() {
            let (fg, bg) = if line.starts_with("diff --git ") {
                files += 1;
                in_hunk = false;
                (INK, EDGE)
            } else if line.starts_with("@@ ") {
                in_hunk = true;
                (BLUE, 0x222e40)
            } else if in_hunk && line.starts_with('+') {
                added += 1;
                (0x99e3b2, 0x20382e)
            } else if in_hunk && line.starts_with('-') {
                deleted += 1;
                (0xffb2a1, 0x402a2d)
            } else {
                (DIM, BG)
            };
            diff = diff.child(
                div()
                    .px_4()
                    .bg(ui_color(bg))
                    .text_color(ui_color(fg))
                    .child(line.to_string()),
            );
        }
        let side = div()
            .w(px(310.))
            .flex_shrink_0()
            .bg(ui_color(PANEL))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Staged changes"))
            .child(
                div()
                    .text_color(ui_color(BLUE))
                    .child(format!("On {}", plan.branch())),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(format!(
                        "{files} {}",
                        if files == 1 { "file" } else { "files" }
                    ))
                    .child(
                        div()
                            .text_color(ui_color(0x99e3b2))
                            .child(format!("+{added}")),
                    )
                    .child(
                        div()
                            .text_color(ui_color(0xffb2a1))
                            .child(format!("−{deleted}")),
                    ),
            )
            .child(
                div()
                    .text_color(ui_color(DIM))
                    .child(format!("Tree  {}", &plan.tree()[..10])),
            )
            .child(div().mt_2().child("Commit message"))
            .child(Input::new(&self.input))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        primary("Commit staged").on_click(cx.listener(|s, _, w, cx| {
                            let Some(screen) = s.repository.as_ref() else {
                                return;
                            };
                            let Some(Page::Commit(plan)) = &screen.page else {
                                return;
                            };
                            let message = screen.input.read(cx).text().to_string();
                            s.run_git_job(Job::Commit(plan.clone(), message), w, cx);
                        })),
                    )
                    .child(
                        action("Refresh diff")
                            .on_click(cx.listener(|s, _, w, cx| s.run_git_job(Job::Review, w, cx))),
                    ),
            )
            .child(
                div()
                    .text_color(ui_color(DIM))
                    .child("Unstaged changes and unsaved edits stay out of this commit."),
            );
        div().flex_1().min_h_0().flex().child(diff).child(side)
    }

    fn branches_page(
        &self,
        studio: &Studio,
        names: &[String],
        trees: &[trees::Tree],
        cx: &Context<Studio>,
    ) -> Div {
        let project = &studio.project.0;
        let mut local = div()
            .id("local-branches")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (i, branch) in names.iter().take(200).enumerate() {
            let name = branch.clone();
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(40.))
                .border_b_1()
                .border_color(ui_color(EDGE))
                .child(div().flex_1().truncate().child(name.clone()));
            local =
                local.child(
                    if let Some(tree) = trees.iter().find(|t| t.branch == *branch) {
                        row.child(div().text_color(ui_color(BLUE)).child(
                            if tree.path == *project {
                                "Current"
                            } else {
                                "In worktree"
                            },
                        ))
                    } else {
                        row.child(
                            div()
                                .id(("switch", i))
                                .test_support()
                                .cursor_pointer()
                                .px_2()
                                .py_1()
                                .text_color(ui_color(BLUE))
                                .hover(|d| d.bg(ui_color(EDGE)))
                                .child("Switch")
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.run_git_job(Job::Switch(name.clone(), false), w, cx)
                                })),
                        )
                    },
                );
        }
        let mut linked = div()
            .id("linked-trees")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (i, tree) in trees.iter().take(200).enumerate() {
            let path = tree.path.clone();
            let mut row = div().flex().items_center().gap_2().child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(tree.branch.clone()),
            );
            if path == *project {
                row = row.child(div().text_color(ui_color(BLUE)).child("This window"));
            } else if self.confirm == Some(i) {
                let checkout = tree.clone();
                row = row
                    .child(action("Cancel").on_click(cx.listener(|s, _, _, cx| {
                        s.repository.as_mut().unwrap().confirm = None;
                        cx.notify();
                    })))
                    .child(
                        action("Remove checkout").on_click(cx.listener(move |s, _, w, cx| {
                            s.run_git_job(Job::Remove(checkout.clone()), w, cx)
                        })),
                    );
            } else {
                row = row.child(
                    div()
                        .id(("open-tree", i))
                        .test_support()
                        .cursor_pointer()
                        .px_2()
                        .py_1()
                        .text_color(ui_color(BLUE))
                        .hover(|d| d.bg(ui_color(EDGE)))
                        .child("Open window")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.run_git_job(Job::Open(path.clone()), w, cx)
                        })),
                );
                if tree.managed {
                    let prompt = "Remove this clean checkout? The branch and commits will be kept.";
                    row = row.child(
                        div()
                            .id(("remove-tree", i))
                            .test_support()
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .text_color(ui_color(0xffb2a1))
                            .hover(|d| d.bg(ui_color(EDGE)))
                            .child("Remove…")
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.repository.as_mut().unwrap().confirm = Some(i);
                                s.status = prompt.into();
                                cx.notify();
                            })),
                    );
                }
            }
            linked = linked.child(
                div()
                    .py_2()
                    .border_b_1()
                    .border_color(ui_color(EDGE))
                    .child(row)
                    .child(
                        div()
                            .text_color(ui_color(DIM))
                            .text_size(px(12.))
                            .child(tree.path.display().to_string()),
                    ),
            );
        }
        let create = div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(Input::new(&self.input)))
            .child(
                primary("Create and switch").on_click(cx.listener(|s, _, w, cx| {
                    let name = s
                        .repository
                        .as_ref()
                        .unwrap()
                        .input
                        .read(cx)
                        .text()
                        .to_string();
                    s.run_git_job(Job::Switch(name, true), w, cx);
                })),
            )
            .child(
                action("Create worktree").on_click(cx.listener(|s, _, w, cx| {
                    let name = s
                        .repository
                        .as_ref()
                        .unwrap()
                        .input
                        .read(cx)
                        .text()
                        .to_string();
                    s.run_git_job(Job::Add(name), w, cx);
                })),
            );
        div().flex_1().min_h_0().flex().flex_col().px_5().py_4().gap_3()
            .child(heading("New branch from HEAD"))
            .child(create)
            .child(div().text_color(ui_color(DIM)).child("Create a worktree to open the new branch in a separate window. Local edits stay here."))
            .child(div().flex_1().min_h_0().flex().gap_5().mt_3()
                .child(div().flex_1().min_w_0().flex().flex_col().gap_2().child(heading(format!("Local branches   {}", count(names.len())))).child(local))
                .child(div().flex_1().min_w_0().flex().flex_col().gap_2().child(heading(format!("Worktrees   {}", count(trees.len())))).child(linked)))
    }
}

fn count(n: usize) -> String {
    if n > 200 {
        format!("200 of {n}")
    } else {
        n.to_string()
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;
    use std::{fs, process::Command};

    #[gpui_kit::test]
    fn commit_review_then_switch_refreshes_the_editor(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("strand-review-ui-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let mut cmd = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key.as_encoded_bytes().starts_with(b"GIT_") {
                    cmd.env_remove(key);
                }
            }
            let r = cmd
                .current_dir(&root)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(args)
                .output()
                .unwrap();
            assert!(r.status.success(), "{r:?}");
            String::from_utf8(r.stdout).unwrap()
        };
        git(&["init", "-b", "main"]);
        for (key, val) in [
            ("user.name", "Strand"),
            ("user.email", "strand@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "/dev/null"),
        ] {
            git(&["config", key, val]);
        }
        fs::write(root.join("Memo.kt"), "val n = 1").unwrap();
        fs::write(root.join("Other.kt"), "val untouched = true").unwrap();
        git(&["add", "Other.kt"]);
        git(&["add", "Memo.kt"]);
        git(&["commit", "-m", "base"]);
        git(&["branch", "topic"]);
        fs::write(root.join("Memo.kt"), "val n = 2").unwrap();
        git(&["add", "Memo.kt"]);
        let p = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let s = cx.new(|cx| Studio::new(p, w, cx));
                view = Some(s.clone());
                base::Root::new(s, w, cx)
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
            w.click(("row", 0usize), cx);
            w.click("workbench-tools", cx);
            w.click("tools-git", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click("Review commit", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(v.read(cx).repository.is_some(), "{}", v.read(cx).status);
            w.input("Update Kotlin value", cx);
            w.click("Commit staged", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(
                v.read(cx).status.starts_with("Committed"),
                "{}",
                v.read(cx).status
            )
        });
        assert_eq!(
            git(&["log", "-1", "--format=%s"]).trim(),
            "Update Kotlin value"
        );
        cx.update_window(h.into(), |_, w, cx| {
            w.click("workbench-tools", cx);
            w.click("tools-files", cx);
            w.click(("row", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let other = cx
            .update_window(h.into(), |_, w, cx| {
                w.click(("tab", 0usize), cx);
                w.click("workbench-commands", cx);
                w.input("Split Editor", cx);
                w.press("enter", cx);
                w.click("workbench-tools", cx);
                w.click("tools-git", cx);
                v.read(cx).tabs[1].state.entity_id()
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click("Branches", cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click(("switch", 1usize), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(git(&["branch", "--show-current"]).trim(), "topic");
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(v.read(cx).tabs[1].state.entity_id(), other);
            assert_eq!(v.read(cx).split.as_ref().unwrap().other, Some(1));
            let editor = v.read(cx).tabs[0].state.clone();
            assert_eq!(editor.read(cx).value(), "val n = 1");
            w.click(("input", editor.entity_id()), cx);
            w.input("x", cx);
            w.click("Branches", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("switch", 0usize), cx);
            assert!(v.read(cx).status.contains("modified tabs"));
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(git(&["branch", "--show-current"]).trim(), "topic");
        fs::remove_dir_all(root).unwrap();
    }
}
