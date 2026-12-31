//! Review compiler-resolved edits before applying one undoable buffer change.
use super::*;
use gpui_kit::component::input::{Input, InputState};
use strand::compiler::ReferenceReport;

pub(super) struct Review {
    input: Entity<InputState>,
    report: Option<ReferenceReport>,
    pub(super) message: String,
    checking: bool,
}

impl Studio {
    pub(crate) fn rename_kotlin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.start_kotlin_lookup(Query::Usages, true, w, cx);
    }

    fn apply_kotlin_rename(&mut self, id: EntityId, w: &mut Window, cx: &mut Context<Self>) {
        let Some(lookup) = self
            .palette
            .as_ref()
            .filter(|p| p.state.entity_id() == id)
            .and_then(|p| p.kotlin.as_ref())
        else {
            return;
        };
        let Some(review) = lookup.rename.as_ref().filter(|r| !r.checking) else {
            return;
        };
        let Some(report) = review.report.clone() else {
            return;
        };
        let tab = &self.tabs[self.active];
        if !lookup.current(tab, cx)
            || !lookup.dependencies_current(&self.tabs, cx)
            || tab.buffer.saving()
        {
            self.select(self.active, w, cx);
            self.status = "Kotlin inputs changed · request rename again".into();
            return;
        }

        let name = review.input.read(cx).text().to_string();
        let source = lookup.source.clone();
        let path = tab.buffer.path().to_path_buf();
        let cancel = lookup.cancel.clone();
        let live: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                (
                    t.buffer.path().to_path_buf(),
                    t.state.read(cx).text().clone(),
                )
            })
            .collect();
        let project = self.project.clone();
        let (session, scope) = self.kotlin_session();
        let start = Instant::now();
        let profile = self.profile;
        let review = self
            .palette
            .as_mut()
            .unwrap()
            .kotlin
            .as_mut()
            .unwrap()
            .rename
            .as_mut()
            .unwrap();
        review.checking = true;
        review.message = "Verifying the new name with K2…".into();
        let task = cx.background_executor().spawn(async move {
            let plan = report.rename(&path, &source.to_string(), &name)?;
            session
                .lock()
                .map_err(|_| io::Error::other("Kotlin worker unavailable"))?
                .verify_rename(&project, &plan, &live, &scope, &cancel)?;
            if profile {
                eprintln!(
                    "vulpin: kotlin rename checked us={}",
                    start.elapsed().as_micros()
                );
            }
            Ok::<_, io::Error>(plan)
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
                let Some(tab) = s.tabs.get(s.active) else {
                    return;
                };
                let valid = lookup.current(tab, cx)
                    && lookup.dependencies_current(&s.tabs, cx)
                    && !tab.buffer.saving();
                let review = lookup.rename.as_mut().unwrap();
                review.checking = false;
                if !valid {
                    review.report = None;
                    review.message = "Kotlin inputs changed · request rename again".into();
                    cx.notify();
                    return;
                }
                let plan = match result {
                    Ok(plan) if review.input.read(cx).text() == plan.name.as_str() => plan,
                    Ok(_) => {
                        review.message = "Name changed during verification · apply again".into();
                        cx.notify();
                        return;
                    }
                    Err(e) => {
                        review.message = e.to_string();
                        cx.notify();
                        return;
                    }
                };
                let tab = &mut s.tabs[s.active];
                let (range, replacement) = plan.edit();
                let applied = tab.buffer.apply_edit(lookup.revision, || {
                    tab.state.update(cx, |editor, cx| {
                        if editor.marked_text_range(w, cx).is_some() {
                            return Err(io::Error::other("Finish composing text before renaming"));
                        }
                        editor.set_selected_range(range.clone(), cx);
                        if editor.selected_range() != range {
                            return Err(io::Error::other(
                                "Selection changed · request rename again",
                            ));
                        }
                        editor.replace(replacement.to_owned(), w, cx);
                        editor.set_selected_range(plan.definition.clone(), cx);
                        Ok(())
                    })
                });
                match applied {
                    Ok(()) => {
                        s.select(s.active, w, cx);
                        s.invalidate_analysis(cx);
                        s.preview_changed();
                        s.schedule_kotlin(cx);
                        s.status =
                            format!("Renamed to {} · Save to write · Undo with ⌘Z", plan.name);
                    }
                    Err(e) => review.message = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Review {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("New function name"));
        Self {
            input,
            report: None,
            message: "Resolving the function and its usages with K2…".into(),
            checking: false,
        }
    }

    pub(super) fn load(
        &mut self,
        report: ReferenceReport,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        if report.can_rename(path) {
            self.message = format!(
                "{} · {} references · Apply to the buffer, then save",
                report.subject,
                report.hits.len()
            );
            self.report = Some(report);
            self.input.update(cx, |input, cx| input.focus(w, cx));
        } else {
            self.message =
                "Choose a local or file-private Kotlin function in an error-free compilation"
                    .into();
        }
    }

    pub(super) fn render(&self, id: EntityId, cx: &Context<Studio>) -> Div {
        div()
            .bg(ui_color(PANEL))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .capture_action(cx.listener(|s, _: &base::actions::Cancel, w, cx| {
                cx.stop_propagation();
                s.select(s.active, w, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .text_color(ui_color(BLUE))
                            .child("Rename Kotlin function"),
                    )
                    .when(self.report.is_some(), |row| {
                        row.child(div().w(px(220.)).child(Input::new(&self.input)))
                            .when(!self.checking, |row| {
                                row.child(action("Apply rename").on_click(
                                    cx.listener(move |s, _, w, cx| {
                                        s.apply_kotlin_rename(id, w, cx)
                                    }),
                                ))
                            })
                    })
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(ui_color(DIM))
                            .child(self.message.clone()),
                    )
                    .child(
                        action("Cancel")
                            .on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                    ),
            )
            .when_some(self.report.as_ref(), |view, report| {
                view.child(
                    div()
                        .id("rename-edits")
                        .max_h(px(170.))
                        .overflow_y_scroll()
                        .px_3()
                        .children(report.definition.iter().chain(&report.hits).map(|hit| {
                            div()
                                .flex()
                                .gap_3()
                                .py_1()
                                .child(
                                    div()
                                        .w(px(42.))
                                        .text_color(ui_color(BLUE))
                                        .child(hit.line.to_string()),
                                )
                                .child(
                                    div()
                                        .font_family(panels::MONO)
                                        .truncate()
                                        .child(hit.preview.clone()),
                                )
                        })),
                )
            })
    }
}
