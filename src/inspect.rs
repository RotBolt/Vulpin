//! Read-only file review is independent of the staging and commit workflows.
use super::*;
use std::io;
use strand::git::{comparison, history};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Saved(Option<bool>),
    History(usize),
}

pub(super) struct Inspection {
    path: PathBuf,
    page: Page,
    entries: Option<Vec<history::Entry>>,
    diff: Option<diff::Diff>,
    message: String,
    pending: bool,
}

enum Loaded {
    List(Vec<history::Entry>),
    Patch(Page, String),
}

impl Studio {
    pub(super) fn file_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.inspect_file(tab.buffer.path().to_owned(), true, w, cx);
        }
    }

    pub(super) fn file_diff(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.inspect_file(tab.buffer.path().to_owned(), false, w, cx);
        }
    }

    pub(super) fn current_diff_mut(&mut self) -> Option<&mut diff::Diff> {
        if let Some(timeline) = &mut self.timeline {
            return timeline.diff.as_mut();
        }
        self.inspection.as_mut()?.diff.as_mut()
    }

    pub(super) fn inspect_file(
        &mut self,
        path: PathBuf,
        history: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.picker = None;
        self.crumbs = None;
        self.palette = None;
        self.confirm = false;
        self.root_focus.focus(w, cx);
        let page = if history {
            Page::History(0)
        } else {
            Page::Saved(None)
        };
        self.inspection = Some(Inspection {
            path,
            page,
            entries: None,
            diff: None,
            message: String::new(),
            pending: false,
        });
        self.request_patch(page, cx);
    }

    fn leave_inspection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.inspection = None;
        self.select(self.active, w, cx);
    }

    fn request_patch(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(v) = &mut self.inspection else {
            return;
        };
        self.open_request += 1;
        v.page = page;
        v.diff = None;
        v.message = "Reading Git…".into();
        v.pending = true;
        cx.notify();
        self.read_patch(cx);
    }

    // Keep at most one Git read in flight. Rapid commit selections replace
    // just the pending request and an older result never repaints the page.
    fn read_patch(&mut self, cx: &mut Context<Self>) {
        if self.reading_patch {
            return;
        }
        let Some(v) = &mut self.inspection else {
            return;
        };
        if !std::mem::take(&mut v.pending) {
            return;
        }
        let page = v.page;
        let path = v.path.clone();
        let root = self.project.0.clone();
        let entry = match page {
            Page::History(i) => v.entries.as_ref().and_then(|list| list.get(i)).cloned(),
            _ => None,
        };
        let request = self.open_request;
        self.reading_patch = true;
        let task = cx.background_executor().spawn(async move {
            match page {
                Page::Saved(choice) => comparison::saved(&root, &path, choice)
                    .map(|(staged, text)| Loaded::Patch(Page::Saved(Some(staged)), text)),
                Page::History(_) => match entry {
                    Some(entry) => {
                        history::patch(&root, &path, &entry).map(|text| Loaded::Patch(page, text))
                    }
                    None => history::list(&root, &path).map(Loaded::List),
                },
            }
        });
        cx.spawn(async move |me, cx| {
            let result: io::Result<Loaded> = task.await;
            let _ = me.update(cx, |s, cx| {
                s.reading_patch = false;
                if request == s.open_request
                    && let Some(v) = &mut s.inspection
                {
                    match result {
                        Ok(Loaded::List(list)) => {
                            v.pending = !list.is_empty();
                            v.entries = Some(list);
                            v.message = if v.pending {
                                "Reading commit…"
                            } else {
                                "No commits found for this file"
                            }
                            .into();
                        }
                        Ok(Loaded::Patch(page, text)) => {
                            v.page = page;
                            v.diff = Some(diff::Diff::new(&text));
                        }
                        Err(e) => v.message = e.to_string(),
                    }
                    cx.notify();
                }
                s.read_patch(cx);
            });
        })
        .detach();
    }
}

impl Inspection {
    fn button(&self, label: &'static str, page: Page, cx: &Context<Studio>) -> impl IntoElement {
        action(label)
            .when(self.page == page, |d| {
                d.bg(ui_color(0x324561)).text_color(ui_color(BLUE))
            })
            .on_click(cx.listener(move |s, _, _, cx| s.request_patch(page, cx)))
    }

    pub(super) fn render(&self, studio: &Studio, width: Pixels, cx: &Context<Studio>) -> Div {
        let history = matches!(self.page, Page::History(_));
        let sidebar = if history {
            px(296.).min(width * 0.4)
        } else {
            px(0.)
        };
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(46.))
            .flex_shrink_0()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(action("‹ Back").on_click(cx.listener(|s, _, w, cx| s.leave_inspection(w, cx))))
            .child(div().text_color(ui_color(DIM)).child("/"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.path.display().to_string()),
            );
        if history {
            bar = bar.child(self.button("File diff", Page::Saved(None), cx));
        } else {
            bar = bar
                .child(self.button("Unstaged", Page::Saved(Some(false)), cx))
                .child(self.button("Staged", Page::Saved(Some(true)), cx))
                .child(self.button("History", Page::History(0), cx));
        }
        let page = self.page;
        bar = bar.child(action("Refresh").on_click(cx.listener(move |s, _, _, cx| {
            if let Some(v) = &mut s.inspection {
                v.entries = None;
            }
            s.request_patch(if history { Page::History(0) } else { page }, cx);
        })));
        let mut body = div().flex_1().min_h_0().flex();
        if let Page::History(selected) = self.page {
            let list = self.entries.as_deref().unwrap_or_default();
            let commits = div()
                .id("revisions")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(list.iter().enumerate().map(|(i, entry)| {
                    div()
                        .id(("revision", i))
                        .test_support()
                        .cursor_pointer()
                        .px_3()
                        .py_3()
                        .border_b_1()
                        .border_color(ui_color(EDGE))
                        .when(i == selected, |d| d.bg(ui_color(0x324561)))
                        .when(i != selected, |d| d.hover(|d| d.bg(ui_color(EDGE))))
                        .child(div().truncate().child(entry.subject.clone()))
                        .child(
                            div()
                                .mt_1()
                                .flex()
                                .gap_2()
                                .text_size(px(12.))
                                .text_color(ui_color(DIM))
                                .child(
                                    div()
                                        .font_family(panels::MONO)
                                        .text_color(ui_color(BLUE))
                                        .child(entry.oid[..8].to_owned()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(entry.author.clone()),
                                )
                                .child(entry.date.clone()),
                        )
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.request_patch(Page::History(i), cx)),
                        )
                }));
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .w(sidebar)
                    .flex_shrink_0()
                    .bg(ui_color(PANEL))
                    .border_r_1()
                    .border_color(ui_color(EDGE))
                    .child(
                        div()
                            .px_3()
                            .py_3()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("File history    {}", list.len())),
                    )
                    .child(commits),
            );
        }
        let content = match &self.diff {
            Some(d) => d.render(width - sidebar, cx),
            None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(ui_color(DIM))
                .child(self.message.clone()),
        };
        let note = match self.page {
            Page::History(i) => self
                .entries
                .as_ref()
                .and_then(|l| l.get(i))
                .map(|e| format!("{}   ·   {}   ·   {}", &e.oid[..10], e.subject, e.author))
                .unwrap_or_else(|| {
                    "File history · latest 100 changes on the first-parent chain".into()
                }),
            Page::Saved(Some(true)) => "HEAD → Index   ·   Staged changes only".into(),
            Page::Saved(_) => "Index → Working tree   ·   Saved files only".into(),
        };
        div()
            .track_focus(&studio.root_focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(ui_color(BG))
            .text_size(px(13.))
            .text_color(ui_color(INK))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.leave_inspection(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(bar)
            .child(body.child(content))
            .child(
                div()
                    .h(panels::STATUS_HEIGHT)
                    .px_3()
                    .bg(ui_color(PANEL))
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(ui_color(DIM))
                    .child(div().flex_1().min_w_0().truncate().child(note))
                    .child("Read only    ·    Esc to return"),
            )
    }
}
