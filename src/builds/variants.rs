//! Gradle evaluation is explicit. Only publish a complete, successful sync.
use super::*;
use strand::sync::Variant;

impl Studio {
    pub(crate) fn show_build_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Project, w, cx);
    }

    pub(crate) fn show_kotlin_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Kotlin, w, cx);
    }

    pub(super) fn open_page(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        self.tools_open = false;
        if !self.builds.visible {
            self.toggle_build(w, cx);
        }
        self.builds.page = page;
        if page == Page::Devices && self.devices.status.is_empty() {
            self.refresh_devices(cx);
        }
        cx.notify();
    }

    pub(crate) fn sync_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let current = self.builds.active_variant().map(|v| v.task.clone());
        self.sync_variant(current, w, cx);
    }

    fn sync_variant(&mut self, task: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Variants, w, cx);
        self.run_job(
            Job::Sync {
                selected: task,
                inspect: false,
            },
            w,
            cx,
        )
    }

    pub(crate) fn config_changed(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(i) else { return };
        let path = tab.buffer.path();
        if !matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("gradle" | "kts" | "properties" | "toml")
        ) {
            return;
        }
        if self.builds.syncing {
            self.cancel_build(cx);
        }
        if self.builds.synced {
            self.builds.synced = false;
            self.builds.variants.clear();
            self.builds.active = None;
            self.builds.model = None;
            self.builds.note = "Build configuration changed · save and sync again".into();
            self.status = self.builds.note.clone();
            cx.notify();
        }
    }
}

impl Builds {
    pub(crate) fn active_variant(&self) -> Option<&Variant> {
        self.active.and_then(|index| self.variants.get(index))
    }

    pub(super) fn use_model(&mut self, model: SyncModel, w: &mut Window, cx: &mut Context<Studio>) {
        self.synced = true;
        self.page = Page::Variants;
        self.active = model.active;
        self.variants = model.variants;
        self.note = format!(
            "{}  ·  Synced  ·  {} projects  ·  First 16 tasks per project",
            model.project.name,
            model.project.modules.len()
        );
        self.model = Some(model.project);
        if let (Some(input), Some(variant)) = (&self.input, self.active_variant()) {
            input.update(cx, |e, cx| e.set_value(variant.task.clone(), w, cx));
        }
    }

    pub(super) fn variant_label(&self) -> String {
        if self.syncing {
            return "Syncing Gradle…".into();
        }
        self.active_variant().map_or_else(
            || "Sync to load build variants and compiler inputs".into(),
            |v| {
                format!(
                    "Active   {}   ·   {} source roots   ·   {} classpath entries",
                    v.task,
                    v.roots.len(),
                    v.classpath.len()
                )
            },
        )
    }

    pub(super) fn variants(&self, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let mut list = div().id("variant-list").size_full().overflow_y_scroll();
        if self.variants.is_empty() {
            return list.child(div().px_3().py_2().child("Sync Gradle evaluates build scripts and may download dependencies."))
            .child(div().px_3().text_color(ui_color(DIM)).child("Select a compilation to scope Kotlin navigation, compiler inspection and Android deployment."));
        }
        if let Some(model) = &self.model {
            for warning in &model.warnings {
                list = list.child(
                    div()
                        .px_3()
                        .text_color(ui_color(FAILURE))
                        .child(warning.clone()),
                );
            }
        }
        let mut indices: Vec<_> = (0..self.variants.len()).collect();
        indices.sort_by_key(|i| Some(*i) != self.active);
        for i in indices {
            let v = &self.variants[i];
            let task = v.task.clone();
            let active = self.active == Some(i);
            let mut row = div()
                .flex()
                .items_center()
                .h(px(32.))
                .gap_3()
                .px_3()
                .child(
                    div()
                        .w(px(104.))
                        .truncate()
                        .text_color(ui_color(DIM))
                        .child(v.module.clone()),
                )
                .child(
                    div()
                        .w(px(170.))
                        .truncate()
                        .text_color(ui_color(if active { SUCCESS } else { INK }))
                        .child(v.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(ui_color(DIM))
                        .child(v.application_id.clone().unwrap_or_else(|| v.task.clone())),
                );
            if !self.busy() {
                if active {
                    row = row.child(action("Build variant").on_click(
                        cx.listener(move |s, _, w, cx| s.run_job(Job::Task(task.clone()), w, cx)),
                    ));
                    if v.application_id.is_some() {
                        row = row.child(
                            action("Devices →")
                                .text_color(ui_color(BLUE))
                                .on_click(cx.listener(|s, _, w, cx| s.show_devices(w, cx))),
                        );
                    }
                } else {
                    row = row.child(
                        div()
                            .id(("switch-variant", i))
                            .cursor_pointer()
                            .px_2()
                            .py_1()
                            .text_color(ui_color(BLUE))
                            .hover(|d| d.bg(ui_color(EDGE)))
                            .child("Select & sync")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.sync_variant(Some(task.clone()), w, cx)
                            })),
                    );
                }
            }
            let mut block = div()
                .border_b_1()
                .border_color(ui_color(EDGE))
                .when(active, |d| d.bg(ui_color(0x252f3b)))
                .child(row);
            if active {
                let paths = |common: bool| {
                    let mut paths = v
                        .roots
                        .iter()
                        .filter(|p| v.common_roots.contains(p) == common);
                    let mut shown: Vec<_> = paths
                        .by_ref()
                        .take(8)
                        .map(|p| p.display().to_string())
                        .collect();
                    let extra = paths.count();
                    if extra > 0 {
                        shown.push(format!("+{extra} more"));
                    }
                    shown.join("   ·   ")
                };
                for (label, common) in [("Sources", false), ("Common", true)] {
                    let paths = paths(common);
                    if !paths.is_empty() {
                        block = block.child(
                            div()
                                .flex()
                                .gap_2()
                                .px_3()
                                .pb_2()
                                .text_size(px(12.))
                                .child(div().w(px(78.)).text_color(ui_color(BLUE)).child(label))
                                .child(div().min_w_0().text_color(ui_color(DIM)).child(paths)),
                        );
                    }
                }
            }
            list = list.child(block);
        }
        list
    }
}
