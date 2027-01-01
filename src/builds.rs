//! Per-window Gradle task selection, output and compiler locations.
use super::*;
mod devices;
mod preview;
mod semantic;
mod variants;
pub(crate) use devices::Devices;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::{
    base::input::{Diagnostic as Marker, DiagnosticSeverity, RopeExt},
    component::input::{Input, InputState},
};
use std::{
    collections::VecDeque,
    io,
    ops::Range,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};
use vulpin::sync::SyncModel;
use vulpin::{
    build::{BuildEvent, BuildResult, Diagnostic, PreviewSession, Severity},
    gradle::GradleProject,
};

const MAX_LOG: usize = 1000;
const MAX_PROBLEMS: usize = 256;
const SUCCESS: u32 = 0x92d9a6;
const FAILURE: u32 = 0xff9f95;

#[derive(Default, Clone, Copy, PartialEq)]
enum Page {
    #[default]
    Project,
    Variants,
    Kotlin,
    Preview,
    Devices,
    Output,
    Problems,
}

#[derive(Default)]
pub(super) struct Builds {
    variants: Vec<vulpin::sync::Variant>,
    active: Option<usize>,
    analysis: semantic::Inspection,
    preview: preview::Preview,
    syncing: bool,
    synced: bool,
    pub visible: bool,
    input: Option<Entity<InputState>>,
    loading: bool,
    model: Option<GradleProject>,
    note: String,
    page: Page,
    cancel: Option<Arc<AtomicBool>>,
    log: VecDeque<String>,
    scroll: UniformListScrollHandle,
    problems: Vec<Diagnostic>,
    omitted: usize,
    summary: String,
    color: u32,
    started: Option<SystemTime>,
}

impl Drop for Builds {
    fn drop(&mut self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Release)
        }
    }
}

enum Message {
    Model(Box<SyncModel>),
    Frame(Arc<RenderImage>),
    Output(BuildEvent),
    Done(io::Result<BuildResult>),
}

enum Job {
    Task(String),
    Sync {
        selected: Option<String>,
        inspect: bool,
    },
    Launch(devices::Launch),
    Preview(Arc<Mutex<PreviewSession>>, SvgRenderer),
}

impl Studio {
    pub(super) fn toggle_build(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.select(self.active, w, cx);
        self.builds.visible = !self.builds.visible;
        if self.builds.visible {
            self.visible = false;
            self.changes.visible = false;
            self.agent.visible = false;
            if self.builds.input.is_none() {
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder("Gradle task")
                        .default_value("build")
                });
                cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                self.builds.input = Some(input);
                self.discover(cx);
            }
        }
        cx.notify();
    }

    fn discover(&mut self, cx: &mut Context<Self>) {
        if self.builds.loading || self.builds.busy() {
            return;
        }
        self.builds.loading = true;
        self.builds.synced = false;
        self.builds.variants.clear();
        self.builds.active = None;
        self.invalidate_analysis(cx);
        self.builds.page = Page::Project;
        self.builds.note = "Reading Gradle files…".into();
        let p = self.project.clone();
        let generation = self.scan_generation;
        let job = cx
            .background_executor()
            .spawn(async move { p.discover_gradle() });
        cx.spawn(async move |me, cx| {
            let result = job.await;
            let _ = me.update(cx, |s, cx| {
                if s.scan_generation != generation {
                    return;
                }
                let b = &mut s.builds;
                b.loading = false;
                if b.syncing || !b.variants.is_empty() {
                    return;
                }
                b.model = None;
                b.note = match result {
                    Ok(Some(model)) => {
                        let tool = if model.wrapper { "./gradlew" } else { "gradle" };
                        let note = format!(
                            "{}   ·   {tool}   ·   Suggested tasks from saved files",
                            model.name
                        );
                        b.model = Some(model);
                        note
                    }
                    Ok(None) => {
                        "Open a folder with settings.gradle or build.gradle (.kts supported)".into()
                    }
                    Err(e) => e.to_string(),
                };
                if b.analysis.waiting_for_discovery {
                    b.analysis.waiting_for_discovery = false;
                    if b.visible && b.page == Page::Kotlin {
                        s.start_kotlin(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn cancel_build(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = &self.builds.analysis.flag {
            flag.store(true, Ordering::Release);
            self.builds.analysis.status = "Cancelling compiler…".into();
            cx.notify();
        }
        if let Some(cancel) = &self.builds.cancel {
            cancel.store(true, Ordering::Release);
            self.builds.summary = "Cancelling…".into();
            cx.notify();
        }
    }

    fn run_build(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.builds.busy() || self.builds.loading || self.builds.model.is_none() {
            return;
        }
        let Some(input) = &self.builds.input else {
            return;
        };
        self.run_job(
            Job::Task(input.read(cx).text().to_string().trim().to_owned()),
            w,
            cx,
        );
    }

    fn run_job(&mut self, job: Job, w: &mut Window, cx: &mut Context<Self>) {
        if self.builds.busy() {
            return;
        }
        if self.tabs.iter().any(|t| {
            t.buffer
                .saved_text()
                .is_none_or(|text| t.state.read(cx).text() != text)
        }) {
            self.status = "Save modified files before running Gradle".into();
            cx.notify();
            return;
        }
        let preview = matches!(job, Job::Preview(..));
        let inspect_after = match &job {
            Job::Sync { inspect: true, .. } => self.inspection_target(cx),
            _ => None,
        };
        if preview {
            self.builds.preview.begin();
        } else {
            self.select(self.active, w, cx);
            self.invalidate_analysis(cx);
        }
        let b = &mut self.builds;
        b.syncing = matches!(job, Job::Sync { .. });
        let task = match &job {
            Job::Task(t) => t.clone(),
            Job::Sync { selected, .. } => {
                format!("Gradle sync  {}", selected.as_deref().unwrap_or_default())
            }
            Job::Preview(..) => "Compose preview".to_owned(),
            Job::Launch(run) => format!("{}  →  {}", run.task, run.serial()),
        };
        let flag = Arc::new(AtomicBool::new(false));
        b.page = if preview { Page::Preview } else { Page::Output };
        b.log.clear();
        b.scroll = UniformListScrollHandle::new();
        b.problems.clear();
        b.omitted = 0;
        b.started = Some(SystemTime::now());
        b.summary = format!("Running   {task}");
        b.color = BLUE;
        b.cancel = Some(flag.clone());
        if !preview {
            for tab in &self.tabs {
                tab.state.update(cx, |e, cx| {
                    if let Some(d) = e.diagnostics_mut() {
                        d.clear();
                        cx.notify()
                    }
                });
            }
        }
        let p = self.project.clone();
        let (tx, rx) = async_channel::bounded(128);
        let start = Instant::now();
        // Backpressure on a dedicated thread never blocks the UI executor.
        let worker = std::thread::Builder::new()
            .name("vulpin-gradle".into())
            .spawn(move || {
                let emit = |event| {
                    if !flag.load(Ordering::Relaxed) {
                        let _ = tx.send_blocking(Message::Output(event));
                    }
                };
                let result = match job {
                    Job::Task(name) => p.run_gradle(&name, &flag, emit),
                    Job::Sync { selected, .. } => p
                        .sync_gradle(selected.as_deref(), &flag, emit)
                        .map(|model| {
                            let _ = tx.send_blocking(Message::Model(Box::new(model)));
                            BuildResult {
                                success: true,
                                cancelled: false,
                                code: Some(0),
                            }
                        }),
                    Job::Launch(run) => run.execute(&p, &flag, emit),
                    Job::Preview(session, svg) => session
                        .lock()
                        .map_err(|_| io::Error::other("Preview session unavailable"))
                        .and_then(|mut session| session.render(&p, &flag, emit))
                        .and_then(|(result, png)| {
                            if let Some(png) = png {
                                let image = Image::from_bytes(ImageFormat::Png, png)
                                    .to_image_data(svg)
                                    .map_err(io::Error::other)?;
                                let _ = tx.send_blocking(Message::Frame(image));
                            }
                            Ok(result)
                        }),
                };
                let _ = tx.send_blocking(Message::Done(result));
            });
        if let Err(e) = worker {
            b.finish(Err(e), &task, start);
        } else {
            cx.spawn_in(w, async move |me, cx| {
                let mut pending = None;
                let mut frame = None;
                loop {
                    let first = rx.recv().await;
                    let mut done = false;
                    if me
                        .update_in(cx, |s, w, cx| {
                            let mut inspect = false;
                            let b = &mut s.builds;
                            let mut next = Some(first.unwrap_or_else(|_| {
                                Message::Done(Err(io::Error::other("Build worker stopped")))
                            }));
                            for _ in 0..128 {
                                match next.take().or_else(|| rx.try_recv().ok()) {
                                    Some(Message::Model(m)) => pending = Some(m),
                                    Some(Message::Frame(image)) => frame = Some(image),
                                    Some(Message::Output(event)) => b.record(event),
                                    Some(Message::Done(result)) => {
                                        let cancelled = b
                                            .cancel
                                            .as_ref()
                                            .is_some_and(|c| c.load(Ordering::Acquire));
                                        let result = if cancelled {
                                            Ok(BuildResult {
                                                success: false,
                                                cancelled: true,
                                                code: None,
                                            })
                                        } else {
                                            result
                                        };
                                        let synced = result.as_ref().is_ok_and(|r| r.success)
                                            && pending.is_some();
                                        let rendered = result.as_ref().is_ok_and(|r| r.success)
                                            && frame.is_some();
                                        let watching = b.page == Page::Preview;
                                        b.finish(result, &task, start);
                                        if preview {
                                            if watching {
                                                b.page = Page::Preview;
                                            }
                                            if rendered && !b.preview.stale {
                                                b.preview.replace(frame.take(), w, cx);
                                            } else {
                                                b.preview.stale = true;
                                            }
                                            b.preview.status = b.summary.clone();
                                        }
                                        if synced && let Some(model) = pending.take() {
                                            inspect = inspect_after.is_some()
                                                && b.visible
                                                && matches!(b.page, Page::Output | Page::Kotlin);
                                            b.use_model(*model, w, cx);
                                            if s.palette.as_ref().is_some_and(|p| p.is_kotlin()) {
                                                s.palette = None;
                                                s.root_focus.focus(w, cx);
                                                if let Some(tab) = s.tabs.get(s.active) {
                                                    tab.state.update(cx, |e, cx| e.focus(w, cx));
                                                }
                                            }
                                        }
                                        done = true;
                                        break;
                                    }
                                    None => break,
                                }
                            }
                            if let Some(i) = b.log.len().checked_sub(1) {
                                b.scroll.scroll_to_item(i, ScrollStrategy::Bottom);
                            }
                            if done || b.visible {
                                cx.notify();
                            }
                            if inspect && s.inspection_target(cx) == inspect_after {
                                s.check_kotlin(w, cx);
                            }
                        })
                        .is_err()
                        || done
                    {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
            })
            .detach();
        }
        cx.notify()
    }

    fn jump_problem(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.builds.problems.get(i).cloned() else {
            return;
        };
        let Some(started) = self.builds.started else {
            return;
        };
        let p = self.project.clone();
        self.open_request += 1;
        let request = self.open_request;
        let task = cx.background_executor().spawn(async move {
            let file = p.read(&d.path)?;
            if std::fs::metadata(p.0.join(&d.path))?.modified()? > started {
                return Err(io::Error::other(
                    "File changed since build · rebuild for a fresh location",
                ));
            }
            let offset = d
                .offset(&file.saved)
                .ok_or_else(|| io::Error::other("Compiler location is out of date"))?;
            let range = diagnostic_span(&file.saved, offset);
            Ok((file, range, d))
        });
        cx.spawn_in(w, async move |me, cx| {
            let result = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                if s.open_request != request || s.builds.started != Some(started) {
                    return;
                }
                let (file, range, d) = match result {
                    Ok(location) => location,
                    Err(e) => {
                        s.status = e.to_string();
                        cx.notify();
                        return;
                    }
                };
                if s.tabs.iter().any(|t| {
                    t.buffer.path() == file.path && t.state.read(cx).text() != file.saved.as_str()
                }) {
                    s.status = "Editor differs from the build · save and rebuild".into();
                    cx.notify();
                    return;
                }
                s.mount(file, w, cx);
                s.tabs[s.active].state.update(cx, |e, cx| {
                    let text = e.text();
                    let span =
                        text.offset_to_position(range.start)..text.offset_to_position(range.end);
                    e.set_selected_range(range, cx);
                    if let Some(set) = e.diagnostics_mut() {
                        set.clear();
                        set.push(
                            Marker::new(span, d.message.clone())
                                .with_source("Gradle")
                                .with_severity(if d.severity == Severity::Error {
                                    DiagnosticSeverity::Error
                                } else {
                                    DiagnosticSeverity::Warning
                                }),
                        );
                    }
                    cx.notify();
                });
                s.status = format!("{}:{}:{}   {}", name(&d.path), d.line, d.column, d.message);
                cx.notify();
            });
        })
        .detach();
    }
}

impl Builds {
    pub(super) fn busy(&self) -> bool {
        self.cancel.is_some() || self.analysis.flag.is_some()
    }
    pub(super) fn active_tool(&self) -> Option<&'static str> {
        self.visible.then_some(match self.page {
            Page::Kotlin => "Kotlin",
            Page::Devices => "Devices",
            Page::Preview => "Preview",
            _ => "Build",
        })
    }
    pub(super) fn label(&self) -> &'static str {
        if self.busy() {
            "Build  •"
        } else if self.color == FAILURE {
            "Build  !"
        } else {
            "Build"
        }
    }
    fn record(&mut self, event: BuildEvent) {
        match event {
            BuildEvent::Line(line) => {
                if self.log.len() == MAX_LOG {
                    self.log.pop_front();
                }
                self.log.push_back(line);
            }
            BuildEvent::Diagnostic(d) => {
                if self.problems.len() < MAX_PROBLEMS {
                    self.problems.push(d)
                } else {
                    self.omitted += 1;
                }
            }
        }
    }

    fn finish(&mut self, result: io::Result<BuildResult>, task: &str, start: Instant) {
        self.syncing = false;
        self.cancel = None;
        let (label, color) = match result {
            Ok(r) if r.cancelled => ("Cancelled", DIM),
            Ok(r) if r.success => ("Succeeded", SUCCESS),
            Ok(_) => ("Failed", FAILURE),
            Err(error) => {
                self.record(BuildEvent::Line(error.to_string()));
                ("Failed", FAILURE)
            }
        };
        self.color = color;
        self.summary = format!(
            "{label}   ·   {:.1}s   ·   {task}",
            start.elapsed().as_secs_f32()
        );
        if color == FAILURE && !self.problems.is_empty() {
            self.page = Page::Problems;
        }
    }
}

impl Builds {
    pub(super) fn panel(
        &self,
        devices: &Devices,
        current: Option<&Tab>,
        cx: &Context<Studio>,
    ) -> Div {
        let dedicated = match self.page {
            Page::Kotlin => Some("Kotlin"),
            Page::Preview => Some("Compose Preview"),
            Page::Devices => Some("Devices"),
            _ => None,
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .flex_shrink_0()
            .min_h(px(36.))
            .px_3()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(dedicated.unwrap_or("Build")),
            )
            .child(
                workbench::control("hide-build-tool", "Hide")
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_build(w, cx))),
            );
        let section = || {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .px_3()
                .py_1()
                .flex_shrink_0()
                .border_b_1()
                .border_color(ui_color(EDGE))
        };
        let mut pages = section();
        if dedicated.is_some() {
            pages = pages.child(
                workbench::outlined("open-build-from-tool", "Open Build")
                    .on_click(cx.listener(|s, _, w, cx| s.show_build_tasks(w, cx))),
            );
        } else {
            for (label, page) in [
                ("Tasks", Page::Project),
                ("Variants", Page::Variants),
                ("Output", Page::Output),
                ("Problems", Page::Problems),
            ] {
                let title = if page == Page::Problems && !self.problems.is_empty() {
                    format!(
                        "{label} · {}{}",
                        self.problems.len(),
                        if self.omitted > 0 { "+" } else { "" }
                    )
                } else {
                    label.to_owned()
                };
                pages = pages.child(
                    workbench::choice(label, title, self.page == page)
                        .on_click(cx.listener(move |s, _, w, cx| s.open_page(page, w, cx))),
                );
            }
        }
        let mut bar = section();
        if self.page == Page::Kotlin
            && let Some(tab) =
                current.filter(|t| t.buffer.path().extension().is_some_and(|ext| ext == "kt"))
        {
            bar = bar
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(ui_color(DIM))
                        .child(name(tab.buffer.path())),
                )
                .child(
                    workbench::control("kotlin-caret-usages", "Find usages").on_click(
                        cx.listener(|s, _, w, cx| s.kotlin(vulpin::kotlin::Query::Usages, w, cx)),
                    ),
                )
                .child(
                    workbench::control("kotlin-caret-definition", "Definition").on_click(
                        cx.listener(|s, _, w, cx| {
                            s.kotlin(vulpin::kotlin::Query::Definition, w, cx)
                        }),
                    ),
                );
        }
        if self.busy() {
            bar = bar.child(
                action(if self.analysis.flag.is_some() {
                    "Cancel compiler"
                } else {
                    "Cancel build"
                })
                .text_color(ui_color(FAILURE))
                .on_click(cx.listener(|s, _, _, cx| s.cancel_build(cx))),
            );
        } else {
            if matches!(self.page, Page::Project | Page::Output | Page::Problems)
                && let Some(input) = &self.input
                && self.model.is_some()
                && !self.loading
            {
                bar = bar
                    .child(div().text_color(ui_color(DIM)).child("Gradle task"))
                    .child(div().min_w(px(132.)).flex_1().child(Input::new(input)))
                    .child(
                        workbench::choice("Run task", "Run task", true)
                            .on_click(cx.listener(|s, _, w, cx| s.run_build(w, cx))),
                    );
            }
            bar = match self.page {
                Page::Variants => bar.child(
                    action("Sync Gradle")
                        .bg(ui_color(0x324561))
                        .on_click(cx.listener(|s, _, w, cx| s.sync_project(w, cx))),
                ),
                Page::Kotlin => bar
                    .child(
                        action(if self.analysis.live {
                            "Live on"
                        } else {
                            "Live off"
                        })
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_live_kotlin(cx))),
                    )
                    .child(if self.kotlin_needs_sync() {
                        action("Sync & inspect")
                            .bg(ui_color(0x324561))
                            .on_click(cx.listener(|s, _, w, cx| s.sync_and_inspect(w, cx)))
                    } else {
                        action("Inspect at caret")
                            .bg(ui_color(0x324561))
                            .on_click(cx.listener(|s, _, w, cx| s.check_kotlin(w, cx)))
                    }),
                Page::Preview => bar
                    .child(
                        action(if self.preview.auto {
                            "Auto on"
                        } else {
                            "Auto off"
                        })
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_preview_auto(cx))),
                    )
                    .child(
                        action("Render preview")
                            .bg(ui_color(0x324561))
                            .on_click(cx.listener(|s, _, w, cx| s.render_preview(w, cx))),
                    ),
                Page::Devices => bar.child(
                    action("Refresh devices")
                        .on_click(cx.listener(|s, _, _, cx| s.refresh_devices(cx))),
                ),
                Page::Project => bar.child(
                    workbench::outlined("rescan-gradle", "Rescan")
                        .on_click(cx.listener(|s, _, _, cx| s.discover(cx))),
                ),
                _ => bar,
            };
        }
        let mut root = div()
            .relative()
            .size_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(ui_color(0x171a20))
            .border_t_1()
            .border_color(ui_color(EDGE))
            .overflow_hidden()
            .child(header)
            .child(pages)
            .child(bar);
        let mut line = div()
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px_3()
            .gap_3()
            .text_size(px(12.));
        if matches!(
            self.page,
            Page::Kotlin | Page::Variants | Page::Devices | Page::Preview
        ) {
            let label = match self.page {
                Page::Devices => devices.status.clone(),
                Page::Preview => self.preview.status.clone(),
                Page::Kotlin => self.analysis.status.clone(),
                _ => self.variant_label(),
            };
            line = line.child(div().text_color(ui_color(BLUE)).truncate().child(label));
        } else if self.page == Page::Project {
            line = line.child(
                div()
                    .text_color(ui_color(BLUE))
                    .truncate()
                    .child(self.note.clone()),
            );
        } else {
            line = line.child(
                div()
                    .text_color(ui_color(self.color))
                    .truncate()
                    .child(self.summary.clone()),
            );
        }
        line = line.child(div().flex_1());
        if self.page == Page::Output && !self.log.is_empty() {
            line = line.child(action("Copy output").on_click(cx.listener(|s, _, _, cx| {
                let lines = s
                    .builds
                    .log
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                cx.write_to_clipboard(ClipboardItem::new_string(lines));
                s.status = "Copied retained Gradle output".into();
                cx.notify();
            })));
        }
        line = line.child(
            div()
                .text_color(ui_color(DIM))
                .truncate()
                .child(match self.page {
                    Page::Kotlin => "Includes unsaved edits",
                    Page::Devices => "Build & run installs the selected APK",
                    Page::Preview => "Renders saved source",
                    _ => "Run tasks only in trusted projects",
                }),
        );
        root = root.child(line);
        let body = div().flex_1().min_h_0().overflow_hidden();
        root = root.child(match self.page {
            Page::Variants => body.child(self.variants(cx)),
            Page::Preview => body.child(self.preview.render()),
            Page::Devices => body.child(devices.render(self, cx)),
            Page::Kotlin => body.child(self.analysis.render(self, cx)),
            Page::Project => {
                let selected = self.input.as_ref().map(|input| input.read(cx).value());
                let mut list = div().id("gradle-modules").size_full().overflow_y_scroll();
                if let Some(active) = self.active_variant() {
                    let task = active.task.clone();
                    list = list.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .bg(ui_color(PANEL))
                            .border_b_1()
                            .border_color(ui_color(EDGE))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{} / {}", active.module, active.name)),
                            )
                            .child(
                                div()
                                    .font_family(panels::MONO)
                                    .text_color(ui_color(DIM))
                                    .child(task.clone()),
                            )
                            .child(div().flex_1())
                            .when(!self.busy(), |row| {
                                row.child(
                                    workbench::control(
                                        "build-active-target",
                                        "Run selected target",
                                    )
                                    .bg(ui_color(0x324561))
                                    .on_click(cx.listener(
                                        move |s, _, w, cx| {
                                            s.run_job(Job::Task(task.clone()), w, cx)
                                        },
                                    )),
                                )
                            })
                            .child(
                                workbench::control("build-change-target", "Change target")
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.open_page(Page::Variants, w, cx)
                                    })),
                            ),
                    );
                } else if self.model.is_some() && !self.busy() && !self.loading {
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_1()
                            .child(
                                workbench::control("build-sync-targets", "Load build targets")
                                    .bg(ui_color(0x324561))
                                    .on_click(cx.listener(|s, _, w, cx| s.sync_project(w, cx))),
                            )
                            .child(
                                div()
                                    .text_color(ui_color(DIM))
                                    .child("Sync Gradle to choose a compilation."),
                            ),
                    );
                }
                if let Some(model) = &self.model {
                    for note in &model.warnings {
                        list = list.child(
                            div()
                                .px_3()
                                .text_color(ui_color(FAILURE))
                                .child(note.clone()),
                        );
                    }
                    list = list.child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Module tasks"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(ui_color(DIM))
                                    .child("Choose a task to fill the Gradle task field."),
                            ),
                    );
                    for (i, module) in model.modules.iter().enumerate() {
                        let title = if module.path == ":" {
                            "Root project"
                        } else {
                            &module.path
                        };
                        let mut row = div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.to_owned()),
                            )
                            .child(div().text_size(px(12.)).text_color(ui_color(DIM)).child(
                                format!(
                                    "{} tasks · {} variants",
                                    module.tasks.len(),
                                    module.variants.len()
                                ),
                            ))
                            .child(div().flex_1());
                        if let Some(path) = module.build_file.clone() {
                            row = row.child(
                                workbench::outlined(("gradle-script", i), "Open script").on_click(
                                    cx.listener(move |s, _, w, cx| s.open(path.clone(), w, cx)),
                                ),
                            );
                        }
                        let mut choices = div().flex().flex_wrap().gap_1();
                        for (j, task) in module.tasks.iter().take(16).enumerate() {
                            let selector = task.clone();
                            let active = selected.as_ref().is_some_and(|value| {
                                value.trim_start_matches(':') == task.trim_start_matches(':')
                            });
                            choices = choices.child(
                                workbench::choice(
                                    ("task", i * 1024 + j),
                                    task.rsplit(':').next().unwrap_or(task).to_owned(),
                                    active,
                                )
                                .border_color(ui_color(if active { BLUE } else { EDGE }))
                                .disabled(self.busy())
                                .on_click(cx.listener(
                                    move |s, _, w, cx| {
                                        if let Some(input) = &s.builds.input
                                            && !s.builds.busy()
                                        {
                                            input.update(cx, |e, cx| {
                                                e.set_value(selector.clone(), w, cx)
                                            });
                                            cx.notify();
                                        }
                                    },
                                )),
                            );
                        }
                        list = list.child(
                            div()
                                .mx_3()
                                .my_1()
                                .p_2()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .border_1()
                                .border_color(ui_color(EDGE))
                                .rounded_sm()
                                .child(row)
                                .child(choices),
                        );
                    }
                }
                body.child(list)
            }
            Page::Output if !self.log.is_empty() => body
                .relative()
                .child(
                    uniform_list(
                        "gradle-output",
                        self.log.len(),
                        cx.processor(|s, range: Range<usize>, _, _| {
                            range
                                .filter_map(|i| s.builds.log.get(i))
                                .map(|line| {
                                    let color = if line.starts_with("e:")
                                        || line.starts_with("BUILD FAILED")
                                    {
                                        FAILURE
                                    } else if line.starts_with("BUILD SUCCESSFUL") {
                                        SUCCESS
                                    } else if line.starts_with("> Task") {
                                        BLUE
                                    } else {
                                        INK
                                    };
                                    div()
                                        .px_3()
                                        .h(px(20.))
                                        .font_family(panels::MONO)
                                        .text_size(px(12.))
                                        .text_color(ui_color(color))
                                        .whitespace_nowrap()
                                        .child(line.clone())
                                })
                                .collect()
                        }),
                    )
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(
                        self.log
                            .iter()
                            .enumerate()
                            .max_by_key(|(_, line)| line.len())
                            .map(|(i, _)| i),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .child(Scrollbar::horizontal(&self.scroll).viewport_from_layout())
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            Page::Problems if !self.problems.is_empty() => {
                let mut list = div().id("gradle-problems").size_full().overflow_y_scroll();
                for (i, d) in self.problems.iter().enumerate() {
                    let (title, color) = if d.severity == Severity::Error {
                        ("Error", FAILURE)
                    } else {
                        ("Warning", 0xffd08a)
                    };
                    list = list.child(
                        div()
                            .id(("problem", i))
                            .cursor_pointer()
                            .hover(|d| d.bg(ui_color(PANEL)))
                            .px_3()
                            .py_1()
                            .child(
                                div()
                                    .flex()
                                    .gap_3()
                                    .child(div().text_color(ui_color(color)).child(title))
                                    .child(div().flex_1().min_w_0().child(d.message.clone())),
                            )
                            .child(div().pl(px(44.)).text_color(ui_color(BLUE)).child(format!(
                                "{}:{}:{}",
                                d.path.display(),
                                d.line,
                                d.column
                            )))
                            .on_click(cx.listener(move |s, _, w, cx| s.jump_problem(i, w, cx))),
                    );
                }
                body.child(list)
            }
            _ => body.child(
                div()
                    .px_3()
                    .text_color(ui_color(DIM))
                    .child(if self.busy() {
                        "Waiting for Gradle…"
                    } else if self.page == Page::Problems {
                        "No file diagnostics"
                    } else {
                        "Select a task from Project tasks or enter its full name."
                    }),
            ),
        });
        root
    }
}

// Compiler locations often name the '=' of an assignment. Give punctuation
// a visible range as well, and keep long identifiers bounded.
fn diagnostic_span(text: &str, offset: usize) -> Range<usize> {
    let mut end = offset;
    for c in text[offset..].chars().take(128) {
        if matches!(c, '\r' | '\n') {
            break;
        }
        if !c.is_alphanumeric() && c != '_' {
            if offset == end {
                end += c.len_utf8();
            }
            break;
        }
        end += c.len_utf8();
    }
    offset..end
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn compiler_spans_cover_identifiers_and_punctuation() {
    let text = "π = 🏔\n";
    for (offset, expected) in [(0, "π"), (3, "="), (5, "🏔"), (9, ""), (10, "")] {
        assert_eq!(&text[diagnostic_span(text, offset)], expected);
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{
        AppContext, Context, Diagnostic, Project, Severity, Studio, SystemTime, TestAppContext,
        base, px, size,
    };
    use gpui_kit::test::TestWindowExt;

    #[gpui_kit::test]
    fn discovery_problem_navigation_and_dirty_guards(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Trail.kt");
        std::fs::write(&file, "val n = 1\n").unwrap();
        std::fs::write(
            dir.path().join("settings.gradle.kts"),
            "rootProject.name = \"Trail\"",
        )
        .unwrap();
        let p = Project::open(dir.path()).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let v = cx.new(|cx| Studio::new(p, w, cx));
                view = Some(v.clone());
                base::Root::new(v, w, cx)
            },
        );
        let v = view.unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("tools-build", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| {
                assert_eq!(s.builds.model.as_ref().unwrap().name, "Trail");
                assert!(!s.builds.busy());
                s.builds.started = Some(SystemTime::now());
                s.builds.problems.push(Diagnostic {
                    path: "Trail.kt".into(),
                    line: 1,
                    column: 7,
                    message: "Assignment".into(),
                    severity: Severity::Error,
                });
                s.jump_problem(0, w, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let state = v.read(cx).tabs[0].state.clone();
            assert_eq!(state.read(cx).selected_range(), 6..7);
            assert_eq!(state.read(cx).diagnostics().unwrap().len(), 1);
            w.input("==", cx);
            w.click("Run task", cx);
            assert!(v.read(cx).status.contains("Save modified"));
            assert!(!v.read(cx).builds.busy());
            v.update(cx, |s, cx| s.jump_problem(0, w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, _, cx| {
            let s = v.read(cx);
            assert!(s.status.contains("differs"));
            assert_eq!(s.tabs[0].state.read(cx).value(), "val n == 1\n");
            assert_eq!(s.tabs[0].state.read(cx).diagnostics().unwrap().len(), 0);
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "val n = 1\n");
    }
}
