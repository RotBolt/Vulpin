//! A lookup owns its cancellation flag and the exact editor version it queried.
use super::*;
use gpui_kit::base::input::{Diagnostic, DiagnosticSeverity, Rope, RopeExt};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use vulpin::{buffer::Revision, kotlin::Results};

#[cfg(unix)]
#[path = "kotlin_rename.rs"]
mod rename;

pub(super) struct Lookup {
    query: Query,
    cancel: Arc<AtomicBool>,
    revision: Revision,
    source: Rope,
    results: Option<Results>,
    semantic: bool,
    dependencies: Vec<(Revision, Rope)>,
    #[cfg(unix)]
    rename: Option<rename::Review>,
}

enum Output {
    Hits(Results, bool),
    #[cfg(unix)]
    Rename(vulpin::compiler::ReferenceReport),
}

impl Drop for Lookup {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Studio {
    pub(crate) fn kotlin(&mut self, query: Query, w: &mut Window, cx: &mut Context<Self>) {
        self.start_kotlin_lookup(query, false, w, cx);
    }

    fn start_kotlin_lookup(
        &mut self,
        query: Query,
        #[cfg_attr(not(unix), allow(unused_variables))] rename: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self
            .tabs
            .get(self.active)
            .filter(|t| language(t.buffer.path()) == "kotlin")
        else {
            self.status = "Open a Kotlin file first".into();
            cx.notify();
            return;
        };
        let path = tab.buffer.path().to_owned();
        #[cfg(unix)]
        if rename && path.extension().is_none_or(|ext| ext != "kt") {
            self.status = "Open a Kotlin source file to rename a function".into();
            cx.notify();
            return;
        }
        #[cfg(unix)]
        if path.extension().is_some_and(|e| e == "kt")
            && self
                .builds
                .active_variant()
                .is_some_and(|v| v.roots.is_empty())
        {
            self.status = "No sources in this variant · choose another compilation".into();
            cx.notify();
            return;
        }
        let revision = tab.buffer.revision();
        let source = tab.state.read(cx).text().clone();
        let offset = tab.state.read(cx).cursor();
        let dependencies = self
            .tabs
            .iter()
            .map(|t| (t.buffer.revision(), t.state.read(cx).text().clone()))
            .collect();
        #[cfg(unix)]
        let (session, scope) = self.kotlin_session();
        #[cfg(unix)]
        let synced = self.builds.active_variant().is_some();
        #[cfg(unix)]
        let compiler_definition = query == Query::Definition
            && path.extension().is_some_and(|e| e == "kt")
            && self.builds.active_variant().is_some();
        let live: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| {
                language(t.buffer.path()) == "kotlin"
                    || t.buffer.path().extension().is_some_and(|e| e == "java")
            })
            .map(|t| (t.buffer.path().to_owned(), t.state.read(cx).text().clone()))
            .collect();
        self.select(self.active, w, cx);
        let state = cx.new(|cx| CommandState::new(w, cx));
        #[cfg(unix)]
        let review = rename.then(|| rename::Review::new(w, cx));
        #[cfg(unix)]
        if review.is_none() {
            state.update(cx, |p, cx| p.focus(w, cx));
        }
        #[cfg(not(unix))]
        state.update(cx, |p, cx| p.focus(w, cx));
        let id = state.entity_id();
        let cancel = Arc::new(AtomicBool::new(false));
        self.palette = Some(Palette {
            state,
            entries: vec![],
            kotlin: Some(Lookup {
                query,
                cancel: cancel.clone(),
                revision,
                source,
                results: None,
                semantic: false,
                dependencies,
                #[cfg(unix)]
                rename: review,
            }),
        });
        let project = self.project.clone();
        #[cfg(unix)]
        let roots = self
            .builds
            .active_variant()
            .filter(|_| path.extension().is_some_and(|e| e == "kt"))
            .map(|v| v.roots.clone())
            .unwrap_or_default();
        #[cfg(not(unix))]
        let roots = Vec::new();
        let start = Instant::now();
        let task = cx.background_executor().spawn(async move {
            #[cfg(unix)]
            if query == Query::Usages && path.extension().is_some_and(|e| e == "kt") {
                let references = (|| {
                    if !synced && project.discover_gradle()?.is_some() {
                        return Err(io::Error::other(
                            "Sync Gradle before running Kotlin refactoring",
                        ));
                    }
                    session
                        .lock()
                        .map_err(|_| io::Error::other("Kotlin worker unavailable"))?
                        .references(&project, &path, offset, &live, &scope, &cancel)
                })();
                if rename {
                    return references.map(Output::Rename);
                }
                if let Ok(report) = references
                    && !report.subject.is_empty()
                {
                    return Ok(Output::Hits(report.into_results(), true));
                }
            }
            #[cfg(unix)]
            if query == Query::Completion && path.extension().is_some_and(|e| e == "kt") {
                let result = session.lock().ok().and_then(|mut session| {
                    session
                        .complete(&project, &path, offset, &live, &scope, &cancel)
                        .ok()
                        .flatten()
                });
                if let Some(result) = result {
                    return Ok(Output::Hits(result, true));
                }
            }
            #[cfg(unix)]
            if compiler_definition {
                let definition = session.lock().ok().and_then(|mut session| {
                    session
                        .inspect(&project, &path, offset, &live, &scope, &cancel)
                        .ok()
                        .and_then(|analysis| analysis.definition)
                });
                if let Some(hit) = definition {
                    return Ok(Output::Hits(
                        Results {
                            subject: hit.text.clone(),
                            hits: vec![hit],
                            ..Results::default()
                        },
                        true,
                    ));
                }
            }
            project
                .kotlin_query_in(&path, offset, &live, query, &cancel, &roots)
                .map(|r| Output::Hits(r, false))
        });
        cx.spawn_in(w, async move |me, cx| {
            let result = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                let Some(lookup) = s
                    .palette
                    .as_mut()
                    .filter(|p| p.state.entity_id() == id)
                    .and_then(|p| p.kotlin.as_mut())
                else {
                    return;
                };
                let (results, semantic) = match result {
                    Ok(Output::Hits(results, semantic)) => (results, semantic),
                    #[cfg(unix)]
                    Ok(Output::Rename(report)) => {
                        let Some(tab) = s.tabs.get(s.active) else {
                            return;
                        };
                        if !lookup.current(tab, cx) || !lookup.dependencies_current(&s.tabs, cx) {
                            s.select(s.active, w, cx);
                            s.status = "Kotlin source changed · request rename again".into();
                            return;
                        }
                        if let Some(review) = &mut lookup.rename {
                            review.load(report, tab.buffer.path(), w, cx);
                        }
                        cx.notify();
                        return;
                    }
                    Err(error) => {
                        #[cfg(unix)]
                        if let Some(review) = &mut lookup.rename {
                            review.message = error.to_string();
                            cx.notify();
                            return;
                        }
                        s.select(s.active, w, cx);
                        s.status = error.to_string();
                        return;
                    }
                };
                let Some(tab) = s.tabs.get(s.active) else {
                    return;
                };
                if !lookup.current(tab, cx)
                    || (semantic && !lookup.dependencies_current(&s.tabs, cx))
                {
                    s.select(s.active, w, cx);
                    s.status = "Kotlin source changed · run the lookup again".into();
                    return;
                }
                if s.profile {
                    eprintln!(
                        "vulpin: kotlin query={query:?} hits={} us={}",
                        results.hits.len(),
                        start.elapsed().as_micros()
                    );
                }
                if query == Query::Diagnostics {
                    tab.state.update(cx, |editor, cx| {
                        let text = editor.text().clone();
                        if let Some(set) = editor.diagnostics_mut() {
                            set.reset(&text);
                            for hit in &results.hits {
                                let start = text.offset_to_position(hit.range.start);
                                let end = text.offset_to_position(hit.range.end);
                                set.push(
                                    Diagnostic::new(start..end, hit.detail.clone())
                                        .with_severity(DiagnosticSeverity::Error)
                                        .with_source("Kotlin syntax"),
                                );
                            }
                            cx.notify();
                        }
                    });
                }
                let jump =
                    query == Query::Definition && results.hits.len() == 1 && !results.truncated;
                lookup.results = Some(results);
                lookup.semantic = semantic;
                if jump {
                    s.use_kotlin(0, w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify()
    }

    fn use_kotlin(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(lookup) = self.palette.as_ref().and_then(|p| p.kotlin.as_ref()) else {
            return;
        };
        let Some(results) = &lookup.results else {
            return;
        };
        let Some(hit) = results.hits.get(index).cloned() else {
            return;
        };
        if !lookup.current(&self.tabs[self.active], cx)
            || (lookup.semantic && !lookup.dependencies_current(&self.tabs, cx))
        {
            self.select(self.active, w, cx);
            self.status = "Kotlin source changed · run the lookup again".into();
            return;
        }
        if lookup.query != Query::Completion {
            self.select(self.active, w, cx);
            self.open_at(hit.path, Some((hit.range, hit.text)), w, cx);
            return;
        }
        let range = results.replace.clone();
        let tab = &mut self.tabs[self.active];
        let state = &tab.state;
        let applied = tab.buffer.apply_edit(lookup.revision, || {
            state.update(cx, |editor, cx| {
                if editor.marked_text_range(w, cx).is_some() {
                    return Err(io::Error::other("Finish composing text before completing"));
                }
                editor.set_selected_range(range.clone(), cx);
                if editor.selected_range() != range {
                    return Err(io::Error::other(
                        "Selection changed · request completion again",
                    ));
                }
                editor.replace(hit.text, w, cx);
                Ok(())
            })
        });
        self.select(self.active, w, cx);
        #[cfg(unix)]
        if applied.is_ok() {
            self.invalidate_analysis(cx);
            self.preview_changed();
            self.schedule_kotlin(cx);
        }
        if let Err(error) = applied {
            self.status = error.to_string();
        }
    }
}

impl Lookup {
    fn current(&self, tab: &Tab, cx: &App) -> bool {
        tab.buffer.revision() == self.revision && tab.state.read(cx).text() == &self.source
    }
    fn dependencies_current(&self, tabs: &[Tab], cx: &App) -> bool {
        tabs.len() == self.dependencies.len()
            && tabs
                .iter()
                .zip(&self.dependencies)
                .all(|(tab, (revision, text))| {
                    tab.buffer.revision() == *revision && tab.state.read(cx).text() == text
                })
    }

    pub(super) fn render(&self, state: &Entity<CommandState>, cx: &Context<Studio>) -> Div {
        let id = state.entity_id();
        #[cfg(unix)]
        if let Some(rename) = &self.rename {
            return rename.render(id, cx);
        }
        let confirm = cx.listener(move |s, index: &IndexPath, w, cx| {
            if s.palette
                .as_ref()
                .is_some_and(|p| p.state.entity_id() == id)
            {
                s.use_kotlin(index.row, w, cx);
            }
        });
        let title = match self.query {
            Query::Definition => "Definitions",
            Query::Usages if self.semantic => "K2 usages",
            Query::Usages if self.results.is_some() => "Text matches",
            Query::Usages => "Find Usages",
            Query::Completion if self.semantic => "K2 member completion",
            Query::Completion => "Complete identifier",
            Query::Symbols => "Project symbols",
            Query::Diagnostics => "Syntax diagnostics",
        };
        let mut caption = format!("Kotlin   /   {title}");
        let mut empty = "Reading Kotlin sources…";
        let mut items = vec![];
        if let Some(r) = &self.results {
            if !r.subject.is_empty() {
                caption.push_str(&format!(
                    "   ·   {}",
                    r.subject.chars().take(48).collect::<String>()
                ));
            }
            caption.push_str(&format!(
                "   ·   {}{}",
                r.hits.len(),
                if r.truncated { "+" } else { "" }
            ));
            if r.skipped > 0 {
                caption.push_str(&format!("   ·   {} skipped", r.skipped));
            }
            empty = if self.query == Query::Diagnostics && r.hits.is_empty() {
                "No syntax errors found"
            } else {
                "No matches"
            };
            for hit in &r.hits {
                let path = format!("{}:{}", hit.path.display(), hit.line);
                let label = match self.query {
                    Query::Usages | Query::Diagnostics => hit.preview.clone(),
                    Query::Completion if self.semantic => hit.preview.clone(),
                    _ => hit.text.clone(),
                };
                let kind = hit.detail.clone();
                items.push(
                    CommandItem::new()
                        .label(label.clone())
                        .keywords([path.clone(), kind.clone()])
                        .child(move |_, _| {
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .text_color(ui_color(BLUE))
                                        .max_w(px(220.))
                                        .truncate()
                                        .child(kind.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .font_family(panels::MONO)
                                        .child(label.clone()),
                                )
                                .child(
                                    div()
                                        .max_w(relative(0.52))
                                        .truncate()
                                        .text_color(ui_color(DIM))
                                        .child(path.clone()),
                                )
                        }),
                );
            }
        }
        div()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .capture_action(cx.listener(|s, _: &base::actions::Cancel, w, cx| {
                cx.stop_propagation();
                s.select(s.active, w, cx);
            }))
            .child(
                Command::new(state)
                    .placeholder("Filter Kotlin results")
                    .aria_label("Kotlin results")
                    .max_h(px(198.))
                    .bordered(false)
                    .items(items)
                    .on_confirm(move |index, w, cx| confirm(&index, w, cx))
                    .empty(move |_, _, _| {
                        div().px_3().py_2().text_color(ui_color(DIM)).child(empty)
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_3()
                    .text_size(px(12.))
                    .text_color(ui_color(DIM))
                    .child(div().flex_1().truncate().child(caption))
                    .child(if self.query == Query::Completion {
                        "Return  Insert"
                    } else {
                        "Return  Open"
                    })
                    .child(
                        action("Esc")
                            .on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                    ),
            )
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Project, Query, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;

    #[gpui_kit::test]
    fn completion_is_undoable_and_rechecks_live_source(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let source = "fun main() { trailL() }\n";
        let path = dir.path().join("Main.kt");
        std::fs::write(&path, source).unwrap();
        std::fs::write(dir.path().join("Other.kt"), "fun trailLabel() = 1\n").unwrap();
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
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| s.open("Main.kt".into(), w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        let offset = source.find("trailL").unwrap() + 6;
        for stale in [false, true] {
            cx.update_window(h.into(), |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.tabs[0]
                        .state
                        .update(cx, |e, cx| e.set_selected_range(offset..offset, cx));
                    s.kotlin(Query::Completion, w, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(h.into(), |_, w, cx| {
                if stale {
                    let editor = v.read(cx).tabs[0].state.clone();
                    editor.update(cx, |e, cx| e.replace("x", w, cx));
                    v.update(cx, |s, cx| s.use_kotlin(0, w, cx));
                } else {
                    w.press("enter", cx);
                }
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(h.into(), |_, w, cx| {
                let editor = v.read(cx).tabs[0].state.clone();
                if stale {
                    assert!(v.read(cx).status.contains("changed"));
                    assert_eq!(editor.read(cx).value(), "fun main() { trailLx() }\n");
                } else {
                    assert_eq!(editor.read(cx).value(), "fun main() { trailLabel() }\n");
                    assert!(v.read(cx).tabs[0].buffer.dirty());
                    w.press(
                        if cfg!(target_os = "macos") {
                            "cmd-z"
                        } else {
                            "ctrl-z"
                        },
                        cx,
                    );
                    assert_eq!(editor.read(cx).value(), source);
                }
            })
            .unwrap();
        }
        assert_eq!(std::fs::read_to_string(path).unwrap(), source);
    }
}
