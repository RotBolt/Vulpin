//! K2 operates on one immutable set of live snapshots. No writes to the workspace.
use super::*;
use std::sync::Mutex;
use vulpin::buffer::Revision;
use vulpin::compiler::{Analysis, Scope, Session};
use vulpin::kotlin::Hit;

#[derive(Default)]
pub(super) struct Inspection {
    pub(super) flag: Option<Arc<AtomicBool>>,
    pub(super) status: String,
    result: Option<Analysis>,
    pub(super) live: bool,
    pub(super) waiting_for_discovery: bool,
    pending: Option<Task<()>>,
    session: Arc<Mutex<Session>>,
}

impl Drop for Inspection {
    fn drop(&mut self) {
        if let Some(f) = &self.flag {
            f.store(true, Ordering::Release);
        }
    }
}

impl Studio {
    pub(crate) fn kotlin_session(&self) -> (Arc<Mutex<Session>>, Scope) {
        let scope = self
            .builds
            .active_variant()
            .map(vulpin::sync::Variant::kotlin_scope)
            .unwrap_or_default();
        (self.builds.analysis.session.clone(), scope)
    }

    pub(crate) fn invalidate_analysis(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.builds.analysis;
        if let Some(flag) = &view.flag {
            flag.store(true, Ordering::Release);
        }
        if let Some(result) = view.result.take() {
            for tab in &self.tabs {
                if result
                    .diagnostics
                    .iter()
                    .any(|d| d.path == tab.buffer.path())
                {
                    tab.state.update(cx, |editor, cx| {
                        if let Some(set) = editor.diagnostics_mut() {
                            set.clear();
                            cx.notify();
                        }
                    })
                }
            }
            view.status = "Inputs changed · inspect again".into();
            cx.notify();
        }
    }

    pub(crate) fn check_kotlin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Kotlin, w, cx);
        self.start_kotlin(cx);
    }

    pub(super) fn inspection_target(&self, cx: &Context<Self>) -> Option<(Revision, usize)> {
        let tab = self.tabs.get(self.active)?;
        tab.buffer
            .path()
            .extension()
            .is_some_and(|e| e == "kt")
            .then(|| (tab.buffer.revision(), tab.state.read(cx).cursor()))
    }

    pub(super) fn sync_and_inspect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inspection_target(cx).is_none() {
            self.start_kotlin(cx);
            return;
        }
        self.run_job(
            Job::Sync {
                selected: None,
                inspect: true,
            },
            w,
            cx,
        );
    }

    pub(super) fn toggle_live_kotlin(&mut self, cx: &mut Context<Self>) {
        self.builds.analysis.live = !self.builds.analysis.live;
        if self.builds.analysis.live {
            self.schedule_kotlin(cx);
        } else {
            self.builds.analysis.pending = None;
        }
        cx.notify();
    }

    pub(crate) fn schedule_kotlin(&mut self, cx: &mut Context<Self>) {
        if !self.builds.analysis.live {
            return;
        }
        self.builds.analysis.pending = Some(cx.spawn(async move |me, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = me.update(cx, |s, cx| s.start_kotlin(cx));
        }));
    }

    pub(super) fn start_kotlin(&mut self, cx: &mut Context<Self>) {
        if self.builds.busy() || self.palette.is_some() {
            return;
        }
        self.invalidate_analysis(cx);
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|t| t.buffer.path().extension().is_some_and(|e| e == "kt"))
        else {
            self.builds.analysis.status =
                "Open a .kt source file and place the caret on an expression".into();
            cx.notify();
            return;
        };
        let path = tab.buffer.path().to_owned();
        let offset = tab.state.read(cx).cursor();
        let line = tab.state.read(cx).text().offset_to_point(offset).row + 1;
        if self.builds.loading {
            self.builds.analysis.waiting_for_discovery = true;
            self.builds.analysis.status = "Reading Gradle files…".into();
            cx.notify();
            return;
        }
        if self.builds.kotlin_needs_sync() {
            self.builds.analysis.status = "Sync Gradle to load Kotlin dependencies".into();
            cx.notify();
            return;
        }
        let (label, scope) = match self.builds.active_variant() {
            Some(v) if v.roots.is_empty() => {
                self.builds.analysis.status =
                    "No sources in this variant · choose another compilation".into();
                cx.notify();
                return;
            }
            Some(v) => (format!("{} / {}", v.module, v.name), v.kotlin_scope()),
            None if self.builds.synced => {
                self.builds.analysis.status =
                    "Gradle sync found no supported Kotlin compilation".into();
                cx.notify();
                return;
            }
            None => (
                "Project sources · no Gradle classpath".into(),
                Scope::default(),
            ),
        };
        let live: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| {
                matches!(
                    t.buffer.path().extension().and_then(|e| e.to_str()),
                    Some("kt" | "java")
                )
            })
            .map(|t| (t.buffer.path().to_owned(), t.state.read(cx).text().clone()))
            .collect();
        let revisions: Vec<_> = self.tabs.iter().map(|t| t.buffer.revision()).collect();
        let flag = Arc::new(AtomicBool::new(false));
        self.builds.analysis.flag = Some(flag.clone());
        self.builds.analysis.status = format!("Analyzing {}   ·   {label}…", name(&path));
        let project = self.project.clone();
        let start = Instant::now();
        let worker = flag.clone();
        let file = name(&path);
        let session = self.builds.analysis.session.clone();
        let task = cx.background_executor().spawn(async move {
            let result = session
                .lock()
                .map_err(|_| io::Error::other("Kotlin worker unavailable"))
                .and_then(|mut session| {
                    session.inspect(&project, &path, offset, &live, &scope, &worker)
                });
            (result, live)
        });
        cx.spawn(async move |me, cx| {
            let (result, live) = task.await;
            let _ = me.update(cx, |s, cx| {
                let view = &mut s.builds.analysis;
                if !view.flag.as_ref().is_some_and(|f| Arc::ptr_eq(&flag, f)) {
                    return;
                }
                view.flag = None;
                cx.notify();
                if flag.load(Ordering::Acquire)
                    || !s.tabs.iter().map(|t| t.buffer.revision()).eq(revisions)
                    || live.iter().any(|(path, text)| {
                        !s.tabs
                            .iter()
                            .any(|t| t.buffer.path() == path && t.state.read(cx).text() == text)
                    })
                {
                    view.status = "Analysis cancelled or inputs changed · inspect again".into();
                    return;
                }
                let r = match result {
                    Ok(r) => r,
                    Err(e) => {
                        view.status = e.to_string();
                        return;
                    }
                };
                for tab in &s.tabs {
                    let mut marks: Vec<_> = r
                        .locations
                        .iter()
                        .zip(&r.diagnostics)
                        .filter_map(|(h, d)| {
                            let h = h.as_ref()?;
                            (h.path == tab.buffer.path()).then_some((h, d))
                        })
                        .collect();
                    if marks.is_empty() {
                        continue;
                    }
                    marks.sort_by_key(|(h, _)| h.range.start);
                    tab.state.update(cx, |e, cx| {
                        let text = e.text().clone();
                        if let Some(set) = e.diagnostics_mut() {
                            set.reset(&text);
                            for (hit, d) in marks {
                                let span = text.offset_to_position(hit.range.start)
                                    ..text.offset_to_position(hit.range.end);
                                set.push(
                                    Marker::new(span, d.message.clone())
                                        .with_source("Kotlin K2")
                                        .with_severity(if d.severity == Severity::Error {
                                            DiagnosticSeverity::Error
                                        } else {
                                            DiagnosticSeverity::Warning
                                        }),
                                );
                            }
                            cx.notify();
                        }
                    });
                }
                view.status = format!(
                    "Kotlin K2   ·   {file}:{line}   ·   {label}   ·   {} files   ·   {}   ·   {:.2}s",
                    r.sources,
                    if r.reused_model {
                        "Reused analysis".into()
                    } else {
                        format!("{} updated", r.changed_sources)
                    },
                    start.elapsed().as_secs_f32()
                );
                view.result = Some(r);
            });
        })
        .detach();
        cx.notify();
    }

    fn compiler_jump(&mut self, hit: Hit, w: &mut Window, cx: &mut Context<Self>) {
        if self.builds.analysis.result.is_some() {
            self.open_at(hit.path, Some((hit.range, hit.text)), w, cx);
        }
    }
}

impl Builds {
    pub(super) fn kotlin_needs_sync(&self) -> bool {
        self.model.is_some() && !self.synced
    }
}

impl Inspection {
    pub(super) fn render(&self, b: &Builds, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let mut list = div()
            .id("k2-results")
            .size_full()
            .overflow_y_scroll()
            .px_3();
        let Some(result) = &self.result else {
            if self.flag.is_some() {
                return list.child(
                    div()
                        .py_2()
                        .text_color(ui_color(DIM))
                        .child("Resolving types and declarations in the local Kotlin compiler…"),
                );
            }
            if b.kotlin_needs_sync() {
                return list.child(div().py_2().child(
                    "Use Sync & inspect to evaluate Gradle build scripts, load dependencies and resolve the expression at the caret.",
                ));
            }
            list = list.child(
                div()
                    .py_2()
                    .child("Inspect a Kotlin expression with ⌘⌥K. Unsaved changes are included."),
            );
            if let Some(v) = b.active_variant() {
                list = list.child(
                    div()
                        .text_color(ui_color(DIM))
                        .child(format!("Active compilation   {}  /  {}", v.module, v.name)),
                );
            }
            return list;
        };
        let mut row = div()
            .flex()
            .gap_3()
            .items_center()
            .min_h(px(36.))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(div().text_color(ui_color(DIM)).child("Inferred type"))
            .child(
                div()
                    .font_family(panels::MONO)
                    .flex_1()
                    .truncate()
                    .text_color(ui_color(BLUE))
                    .child(
                        result
                            .inferred
                            .clone()
                            .unwrap_or_else(|| "No resolved expression at the caret".into()),
                    ),
            );
        if let Some(hit) = result.definition.clone() {
            row = row.child(
                action("Go to declaration")
                    .bg(ui_color(0x324561))
                    .on_click(cx.listener(move |s, _, w, cx| s.compiler_jump(hit.clone(), w, cx))),
            );
        }
        list = list.child(row);
        if let Some(hit) = &result.definition {
            list = list.child(
                div()
                    .py_1()
                    .text_color(ui_color(DIM))
                    .truncate()
                    .child(format!(
                        "{}:{}    ·    {}",
                        hit.path.display(),
                        hit.line,
                        hit.preview
                    )),
            );
        }
        if result.diagnostics.is_empty() {
            list = list.child(
                div()
                    .py_2()
                    .text_color(ui_color(SUCCESS))
                    .child("No compiler diagnostics"),
            );
        }
        for (i, (d, location)) in result.diagnostics.iter().zip(&result.locations).enumerate() {
            let (label, color) = if d.severity == Severity::Error {
                ("Error", FAILURE)
            } else {
                ("Warning", 0xffd08a)
            };
            list = list.child(
                div()
                    .id(("k2-problem", i))
                    .py_1()
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(div().text_color(ui_color(color)).child(label))
                            .child(div().flex_1().min_w_0().child(d.message.clone())),
                    )
                    .child(div().text_color(ui_color(BLUE)).child(format!(
                        "{}:{}:{}",
                        d.path.display(),
                        d.line,
                        d.column
                    )))
                    .when_some(location.clone(), |row, hit| {
                        row.cursor_pointer()
                            .hover(|h| h.bg(ui_color(PANEL)))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.compiler_jump(hit.clone(), w, cx)),
                            )
                    }),
            );
        }
        if result.truncated {
            list = list.child("Showing the first 256 diagnostics");
        }
        list
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;

    #[gpui_kit::test]
    fn inspection_waits_for_explicit_gradle_sync(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.gradle"), "").unwrap();
        std::fs::write(dir.path().join("Main.kt"), "val trail = TrailCard()\n").unwrap();
        let project = Project::open(dir.path()).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let studio = cx.new(|cx| Studio::new(project, w, cx));
                view = Some(studio.clone());
                base::Root::new(studio, w, cx)
            },
        );
        let view = view.unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            view.update(cx, |s, cx| s.open("Main.kt".into(), w, cx))
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, w, cx| {
            view.update(cx, |s, cx| s.check_kotlin(w, cx))
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, _, cx| {
            let studio = view.read(cx);
            assert!(studio.builds.page == super::Page::Kotlin);
            assert!(studio.builds.kotlin_needs_sync());
            assert!(studio.builds.analysis.status.contains("Sync Gradle"));
            assert!(studio.builds.analysis.result.is_none());
            assert!(!studio.builds.busy());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn live_k2_diagnostics_disappear_when_a_dependency_changes(cx: &mut TestAppContext) {
        if std::env::var_os("VULPIN_K2_TEST").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Main.kt"), "val n: Int = label()\n").unwrap();
        std::fs::write(dir.path().join("Other.kt"), "fun label() = 1\n").unwrap();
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
        for path in ["Main.kt", "Other.kt"] {
            cx.update_window(h.into(), |_, w, cx| {
                v.update(cx, |s, cx| s.open(path.into(), w, cx))
            })
            .unwrap();
            cx.run_until_parked();
        }
        cx.update_window(h.into(), |_, w, cx| {
            let other = v.read(cx).tabs[1].state.clone();
            other.update(cx, |e, cx| e.set_selected_range(14..15, cx));
            w.input("\"abc\"", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| {
                s.select(0, w, cx);
                s.tabs[0]
                    .state
                    .update(cx, |e, cx| e.set_selected_range(15..15, cx));
                s.check_kotlin(w, cx);
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let s = v.read(cx);
            let r = s.builds.analysis.result.as_ref().expect("K2 response");
            assert_eq!(
                r.definition.as_ref().unwrap().path.to_str(),
                Some("Other.kt")
            );
            assert!(r.inferred.as_ref().unwrap().contains("String"));
            assert_eq!(s.tabs[0].state.read(cx).diagnostics().unwrap().len(), 1);
            v.update(cx, |s, cx| s.select(1, w, cx));
            w.input(" ", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, _, cx| {
            let s = v.read(cx);
            assert!(s.builds.analysis.result.is_none());
            assert_eq!(s.tabs[0].state.read(cx).diagnostics().unwrap().len(), 0);
        })
        .unwrap();
    }
}
