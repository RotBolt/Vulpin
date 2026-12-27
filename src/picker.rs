use super::*;
use gpui_kit::component::input::{Input, InputState};
use std::{ops::Range, sync::Arc, time::Duration};
use strand::navigation::Results;

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Mode {
    Files,
    Text,
}

pub(super) struct Picker {
    pub mode: Mode,
    input: Entity<InputState>,
    _subscription: Subscription,
    request: Arc<()>,
    results: Option<Results>,
    selected: usize,
}

const PAGE: usize = 7;

impl Studio {
    pub(super) fn show_picker(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        self.open_request += 1;
        self.confirm = false;
        let input = cx.new(|cx| {
            InputState::new(w, cx).placeholder(match mode {
                Mode::Files => "File name or path",
                Mode::Text => "Search project · exact text, case sensitive",
            })
        });
        let subscription = cx.subscribe(&input, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.query(cx);
            }
        });
        input.update(cx, |input, cx| input.focus(w, cx));
        self.picker = Some(Picker {
            mode,
            input,
            _subscription: subscription,
            request: Arc::new(()),
            results: None,
            selected: 0,
        });
        self.query(cx);
    }

    pub(super) fn query(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picker else { return };
        p.request = Arc::new(());
        let id = Arc::downgrade(&p.request);
        let mode = p.mode;
        let query = p.input.read(cx).text().to_string();
        p.selected = 0;
        p.results = None;
        cx.notify();
        if mode == Mode::Text && query.is_empty() {
            p.results = Some(Results::default());
            return;
        }
        // Rope clones share storage. Materialize only on a worker after debounce.
        let mut snapshots = HashMap::new();
        if mode == Mode::Text {
            for t in &self.tabs {
                snapshots.insert(t.buffer.path().to_owned(), t.state.read(cx).text().clone());
            }
        }
        let project = self.project.clone();
        let worker_id = id.clone();
        let timer = cx.background_executor().timer(Duration::from_millis(90));
        let task = cx.background_executor().spawn(async move {
            timer.await;
            let cancelled = || worker_id.strong_count() == 0;
            if cancelled() {
                return None;
            }
            match mode {
                Mode::Files => project.find_files(&query, 100, cancelled),
                Mode::Text => project.search_text(&query, &snapshots, 100, cancelled),
            }
        });
        cx.spawn(async move |me, cx| {
            if let Some(results) = task.await {
                let _ = me.update(cx, |s, cx| {
                    if let Some(p) = &mut s.picker
                        && id.ptr_eq(&Arc::downgrade(&p.request))
                    {
                        p.results = Some(results);
                        cx.notify()
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn picker_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(p) = &mut self.picker else {
            return false;
        };
        if !p.input.read(cx).focus_handle(cx).is_focused(w) && key.key != "escape" {
            return false;
        }
        let count = p.results.as_ref().map_or(0, |r| r.hits.len());
        match key.key.as_str() {
            "escape" => self.select(self.active, w, cx),
            "up" | "down" if count > 0 => {
                let step = if key.key == "up" { count - 1 } else { 1 };
                p.selected = (p.selected + step) % count;
                cx.notify();
            }
            "enter" => {
                let index = p.selected;
                self.choose_hit(index, w, cx);
            }
            _ => return false,
        }
        true
    }

    fn choose_hit(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.picker else { return };
        let Some(hit) = p.results.as_ref().and_then(|r| r.hits.get(index)) else {
            return;
        };
        let path = hit.path.clone();
        let target = (p.mode == Mode::Text)
            .then(|| (hit.range.clone(), p.input.read(cx).text().to_string()));
        self.select(self.active, w, cx);
        self.open_at(path, target, w, cx);
    }

    pub(super) fn reveal(
        &mut self,
        target: Option<(Range<usize>, String)>,
        cx: &mut Context<Self>,
    ) {
        if let Some((range, query)) = target {
            let state = &self.tabs[self.active].state;
            if state.read(cx).value().as_ref().get(range.clone()) == Some(query.as_str()) {
                state.update(cx, |e, cx| e.set_selected_range(range, cx));
            } else {
                self.status = "Search result changed · search again".into();
            }
            cx.notify();
        }
    }
}

impl Picker {
    pub(super) fn render(&self, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let label = match self.mode {
            Mode::Files => "Go to File",
            Mode::Text => "Find in Files",
        };
        let mut panel = div()
            .bg(rgb(PANEL))
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(EDGE))
            .flex_shrink_0();
        let mut hint = String::from("Searching…");
        if let Some(r) = &self.results {
            hint = format!(
                "{}{} {}",
                r.hits.len(),
                if r.truncated { "+" } else { "" },
                if r.hits.len() == 1 && !r.truncated {
                    "result"
                } else {
                    "results"
                }
            );
            if r.skipped > 0 {
                hint.push_str(&format!(" · {} skipped", r.skipped));
            }
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(label)
                .child(div().flex_1().min_w_0().child(Input::new(&self.input)))
                .child(div().text_color(rgb(DIM)).child(hint))
                .child(
                    action("Esc").on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                ),
        );
        if let Some(r) = &self.results {
            for (i, hit) in r
                .hits
                .iter()
                .enumerate()
                .skip(self.selected / PAGE * PAGE)
                .take(PAGE)
            {
                let mut path = hit.path.display().to_string();
                if hit.line > 0 {
                    path.push_str(&format!(":{}", hit.line));
                }
                panel = panel.child(
                    div()
                        .id(("hit", i))
                        .test_support()
                        .cursor_pointer()
                        .h(px(26.))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .when(i == self.selected, |d| d.bg(rgb(0x324561)))
                        .hover(|d| d.bg(rgb(EDGE)))
                        .child(div().truncate().child(path))
                        .child(
                            div()
                                .text_color(rgb(DIM))
                                .truncate()
                                .child(hit.preview.clone()),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.choose_hit(i, w, cx))),
                );
            }
        }
        panel
    }
}
#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{
        AppContext, Context, Duration, Path, Project, Studio, TestAppContext, base, px, size,
    };
    use gpui_kit::test::TestWindowExt;
    use std::fs;

    #[gpui_kit::test]
    fn navigate_find_unsaved_and_replace(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("strand-picker-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/Main.kt"), "").unwrap();
        fs::write(root.join("Other.kt"), "other").unwrap();
        let project = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let studio = cx.new(|cx| Studio::new(project.clone(), w, cx));
                view = Some(studio.clone());
                base::Root::new(studio, w, cx)
            },
        );
        let v = view.unwrap();
        let cmd = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.press(&format!("{cmd}-shift-o"), cx);
            w.input("Ma", cx);
            w.input("in", cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(
                v.read(cx)
                    .picker
                    .as_ref()
                    .unwrap()
                    .results
                    .as_ref()
                    .unwrap()
                    .hits
                    .len(),
                1
            );
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(v.read(cx).tabs[0].buffer.path(), Path::new("src/Main.kt"));
            w.input("val answer = 42", cx);
            w.press(&format!("{cmd}-shift-f"), cx);
            w.input("answer", cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let s = v.read(cx);
            assert_eq!(s.tabs[0].state.read(cx).value(), "val answer = 42");
            let p = s.picker.as_ref().expect("project search open");
            assert_eq!(p.input.read(cx).value(), "answer");
            assert_eq!(p.results.as_ref().unwrap().hits.len(), 1);
            w.press("enter", cx);
            let state = v.read(cx).tabs[0].state.clone();
            assert_eq!(state.read(cx).selected_value(), "answer");
            assert!(v.read(cx).picker.is_none());
            w.press(&format!("{cmd}-r"), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let state = v.read(cx).tabs[0].state.clone();
            assert!(state.read(cx).search_session().replace_mode);
            w.press("tab", cx);
            w.input("result", cx);
            w.within("search-panel").click("replace-all", cx);
            assert_eq!(state.read(cx).value(), "val result = 42");
            assert!(v.read(cx).tabs[0].buffer.dirty());
        })
        .unwrap();
        assert_eq!(fs::read_to_string(root.join("src/Main.kt")).unwrap(), "");
        fs::remove_dir_all(root).unwrap();
    }
}
