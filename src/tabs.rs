//! Open buffers in last-used order. Only paths survive a tab close.
use super::*;
use vulpin::navigation::{Hit, Results};

pub(super) fn matches(tabs: &[Tab], active: usize, query: &str) -> Results {
    let query = query.trim().to_lowercase();
    let mut order: Vec<_> = tabs
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            t.buffer
                .path()
                .to_string_lossy()
                .to_lowercase()
                .contains(&query)
        })
        .collect();
    order.sort_by_key(|(i, t)| (*i == active, std::cmp::Reverse(t.visited)));
    let hits = order
        .into_iter()
        .map(|(i, t)| {
            let mut preview = if i == active { "Current" } else { "" }.to_string();
            if t.buffer.dirty() {
                preview.push_str("   ● Modified");
            }
            Hit {
                path: t.buffer.path().to_owned(),
                line: 0,
                range: 0..0,
                preview,
            }
        })
        .collect();
    Results {
        hits,
        ..Default::default()
    }
}

// Add only enough parent directories to disambiguate repeated file names.
fn labels(tabs: &[Tab]) -> Vec<String> {
    let mut counts = HashMap::new();
    for tab in tabs {
        let mut parts = tab.buffer.path().components();
        while !parts.as_path().as_os_str().is_empty() {
            *counts.entry(parts.as_path()).or_insert(0usize) += 1;
            parts.next();
        }
    }
    tabs.iter()
        .map(|t| {
            let mut parts = t.buffer.path().components();
            let mut suffix = parts.as_path();
            while parts.next().is_some() && counts.get(parts.as_path()) == Some(&1) {
                suffix = parts.as_path();
            }
            suffix.display().to_string()
        })
        .collect()
}

impl Studio {
    pub(super) fn last_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((i, _)) = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.active)
            .max_by_key(|(_, t)| t.visited)
        {
            self.select(i, w, cx);
        }
    }
    pub(super) fn reopen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        while let Some(path) = self.closed.pop() {
            if !self.tabs.iter().any(|t| t.buffer.path() == path) {
                self.open(path, w, cx);
                return;
            }
        }
        self.status = "No recently closed tabs".into();
        cx.notify();
    }

    pub(super) fn tab_strip(&self, cx: &Context<Self>) -> Div {
        let labels = labels(&self.tabs);
        let strip = div()
            .id("tabs")
            .flex_1()
            .min_w_0()
            .flex()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .children(
                self.tabs
                    .iter()
                    .zip(labels)
                    .enumerate()
                    .map(|(i, (t, label))| {
                        div()
                            .id(("tab", i))
                            .test_support()
                            .cursor_pointer()
                            .px_3()
                            .gap_2()
                            .h(px(38.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .when(self.active == i, |d| {
                                d.bg(ui_color(BG)).border_b_2().border_color(ui_color(BLUE))
                            })
                            .hover(|d| d.bg(ui_color(EDGE)))
                            .child(div().max_w(px(230.)).truncate().child(label))
                            .when(t.buffer.dirty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(ui_color(BLUE))
                                        .child("●"),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |s, _, w, cx| {
                                    s.close_at(i, false, w, cx);
                                }),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| s.select(i, w, cx)))
                    }),
            );
        div()
            .flex()
            .bg(ui_color(PANEL))
            .items_center()
            .h(px(38.))
            .flex_shrink_0()
            .child(strip)
            .child(
                action("Tabs ▾")
                    .on_click(cx.listener(|s, _, w, cx| s.show_picker(Mode::Tabs, w, cx))),
            )
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{
        AppContext, Context, Project, Studio, TestAppContext, base, labels, matches, px, size,
    };
    use gpui_kit::test::TestWindowExt;
    use std::{fs, path::Path};

    #[gpui_kit::test]
    fn narrow_split_cycles_preserve_unsaved_text_and_keyboard_focus(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let paths = [
            "sources/application/feature/trails/main/kotlin/ui/Preview.kt",
            "sources/application/feature/trails/test/kotlin/ui/Preview.kt",
        ];
        let source = "// A long Kotlin source line for the split editor fixture\n".repeat(4_000);
        for path in paths {
            let file = root.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, &source).unwrap();
        }
        let project = Project::open(root.path()).unwrap();
        cx.update(gpui_kit::init);
        let viewport = size(px(900.), px(680.));
        let mut view = None;
        let h = cx.open_window(viewport, |w, cx: &mut Context<base::Root>| {
            let v = cx.new(|cx| Studio::new(project, w, cx));
            view = Some(v.clone());
            base::Root::new(v, w, cx)
        });
        let v = view.unwrap();
        for path in paths {
            cx.update_window(h.into(), |_, w, cx| {
                v.update(cx, |s, cx| s.open(path.into(), w, cx));
            })
            .unwrap();
            cx.run_until_parked();
        }
        let mut inserted = String::new();
        for _ in 0..8 {
            cx.update_window(h.into(), |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.show_project = true;
                    s.changes.visible = true;
                    let sidebar = s.project_width(viewport);
                    assert!(s.tool_width(viewport, sidebar) > px(0.));
                    s.toggle_split(w, cx);
                    assert_eq!(s.tool_width(viewport, sidebar), px(0.));
                    let wide = size(px(1240.), viewport.height);
                    assert!(s.tool_width(wide, sidebar) > px(0.));
                    s.focus_other(w, cx);
                    assert_eq!(s.active, 0);
                });
                w.input("x", cx);
                inserted.push('x');
                v.update(cx, |s, cx| {
                    assert!(
                        s.tabs[0]
                            .state
                            .read(cx)
                            .value()
                            .starts_with(inserted.as_str())
                    );
                    s.focus_other(w, cx);
                    assert_eq!(s.active, 1);
                    s.close_at(1, false, w, cx);
                    assert!(s.split.is_none());
                    assert_eq!(s.active, 0);
                });
                w.input("y", cx);
                inserted.push('y');
                v.update(cx, |s, cx| {
                    assert!(
                        s.tabs[0]
                            .state
                            .read(cx)
                            .value()
                            .starts_with(inserted.as_str())
                    );
                    s.reopen(w, cx);
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        assert_eq!(
            fs::read_to_string(root.path().join(paths[0])).unwrap(),
            source
        );
    }

    #[gpui_kit::test]
    fn switch_duplicate_names_and_reopen_from_disk(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("vulpin-tabs-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let paths = ["src/main/Sort.kt", "src/test/Sort.kt", "src/Search.kt"];
        for path in paths {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, path).unwrap();
        }
        let project = Project::open(&root).unwrap();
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
        for path in paths {
            cx.update_window(h.into(), |_, w, cx| {
                v.update(cx, |s, cx| s.open(path.into(), w, cx));
            })
            .unwrap();
            cx.run_until_parked();
        }
        let cmd = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.update_window(h.into(), |_, w, cx| {
            let s = v.read(cx);
            assert_eq!(
                labels(&s.tabs),
                ["main/Sort.kt", "test/Sort.kt", "Search.kt"]
            );
            assert_eq!(
                matches(&s.tabs, s.active, "sort").hits[0].path,
                Path::new(paths[1])
            );
            w.press("ctrl-tab", cx);
            assert_eq!(v.read(cx).active, 1);
            w.input("// ", cx);
            w.press(&format!("{cmd}-e"), cx);
            w.input("MAIN/", cx);
            w.press("enter", cx);
            assert_eq!(v.read(cx).active, 0);
            assert!(v.read(cx).tabs[1].state.read(cx).value().starts_with("// "));
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-w"
                } else {
                    "ctrl-w"
                },
                cx,
            );
            assert_eq!(v.read(cx).tabs.len(), 2);
            fs::write(root.join(paths[0]), "changed after closing").unwrap();
            w.press(&format!("{cmd}-shift-t"), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let s = v.read(cx);
            assert!(s.tabs[0].buffer.dirty());
            assert_eq!(
                s.tabs[s.active].state.read(cx).value(),
                "changed after closing"
            );
            w.click("Tabs ▾", cx);
            w.input("test/", cx);
            w.press("enter", cx);
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-w"
                } else {
                    "ctrl-w"
                },
                cx,
            );
            assert!(v.read(cx).confirm);
            assert_eq!(v.read(cx).tabs.len(), 3);
            w.click("Cancel", cx);
            w.input("note ", cx);
            assert!(v.read(cx).tabs[0].state.read(cx).value().contains("note "));
            v.update(cx, |s, cx| {
                s.select(1, w, cx);
                s.toggle_split(w, cx);
                s.close_at(0, false, w, cx);
                assert!(s.confirm);
                assert_eq!(s.active, 0);
                s.select(0, w, cx);
                s.close_at(1, false, w, cx);
                assert_eq!(s.active, 0);
                assert_eq!(s.split.as_ref().unwrap().other, Some(1));
                assert!(s.tabs[0].state.read(cx).value().contains("note "));
            });
        })
        .unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
