//! The path bar follows the active tab. Browsing ancestors does not change
//! editor focus permanently or expand unrelated folders in Project.
use super::*;
use gpui_kit::component::scroll::Scrollbar;
use std::ops::Range;

const PAGE: usize = 6;

pub(super) struct Menu {
    dir: PathBuf,
    selected: usize,
    scroll: UniformListScrollHandle,
    // Keep only the current listing when browsing outside the explorer cache.
    listing: Option<Vec<Entry>>,
    message: String,
    // Dropping the menu cancels its pending worker and its completion.
    _load: Option<Task<()>>,
}

impl Menu {
    fn entries<'a>(&'a self, studio: &'a Studio) -> &'a [Entry] {
        self.listing
            .as_deref()
            .or_else(|| studio.folders.get(&self.dir).map(Vec::as_slice))
            .unwrap_or_default()
    }
}

impl Studio {
    pub(super) fn show_crumbs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(dir) = self
            .tabs
            .get(self.active)
            .and_then(|t| t.buffer.path().parent())
        {
            self.browse(dir.to_owned(), w, cx);
        }
    }

    fn browse(&mut self, dir: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.open_request += 1;
        let request = self.open_request;
        self.picker = None;
        self.palette = None;
        self.confirm = false;
        self.root_focus.focus(w, cx);
        let cached = self.folders.get(&dir);
        let current = self.tabs[self.active].buffer.path();
        let selected = cached
            .and_then(|rows| rows.iter().position(|e| current.starts_with(&e.path)))
            .unwrap_or(0);
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(selected, ScrollStrategy::Nearest);
        self.crumbs = Some(Menu {
            dir: dir.clone(),
            selected,
            scroll,
            listing: None,
            message: if cached.is_some() {
                "Empty folder"
            } else {
                "Reading folder…"
            }
            .into(),
            _load: None,
        });
        cx.notify();
        if cached.is_some() {
            return;
        }
        let project = self.project.clone();
        let task = cx
            .background_executor()
            .spawn(async move { project.children(&dir) });
        let load = cx.spawn(async move |me, cx| {
            let result = task.await;
            let _ = me.update(cx, |s, cx| {
                let current = s.tabs.get(s.active).map(|tab| tab.buffer.path());
                if s.open_request == request
                    && let Some(menu) = &mut s.crumbs
                {
                    match result {
                        Ok(rows) => {
                            menu.selected = current
                                .and_then(|file| {
                                    rows.iter().position(|e| file.starts_with(&e.path))
                                })
                                .unwrap_or(0);
                            menu.scroll
                                .scroll_to_item(menu.selected, ScrollStrategy::Nearest);
                            menu.listing = Some(rows);
                            menu.message = "Empty folder".into();
                        }
                        Err(e) => menu.message = e.to_string(),
                    }
                    cx.notify();
                }
            });
        });
        if let Some(menu) = &mut self.crumbs {
            menu._load = Some(load);
        }
    }

    fn choose_crumb(&mut self, item: Entry, w: &mut Window, cx: &mut Context<Self>) {
        if item.folder {
            self.browse(item.path, w, cx)
        } else {
            self.select(self.active, w, cx);
            self.open(item.path, w, cx);
        }
    }

    pub(super) fn crumb_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = &self.crumbs else {
            return false;
        };
        if !self.root_focus.is_focused(w)
            || key.modifiers.platform
            || key.modifiers.control
            || key.modifiers.alt
        {
            return false;
        }
        let items = menu.entries(self);
        let count = items.len();
        match key.key.as_str() {
            "escape" => self.select(self.active, w, cx),
            "left" | "backspace" => {
                if let Some(parent) = menu.dir.parent() {
                    self.browse(parent.to_owned(), w, cx)
                }
            }
            "enter" | "right" => {
                if let Some(item) = items.get(menu.selected)
                    && (item.folder || key.key == "enter")
                {
                    self.choose_crumb(item.clone(), w, cx)
                }
            }
            "up" | "down" | "pageup" | "pagedown" if count > 0 => {
                let menu = self.crumbs.as_mut().unwrap();
                menu.selected = match key.key.as_str() {
                    "up" => (menu.selected + count - 1) % count,
                    "down" => (menu.selected + 1) % count,
                    "pageup" => menu.selected.saturating_sub(PAGE),
                    _ => (menu.selected + PAGE).min(count - 1),
                };
                menu.scroll
                    .scroll_to_item(menu.selected, ScrollStrategy::Nearest);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(super) fn breadcrumbs(&self, cx: &Context<Self>) -> Div {
        let file = self.tabs[self.active].buffer.path();
        let dir = self
            .crumbs
            .as_ref()
            .map(|m| m.dir.as_path())
            .unwrap_or_else(|| file.parent().unwrap_or_else(|| Path::new("")));
        let mut parents: Vec<_> = dir.ancestors().collect();
        parents.reverse();
        let segments = div()
            .id("crumb-path")
            .min_w_0()
            .overflow_x_scroll()
            .flex()
            .items_center()
            .children(parents.into_iter().enumerate().map(|(i, p)| {
                let label = if i == 0 {
                    name(&self.project.0)
                } else {
                    name(p)
                };
                let path = p.to_owned();
                let open = self.crumbs.is_some() && dir == path;
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .child(
                        div()
                            .id(("crumb", i))
                            .test_support()
                            .px_1()
                            .py_1()
                            .cursor_pointer()
                            .rounded_sm()
                            .when(open, |d| {
                                d.bg(ui_color(0x324561)).text_color(ui_color(BLUE))
                            })
                            .hover(|d| d.bg(ui_color(EDGE)).text_color(ui_color(INK)))
                            .child(label)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if open {
                                    s.select(s.active, w, cx)
                                } else {
                                    s.browse(path.clone(), w, cx)
                                }
                            })),
                    )
                    .child(div().px_1().text_color(ui_color(0x818b9e)).child("›"))
            }));
        let mut bar = div()
            .h(px(30.))
            .px_2()
            .flex()
            .items_center()
            .child(segments);
        if self.crumbs.is_none() {
            bar = bar
                .child(
                    div()
                        .id("crumb-file")
                        .test_support()
                        .max_w(relative(0.55))
                        .flex_shrink_0()
                        .truncate()
                        .px_1()
                        .py_1()
                        .cursor_pointer()
                        .rounded_sm()
                        .hover(|d| d.bg(ui_color(EDGE)))
                        .text_color(ui_color(INK))
                        .child(name(file))
                        .on_click(cx.listener(|s, _, w, cx| s.show_crumbs(w, cx))),
                )
                .when(self.tabs[self.active].buffer.dirty(), |d| {
                    d.child(div().text_color(ui_color(BLUE)).child(" ●"))
                });
        } else {
            bar = bar.child(div().flex_1()).child(
                action("Esc").on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
            );
        }
        let mut panel = div()
            .flex_shrink_0()
            .text_size(px(12.))
            .bg(ui_color(PANEL))
            .text_color(ui_color(DIM))
            .border_b_1()
            .border_color(ui_color(EDGE))
            .child(bar);
        let Some(menu) = &self.crumbs else {
            return panel;
        };
        let count = menu.entries(self).len();
        if count == 0 {
            return panel.child(div().px_3().py_2().child(menu.message.clone()));
        }
        let list = uniform_list(
            "crumb-list",
            count,
            cx.processor(|s, range: Range<usize>, _, cx| {
                let Some(menu) = &s.crumbs else { return vec![] };
                let items = menu.entries(s);
                range
                    .filter_map(|i| {
                        let item = items.get(i)?.clone();
                        Some(
                            div()
                                .id(("crumb-entry", i))
                                .test_support()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap_2()
                                .px_3()
                                .h(px(26.))
                                .when(i == menu.selected, |d| d.bg(ui_color(0x324561)))
                                .when(i != menu.selected, |d| d.hover(|d| d.bg(ui_color(EDGE))))
                                .child(
                                    div()
                                        .w(px(14.))
                                        .text_color(ui_color(BLUE))
                                        .child(if item.folder { "▸" } else { "·" }),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(ui_color(INK))
                                        .child(name(&item.path)),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.choose_crumb(item.clone(), w, cx)
                                })),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&menu.scroll)
        .size_full();
        panel = panel.child(
            div()
                .relative()
                .overflow_hidden()
                .h(px(26.) * count.min(PAGE))
                .child(list)
                .when(count > PAGE, |d| {
                    d.child(Scrollbar::vertical(&menu.scroll).viewport_from_layout())
                }),
        );
        panel
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Path, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;
    use std::fs;

    #[gpui_kit::test]
    fn browse_ancestors_and_uncached_siblings_without_losing_edits(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("vulpin-crumbs-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("src/main")).unwrap();
        fs::create_dir_all(root.join("src/test")).unwrap();
        fs::write(root.join("src/main/Code.kt"), "val n = 1").unwrap();
        for i in 0..10 {
            fs::write(
                root.join(format!("src/test/Test{i}.kt")),
                format!("class Test{i}"),
            )
            .unwrap();
        }
        let p = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let studio = cx.new(|cx| Studio::new(p, w, cx));
                view = Some(studio.clone());
                base::Root::new(studio, w, cx)
            },
        );
        let v = view.unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            v.update(cx, |s, cx| s.open("src/main/Code.kt".into(), w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.input("// ", cx);
            w.click("crumb-file", cx);
            assert_eq!(
                v.read(cx).crumbs.as_ref().unwrap().dir,
                Path::new("src/main")
            );
            w.press("left", cx);
            assert_eq!(v.read(cx).crumbs.as_ref().unwrap().dir, Path::new("src"));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.press("down", cx);
            w.press("right", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let menu = v.read(cx).crumbs.as_ref().unwrap();
            assert_eq!(menu.dir, Path::new("src/test"));
            assert_eq!(menu.entries(v.read(cx)).len(), 10);
            w.press("pagedown", cx);
            w.find(("crumb-entry", 6usize));
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let s = v.read(cx);
            assert_eq!(
                s.tabs[s.active].buffer.path(),
                Path::new("src/test/Test6.kt")
            );
            assert!(s.crumbs.is_none());
            assert!(s.tabs[0].buffer.dirty());
            w.click(("crumb", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("crumb-entry", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("crumb-entry", 0usize), cx);
            assert_eq!(v.read(cx).active, 0);
            w.click(("crumb", 0usize), cx);
            w.press("escape", cx);
            assert!(v.read(cx).crumbs.is_none());
            assert_eq!(v.read(cx).tabs[0].state.read(cx).value(), "// val n = 1");
        })
        .unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
