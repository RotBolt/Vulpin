//! Live workspace boundary. The socket thread never owns GPUI entities.
use super::*;
use gpui_kit::base::input::{Rope, RopeExt};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use strand::{
    adapter::{self, Event, Request, Response},
    buffer::Revision,
};

struct Snapshot {
    id: String,
    path: PathBuf,
    revision: Revision,
    text: Rope,
}
impl Snapshot {
    fn matches(&self, tab: &Tab, cx: &App) -> bool {
        tab.buffer.revision() == self.revision
            && tab.buffer.path() == self.path
            && tab.state.read(cx).text() == &self.text
    }
}

struct Proposal {
    source: Snapshot,
    range: Range<usize>,
    old: String,
    new: String,
    line: usize,
}

struct Scan {
    id: String,
    query: String,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Agent {
    pub visible: bool,
    bridge: Option<Task<()>>,
    endpoint: Option<PathBuf>,
    stopped: Arc<AtomicBool>,
    seq: u64,
    snapshot: Option<Snapshot>,
    pending: Option<Proposal>,
    scan: Option<Scan>,
    history: VecDeque<(String, Value)>,
    show_history: bool,
    notice: String,
}
impl Drop for Agent {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

fn reply(data: Value) -> io::Result<Response> {
    Ok(Box::new(move || Ok(data)))
}
fn stale() -> io::Error {
    io::Error::other("Buffer changed or closed. Request a fresh snapshot.")
}
fn query_ok(query: &str) -> io::Result<()> {
    if query.is_empty() || query.len() > 1024 {
        return Err(io::Error::other("Use a query of 1 to 1024 bytes"));
    }
    Ok(())
}
fn search(
    project: Project,
    open: HashMap<PathBuf, Rope>,
    query: String,
    cancelled: Arc<AtomicBool>,
) -> io::Result<Value> {
    let results = project
        .search_text(&query, &open, 100, || cancelled.load(Ordering::Relaxed))
        .ok_or_else(|| io::Error::other("Search cancelled"))?;
    let hits = results
        .hits
        .into_iter()
        .map(|h| {
            json!({
                "path": h.path.to_str(), "line": h.line, "start": h.range.start,
                "end": h.range.end, "preview": h.preview
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"hits":hits,"truncated":results.truncated,"skipped":results.skipped}))
}

impl Agent {
    pub(super) fn has_proposal(&self) -> bool {
        self.pending.is_some()
    }
    fn ticket(&mut self) -> io::Result<String> {
        let endpoint = self
            .endpoint
            .as_ref()
            .ok_or_else(|| io::Error::other("Adapter stopped"))?;
        self.seq += 1;
        Ok(format!("{}-{}", name(endpoint.parent().unwrap()), self.seq))
    }
    fn finish(&mut self, id: String, status: &str, message: String, output: Option<Value>) {
        self.notice = message;
        if self.history.len() == 8 {
            self.history.pop_back();
        }
        self.history.push_front((
            id,
            json!({"status":status,"message":self.notice,"output":output}),
        ));
    }
    fn cancel_scan(&mut self) {
        if let Some(scan) = self.scan.take() {
            self.finish(
                scan.id.clone(),
                "cancelled",
                "Worktree search cancelled".into(),
                None,
            );
        }
    }
}

impl Studio {
    pub(super) fn toggle_agent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.agent.visible {
            self.agent.visible = false;
            self.select(self.active, w, cx);
        } else {
            self.show_agent(w, cx);
        }
    }

    pub(super) fn show_agent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.select(self.active, w, cx);
        self.agent.visible = true;
        self.builds.visible = false;
        self.visible = false;
        self.review_focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn open_agent_source(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.agent.pending
            && self.tabs.iter().any(|tab| p.source.matches(tab, cx))
        {
            self.open_at(
                p.source.path.clone(),
                Some((p.range.clone(), p.old.clone())),
                w,
                cx,
            );
        }
    }
    fn share_window(&mut self, cx: &mut Context<Self>) {
        if self.agent.bridge.is_some() {
            return;
        }
        let events = match adapter::start(self.project.clone()) {
            Ok(rx) => rx,
            Err(e) => {
                self.agent.notice = e.to_string();
                cx.notify();
                return;
            }
        };
        self.agent.notice = "Starting local adapter…".into();
        let stopped = self.agent.stopped.clone();
        self.agent.bridge = Some(cx.spawn(async move |me, cx| {
            while let Ok(event) = events.recv().await {
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                if me
                    .update(cx, |s, cx| match event {
                        Event::Listening(path) => {
                            s.agent.endpoint = Some(path);
                            s.agent.notice = "Read access enabled · Edits require review".into();
                            cx.notify();
                        }
                        Event::Failed(error) => {
                            s.agent = Agent::default();
                            s.agent.visible = true;
                            s.agent.notice = error;
                            cx.notify();
                        }
                        Event::Request(call) => call.handle(|r| s.agent_request(r, cx)),
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify()
    }

    fn agent_request(&mut self, request: Request, cx: &mut Context<Self>) -> io::Result<Response> {
        match request {
            Request::Workspace => {
                let tabs = self
                    .tabs
                    .iter()
                    .take(500)
                    .enumerate()
                    .map(|(i, t)| {
                        json!({
                            "path":t.buffer.path().to_str(),"active":i==self.active,
                            "modified":t.buffer.dirty(),"saving":t.buffer.saving()
                        })
                    })
                    .collect::<Vec<_>>();
                let history = self
                    .agent
                    .history
                    .iter()
                    .map(|(id, r)| json!({"id":id,"status":r["status"]}))
                    .collect::<Vec<_>>();
                reply(json!({
                    "name":name(&self.project.0), "root":self.project.0.to_str(),
                    "tabs":tabs,"truncated":self.tabs.len()>500,
                    "offsets":"utf8", "history":history
                }))
            }
            Request::Snapshot { path } => {
                let t = match path {
                    Some(p) => self.tabs.iter().find(|t| t.buffer.path() == p),
                    None => self.tabs.get(self.active),
                }
                .ok_or_else(|| io::Error::other("Open the file in this window first"))?;
                let editor = t.state.read(cx);
                if editor.text().len() > 512 * 1024 {
                    return Err(io::Error::other("Live snapshot exceeds 512 KiB"));
                }
                let path = t
                    .buffer
                    .path()
                    .to_str()
                    .ok_or_else(|| io::Error::other("Expected a UTF-8 path"))?
                    .to_string();
                let id = self.agent.ticket()?;
                let text = editor.text().clone();
                let cursor = editor.cursor();
                let selection = editor.selected_range();
                let modified = t.buffer.saved_text().is_none_or(|saved| text != saved);
                self.agent.snapshot = Some(Snapshot {
                    id: id.clone(),
                    path: t.buffer.path().into(),
                    revision: t.buffer.revision(),
                    text: text.clone(),
                });
                Ok(Box::new(move || {
                    Ok(
                        json!({"revision":id,"path":path,"text":text.to_string(),"modified":modified,"cursor":cursor,"selection":selection}),
                    )
                }))
            }
            Request::Propose {
                revision,
                start,
                end,
                text,
            } => {
                if self.agent.pending.is_some() {
                    return Err(io::Error::other("A proposal is awaiting review"));
                }
                let source = self
                    .agent
                    .snapshot
                    .as_ref()
                    .filter(|s| s.id == revision)
                    .ok_or_else(stale)?;
                if !self.tabs.iter().any(|t| source.matches(t, cx)) {
                    return Err(stale());
                }
                if start > end
                    || end > source.text.len()
                    || end - start > 4096
                    || text.len() > 4096
                    || text.contains('\0')
                {
                    return Err(io::Error::other(
                        "Use a valid replacement up to 4096 bytes per side",
                    ));
                }
                let old = source
                    .text
                    .try_slice(start..end)
                    .map_err(|_| io::Error::other("Invalid UTF-8 byte range"))?
                    .to_string();
                if old == text {
                    return Err(io::Error::other("No change proposed"));
                }
                let line = source.text.offset_to_point(start).row + 1;
                let source = self.agent.snapshot.take().unwrap();
                let id = source.id.clone();
                self.agent.pending = Some(Proposal {
                    source,
                    range: start..end,
                    old,
                    new: text,
                    line,
                });
                self.agent.show_history = false;
                cx.notify();
                reply(json!({"status":"pending","id":id}))
            }
            Request::Result { id } => {
                if self
                    .agent
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.source.id == id)
                {
                    return reply(json!({"status":"pending"}));
                }
                if self.agent.scan.as_ref().is_some_and(|t| t.id == id) {
                    return reply(json!({"status":"running"}));
                }
                let (_, value) = self
                    .agent
                    .history
                    .iter()
                    .find(|(key, _)| key == &id)
                    .ok_or_else(|| io::Error::other("Unknown or expired ID"))?;
                reply(value.clone())
            }
            Request::Cancel { id } => {
                if self.agent.scan.as_ref().is_some_and(|t| t.id == id) {
                    self.agent.cancel_scan();
                } else if self
                    .agent
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.source.id == id)
                {
                    self.agent.pending = None;
                    self.agent
                        .finish(id, "cancelled", "Proposal withdrawn".into(), None);
                } else {
                    return Err(io::Error::other("No matching pending request"));
                }
                cx.notify();
                reply(json!({"status":"cancelled"}))
            }
            Request::Search { query } => {
                query_ok(&query)?;
                let project = self.project.clone();
                let stopped = self.agent.stopped.clone();
                let open = self.open_snapshots(cx);
                Ok(Box::new(move || search(project, open, query, stopped)))
            }
            Request::Scan { query } => {
                query_ok(&query)?;
                if self.agent.scan.is_some() {
                    return Err(io::Error::other("Worktree search already running"));
                }
                let id = self.agent.ticket()?;
                let cancelled = Arc::new(AtomicBool::new(false));
                let project = self.project.clone();
                let open = self.open_snapshots(cx);
                self.agent.scan = Some(Scan {
                    id: id.clone(),
                    query: query.clone(),
                    cancelled: cancelled.clone(),
                });
                self.agent.visible = true;
                let worker = cx
                    .background_executor()
                    .spawn(async move { search(project, open, query, cancelled) });
                let key = id.clone();
                cx.spawn(async move |me, cx| {
                    let result = worker.await;
                    let _ = me.update(cx, |s, cx| {
                        if s.agent.scan.as_ref().is_some_and(|t| t.id == key) {
                            s.agent.scan = None;
                            match result {
                                Ok(output) => {
                                    let n = output["hits"].as_array().map_or(0, Vec::len);
                                    s.agent.finish(
                                        key,
                                        "completed",
                                        format!(
                                            "Worktree search finished · {n} {}",
                                            if n == 1 { "result" } else { "results" }
                                        ),
                                        Some(output),
                                    );
                                }
                                Err(e) => s.agent.finish(key, "failed", e.to_string(), None),
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
                reply(json!({"status":"running","id":id}))
            }
            _ => Err(io::Error::other("Expected a window operation")),
        }
    }

    fn open_snapshots(&self, cx: &App) -> HashMap<PathBuf, Rope> {
        self.tabs
            .iter()
            .map(|t| (t.buffer.path().to_owned(), t.state.read(cx).text().clone()))
            .collect()
    }

    fn decide(&mut self, expected: &str, accept: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self
            .agent
            .pending
            .as_ref()
            .is_some_and(|p| p.source.id == expected)
        {
            return;
        }
        let Some(p) = self.agent.pending.take() else {
            return;
        };
        let id = p.source.id.clone();
        if !accept {
            self.agent
                .finish(id, "rejected", "Rejected · No changes applied".into(), None);
        } else if let Some(i) = self.tabs.iter().position(|t| p.source.matches(t, cx)) {
            let tab = &mut self.tabs[i];
            let range = p.range;
            let state = &tab.state;
            let result = tab.buffer.apply_edit(p.source.revision, || {
                state.update(cx, |e, cx| {
                    // A marked IME range takes precedence over a programmatic
                    // selection in the editor. Never replace it accidentally.
                    if e.marked_text_range(w, cx).is_some() {
                        return Err(io::Error::other(
                            "Finish composing text and request a fresh proposal.",
                        ));
                    }
                    e.set_selected_range(range.clone(), cx);
                    if e.selected_range() != range {
                        return Err(io::Error::other("Selection changed. Review a new edit."));
                    }
                    e.replace(p.new, w, cx);
                    Ok(())
                })
            });
            match result {
                Ok(()) => {
                    self.select(i, w, cx);
                    self.invalidate_analysis(cx);
                    self.preview_changed();
                    self.schedule_kotlin(cx);
                    self.config_changed(i, cx);
                    self.agent.finish(
                        id,
                        "accepted",
                        "Accepted · Unsaved edit · Cmd+S to save".into(),
                        None,
                    );
                }
                Err(e) => self.agent.finish(id, "stale", e.to_string(), None),
            }
        } else {
            self.agent.finish(
                id,
                "stale",
                "Stale proposal · Buffer changed or closed · No edits applied".into(),
                None,
            );
        }
        self.agent.visible = false;
        self.select(self.active, w, cx);
        self.status = self.agent.notice.clone();
        cx.notify();
    }
}

impl Agent {
    pub(super) fn panel(&self, studio: &Studio, cx: &Context<Studio>) -> Div {
        use workbench::control;
        let reviewing = self.pending.is_some();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(39.))
            .px_3()
            .flex_shrink_0()
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(if reviewing {
                "Review"
            } else {
                "Delegate"
            }))
            .child(
                control("close-agent-panel", "Close panel").on_click(cx.listener(|s, _, w, cx| {
                    s.toggle_agent(w, cx);
                })),
            );
        let mut contents = div()
            .id("agent-workbench-content")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .px_3()
            .py_3();
        if let Some(p) = &self.pending {
            let valid = studio.tabs.iter().any(|tab| p.source.matches(tab, cx));
            let apply_id = p.source.id.clone();
            let dismiss_id = apply_id.clone();
            contents = contents
                .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("Proposed edit"))
                .child(div().text_color(ui_color(DIM)).child(format!(
                    "Local agent · {} · Line {}", name(&p.source.path), p.line
                )))
                .child(div().text_size(px(12.)).text_color(ui_color(DIM)).child(
                    p.source.path.display().to_string()
                ))
                .when(!valid, |contents| contents.child(
                    div().px_2().py_1().bg(ui_color(0x352f27)).text_color(ui_color(0xecc585))
                        .child("Stale proposal · The buffer changed or closed. The agent needs a fresh snapshot.")
                ))
                .child(
                    div().id("proposal-preview").overflow_x_scroll().flex_shrink_0()
                        .border_1().border_color(ui_color(EDGE)).rounded_sm().font_family(panels::MONO).text_size(px(12.))
                        .children([
                            ("−", &p.old, 0xffb2a1, 0x392629),
                            ("+", &p.new, 0x99e3b2, 0x20372e),
                        ].into_iter().filter(|(_, text, _, _)| !text.is_empty()).map(|(sign, text, color, bg)| {
                            div()
                                .bg(ui_color(bg))
                                .text_color(ui_color(color))
                                .whitespace_nowrap()
                                .px_2()
                                .py_1()
                                .child(proposal_preview(sign, text))
                        })),
                )
                .child(div().flex().flex_wrap().gap_1()
                    .when(valid, |row| row
                        .child(control("apply-agent-edit", "Apply to buffer")
                            .bg(ui_color(0x24503a)).text_color(ui_color(0xb8f2cf))
                            .on_click(cx.listener(move |s, _, w, cx| s.decide(&apply_id, true, w, cx))))
                        .child(control("agent-open-source", "Show source")
                            .on_click(cx.listener(|s, _, w, cx| s.open_agent_source(w, cx)))))
                    .child(control("dismiss-agent-edit", if valid { "Dismiss" } else { "Clear stale proposal" })
                        .on_click(cx.listener(move |s, _, w, cx| s.decide(&dismiss_id, !valid, w, cx)))));
        } else {
            if let Some(tab) = studio.tabs.get(studio.active) {
                let editor = tab.state.read(cx);
                let source = editor.text();
                let selection = editor.selected_range();
                let first = source.offset_to_point(selection.start).row + 1;
                let location = if selection.is_empty() {
                    format!("Line {first}")
                } else {
                    let last = source.offset_to_point(selection.end.saturating_sub(1)).row + 1;
                    if last == first {
                        format!("Selection · Line {first}")
                    } else {
                        format!("Selection · Lines {first}–{last}")
                    }
                };
                contents = contents
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name(tab.buffer.path())),
                    )
                    .child(div().text_color(ui_color(DIM)).child(location));
            }
            contents = contents.child(
                div().text_color(ui_color(DIM)).child(if self.endpoint.is_some() {
                    "Local clients on this account can read this project and unsaved changes. Edits require review."
                } else {
                    "Enable sharing to connect a local agent to this project and its unsaved buffers."
                })
            );
            if let Some(socket) = &self.endpoint {
                let path = socket.display().to_string();
                contents = contents.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            control("copy-agent-path", "Copy path").on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                                },
                            )),
                        )
                        .child(
                            control("stop-agent-sharing", "Stop sharing").on_click(cx.listener(
                                |s, _, _, cx| {
                                    s.agent = Agent::default();
                                    s.agent.visible = true;
                                    s.agent.notice = "Sharing stopped".into();
                                    cx.notify();
                                },
                            )),
                        )
                        .when(!self.history.is_empty(), |row| {
                            row.child(
                                control(
                                    "agent-history-toggle",
                                    if self.show_history {
                                        "Latest"
                                    } else {
                                        "Recent"
                                    },
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.agent.show_history = !s.agent.show_history;
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                );
            } else if self.bridge.is_none() {
                contents = contents.child(
                    div().flex().child(
                        control("enable-agent-sharing", "Enable sharing")
                            .bg(ui_color(0x324561))
                            .on_click(cx.listener(|s, _, _, cx| s.share_window(cx))),
                    ),
                );
            }
            if self.show_history {
                contents = contents.children(self.history.iter().map(|(_, result)| {
                    div()
                        .text_size(px(12.))
                        .text_color(ui_color(DIM))
                        .child(result["message"].as_str().unwrap_or_default().to_string())
                }));
            } else if !self.notice.is_empty() {
                contents = contents.child(
                    div()
                        .text_size(px(12.))
                        .text_color(ui_color(DIM))
                        .child(self.notice.clone()),
                );
            }
        }
        if let Some(scan) = &self.scan {
            contents =
                contents.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .items_center()
                        .child(format!("Searching worktree · {}", scan.query))
                        .child(control("cancel-agent-search", "Cancel search").on_click(
                            cx.listener(|s, _, _, cx| {
                                s.agent.cancel_scan();
                                cx.notify();
                            }),
                        )),
                );
        }
        div()
            .relative()
            .track_focus(&studio.review_focus)
            .flex_shrink_0()
            .min_h_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(ui_color(EDGE))
            .bg(ui_color(PANEL))
            .child(header)
            .child(contents)
    }
}

fn proposal_preview(sign: &str, text: &str) -> String {
    let mut preview = String::new();
    for line in text.split_inclusive('\n') {
        preview.push_str(sign);
        preview.push_str("  ");
        let (content, newline) = line.strip_suffix('\n').map_or((line, false), |s| (s, true));
        for ch in content.chars() {
            // Render invisible change characters explicitly, preserving Kotlin punctuation.
            if ch.is_control()
                || ch.escape_debug().next() == Some('\\') && ch != '\\' && ch != '"' && ch != '\''
            {
                preview.extend(ch.escape_debug());
            } else {
                preview.push(ch);
            }
        }
        if newline {
            preview.push_str(" ⏎\n");
        }
    }
    preview
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{
        AppContext, Context, Project, Request, Studio, TestAppContext, Value, base, json, px, size,
    };
    use gpui_kit::test::TestWindowExt;

    fn call(s: &mut Studio, cx: &mut Context<Studio>, r: Request) -> Value {
        s.agent_request(r, cx).unwrap()().unwrap()
    }
    fn propose(s: &mut Studio, cx: &mut Context<Studio>) -> String {
        let snapshot = call(s, cx, Request::Snapshot { path: None });
        let revision = snapshot["revision"].as_str().unwrap().to_owned();
        let pending = call(
            s,
            cx,
            Request::Propose {
                revision: revision.clone(),
                start: 0,
                end: 2,
                text: "beta".into(),
            },
        );
        assert_eq!(pending["status"], "pending");
        revision
    }

    #[gpui_kit::test]
    fn review_live_selection_and_refuse_changed_or_reopened_text(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("A.kt");
        std::fs::write(&path, "λ\n").unwrap();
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
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| {
                s.agent.endpoint = Some(dir.path().join("session/workspace.sock"));
                s.open("A.kt".into(), w, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let state = v.read(cx).tabs[0].state.clone();
            state.update(cx, |e, cx| e.set_selected_range(2..2, cx));
            w.input("live", cx);
            state.update(cx, |e, cx| e.set_selected_range(2..6, cx));
            v.update(cx, |s, cx| {
                let snap = call(s, cx, Request::Snapshot { path: None });
                assert_eq!(snap["text"], "λlive\n");
                assert_eq!(snap["selection"], json!({"start":2,"end":6}));
                assert_eq!(snap["cursor"], 6);
                assert_eq!(snap["modified"], true);
                assert_eq!(
                    call(
                        s,
                        cx,
                        Request::Search {
                            query: "live".into()
                        }
                    )["hits"][0]["start"],
                    2
                );
                assert!(
                    s.agent_request(
                        Request::Propose {
                            revision: snap["revision"].as_str().unwrap().into(),
                            start: 1,
                            end: 2,
                            text: "split".into()
                        },
                        cx
                    )
                    .is_err()
                );
                propose(s, cx);
            });
            assert!(!v.read(cx).agent.visible);
            w.input("new", cx);
            w.click("workbench-review", cx);
            w.click("dismiss-agent-edit", cx);
            assert_eq!(state.read(cx).value(), "λnew\n");
            assert_eq!(v.read(cx).agent.history[0].1["status"], "stale");
            v.update(cx, propose);
            w.click("workbench-review", cx);
            w.click("dismiss-agent-edit", cx);
            assert_eq!(state.read(cx).value(), "λnew\n");
            assert_eq!(v.read(cx).agent.history[0].1["status"], "rejected");
            v.update(cx, propose);
            w.click("workbench-review", cx);
            w.click("apply-agent-edit", cx);
            assert_eq!(state.read(cx).value(), "betanew\n");
            assert_eq!(v.read(cx).agent.history[0].1["status"], "accepted");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "λ\n");
            v.update(cx, |s, cx| {
                s.close(true, w, cx);
                s.open("A.kt".into(), w, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| {
                propose(s, cx);
                s.close(false, w, cx);
                s.open("A.kt".into(), w, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("workbench-review", cx);
            w.click("dismiss-agent-edit", cx);
            assert_eq!(v.read(cx).agent.history[0].1["status"], "stale");
            assert_eq!(v.read(cx).tabs[0].state.read(cx).value(), "λ\n");
            v.update(cx, |s, cx| {
                let task = call(
                    s,
                    cx,
                    Request::Scan {
                        query: "live".into(),
                    },
                );
                let id = task["id"].as_str().unwrap().to_owned();
                call(s, cx, Request::Cancel { id: id.clone() });
                assert_eq!(call(s, cx, Request::Result { id })["status"], "cancelled");
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(v.read(cx).agent.history[0].1["status"], "cancelled"));
    }
}
