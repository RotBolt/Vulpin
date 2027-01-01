use super::*;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle};
use std::{ops::Range, sync::Arc, time::Duration};
use vulpin::navigation::{Hit, Results};

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Mode {
    Files,
    Text,
    Tabs,
}

pub(super) struct Picker {
    pub mode: Mode,
    input: Entity<InputState>,
    _subscription: Subscription,
    request: Arc<()>,
    results: Option<Results>,
    filter: String,
    selected: usize,
    scroll: UniformListScrollHandle,
}

const PAGE: usize = 7;
const ROW_HEIGHT: Pixels = px(26.);

impl Studio {
    pub(super) fn show_picker(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.crumbs = None;
        self.open_request += 1;
        self.confirm = false;
        let input = cx.new(|cx| {
            InputState::new(w, cx).placeholder(match mode {
                Mode::Files => "File name or path",
                Mode::Tabs => "Filter open tabs by path",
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
            filter: String::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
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
        p.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        p.results = None;
        cx.notify();
        if mode == Mode::Tabs {
            p.results = Some(tabs::matches(&self.tabs, self.active, &query));
            p.filter = query;
            return;
        }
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
                Mode::Tabs => unreachable!("Tabs are already in memory"),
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
        // Return can arrive before GPUI delivers the last text-change event.
        if p.mode == Mode::Tabs && p.input.read(cx).text() != p.filter.as_str() {
            p.filter = p.input.read(cx).text().to_string();
            p.results = Some(tabs::matches(&self.tabs, self.active, &p.filter));
            p.selected = 0;
            p.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
            cx.notify();
        }
        let count = p.results.as_ref().map_or(0, |r| r.hits.len());
        match key.key.as_str() {
            "escape" => self.select(self.active, w, cx),
            "up" | "down" if count > 0 => {
                let step = if key.key == "up" { count - 1 } else { 1 };
                p.selected = (p.selected + step) % count;
                p.scroll.scroll_to_item(p.selected, ScrollStrategy::Nearest);
                cx.notify();
            }
            "pageup" | "pagedown" if count > 0 => {
                // Keep the highlight on the same row when moving a full page.
                let top = (-p.scroll.offset().y / ROW_HEIGHT) as usize;
                let row = p.selected.saturating_sub(top).min(PAGE - 1);
                p.selected = if key.key == "pageup" {
                    p.selected.saturating_sub(PAGE)
                } else {
                    (p.selected + PAGE).min(count - 1)
                };
                p.scroll
                    .scroll_to_item_strict_with_offset(p.selected, ScrollStrategy::Top, row);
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
    fn row(&self, i: usize, hit: &Hit, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let mut path = hit.path.display().to_string();
        if hit.line > 0 {
            path.push_str(&format!(":{}", hit.line));
        }
        let query = Arc::downgrade(&self.request);
        div()
            .id(("hit", i))
            .test_support()
            .cursor_pointer()
            .h(ROW_HEIGHT)
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .when(i == self.selected, |d| d.bg(ui_color(0x324561)))
            .when(i != self.selected, |d| d.hover(|d| d.bg(ui_color(EDGE))))
            .child(div().truncate().child(path))
            .child(
                div()
                    .text_color(ui_color(DIM))
                    .truncate()
                    .child(hit.preview.clone()),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                if query.strong_count() > 0 {
                    s.choose_hit(i, w, cx);
                }
            }))
    }

    pub(super) fn render(&self, cx: &Context<Studio>) -> impl IntoElement + use<> {
        let label = match self.mode {
            Mode::Files => "Go to File",
            Mode::Tabs => "Open Tabs",
            Mode::Text => "Find in Files",
        };
        let mut panel = div()
            .bg(ui_color(PANEL))
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(ui_color(EDGE))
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
            if r.hits.len() > PAGE {
                hint = format!("{} / {hint}", self.selected + 1);
            }
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(label)
                .child(div().flex_1().min_w_0().child(Input::new(&self.input)))
                .child(div().text_color(ui_color(DIM)).child(hint))
                .child(
                    action("Esc").on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                ),
        );
        if let Some(r) = &self.results
            && !r.hits.is_empty()
        {
            let count = r.hits.len();
            let list = uniform_list(
                "picker-results",
                count,
                cx.processor(|s, range: Range<usize>, _, cx| {
                    let Some(p) = &s.picker else { return vec![] };
                    let Some(r) = &p.results else { return vec![] };
                    range
                        .filter_map(|i| r.hits.get(i).map(|hit| p.row(i, hit, cx)))
                        .collect()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full();
            panel = panel.child(
                div()
                    .relative()
                    .overflow_hidden()
                    .h(ROW_HEIGHT * count.min(PAGE))
                    .child(list)
                    .when(count > PAGE, |d| {
                        d.child(Scrollbar::vertical(&self.scroll).viewport_from_layout())
                    }),
            );
        }
        panel
    }
}
#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{
        AppContext, Context, Duration, PAGE, Path, Project, Studio, TestAppContext, base, px, size,
    };
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{ScrollDelta, point};
    use std::fs;

    #[gpui_kit::test]
    fn scroll_page_wrap_and_reset_results(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("vulpin-pages-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for i in 0..110 {
            fs::write(root.join(format!("Item{i:03}.kt")), "class Item").unwrap();
        }
        let project = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let studio = cx.new(|cx| Studio::new(project, w, cx));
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
        cx.update_window(h.into(), |_, w, cx| w.press(&format!("{cmd}-p"), cx))
            .unwrap();
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let results = v
                .read(cx)
                .picker
                .as_ref()
                .unwrap()
                .results
                .as_ref()
                .unwrap();
            assert_eq!(results.hits.len(), 100);
            assert!(results.truncated);
            for (key, selected) in [
                ("pagedown", PAGE),
                ("down", PAGE + 1),
                ("pageup", 1),
                ("pageup", 0),
                ("up", 99),
                ("pagedown", 99),
                ("down", 0),
                ("up", 99),
            ] {
                w.press(key, cx);
                assert_eq!(
                    v.read(cx).picker.as_ref().unwrap().selected,
                    selected,
                    "{key}"
                );
                w.find(("hit", selected));
            }
            w.input("Item0", cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(v.read(cx).picker.as_ref().unwrap().selected, 0);
            w.find(("hit", 0usize));
            assert!(w.try_find(("hit", 99usize)).is_none());
            w.scroll(
                ("hit", 3usize),
                ScrollDelta::Pixels(point(px(0.), px(-260.))),
                cx,
            );
            assert!(w.try_find(("hit", 0usize)).is_none());
            w.click(("hit", 12usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let studio = v.read(cx);
            assert!(studio.picker.is_none());
            assert_eq!(studio.tabs[0].buffer.path(), Path::new("Item012.kt"));
            w.press(&format!("{cmd}-shift-f"), cx);
            w.input("class", cx);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_millis(120));
        cx.run_until_parked();
        let expected = cx
            .update_window(h.into(), |_, w, cx| {
                w.press("pagedown", cx);
                let p = v.read(cx).picker.as_ref().unwrap();
                let path = p.results.as_ref().unwrap().hits[PAGE].path.clone();
                w.press("enter", cx);
                path
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let studio = v.read(cx);
            let tab = &studio.tabs[studio.active];
            assert_eq!(tab.buffer.path(), expected);
            assert_eq!(tab.state.read(cx).selected_value(), "class");
        });
        fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn navigate_find_unsaved_and_replace(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("vulpin-picker-{}", std::process::id()));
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
