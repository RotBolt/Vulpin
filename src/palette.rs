//! One short-lived GPUI Kit command list per invocation. The component owns
//! filtering, selection, accessibility, scrolling and keyboard navigation.
use super::*;
use strand::kotlin::Query;
#[path = "intelligence.rs"]
mod intelligence;
use gpui_kit::component::{
    IndexPath,
    command::{Command, CommandItem, CommandState},
};

struct Entry {
    group: &'static str,
    title: &'static str,
    keys: &'static str,
    run: fn(&mut Studio, &mut Window, &mut Context<Studio>),
}

#[cfg(unix)]
impl Palette {
    pub(super) fn is_kotlin(&self) -> bool {
        self.kotlin.is_some()
    }
}

pub(super) struct Palette {
    kotlin: Option<intelligence::Lookup>,
    state: Entity<CommandState>,
    entries: Vec<Entry>,
}

impl Studio {
    pub(super) fn show_palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_request += 1;
        self.confirm = false;
        self.picker = None;
        self.crumbs = None;
        let state = cx.new(|cx| CommandState::new(w, cx));
        state.update(cx, |p, cx| p.focus(w, cx));
        self.palette = Some(Palette {
            kotlin: None,
            state,
            entries: self.commands(),
        });
        cx.notify();
    }

    fn commands(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut add = |group, title, keys, run| {
            entries.push(Entry {
                group,
                title,
                keys,
                run,
            })
        };
        add("Navigate", "Go to File", "Cmd P", |s, w, cx| {
            s.show_picker(Mode::Files, w, cx)
        });
        add("Search", "Find in Files", "Cmd Shift F", |s, w, cx| {
            s.show_picker(Mode::Text, w, cx)
        });
        if !self.tabs.is_empty() {
            add("Navigate", "Open Tabs", "Cmd E", |s, w, cx| {
                s.show_picker(Mode::Tabs, w, cx)
            });
            add("Navigate", "Browse Breadcrumbs", "", Self::show_crumbs);
            if self.tabs.len() > 1 {
                add("Navigate", "Last Active Tab", "Ctrl Tab", Self::last_tab);
            }
            add(
                "Editor",
                if self.split.is_some() {
                    "Unsplit Editor"
                } else {
                    "Split Editor"
                },
                "Cmd \\",
                Self::toggle_split,
            );
            if self.split.is_some() {
                add("Editor", "Focus Other Pane", "", Self::focus_other);
            }
            add("Git", "File History", "", Self::file_history);
            add("Git", "File Diff", "", Self::file_diff);
            add("Git", "Git Blame", "", Self::blame);
            if language(self.tabs[self.active].buffer.path()) == "kotlin" {
                #[cfg(unix)]
                add(
                    "Kotlin",
                    "Inspect with Kotlin Compiler",
                    "Cmd Option K",
                    Self::check_kotlin,
                );
                add("Kotlin", "Go to Definition", "Cmd B", |s, w, cx| {
                    s.kotlin(Query::Definition, w, cx)
                });
                add("Kotlin", "Find Usages", "Option F7", |s, w, cx| {
                    s.kotlin(Query::Usages, w, cx)
                });
                #[cfg(unix)]
                add(
                    "Kotlin",
                    "Rename Kotlin Function",
                    "Shift F6",
                    Self::rename_kotlin,
                );
                add("Kotlin", "Project Symbols", "Cmd Option O", |s, w, cx| {
                    s.kotlin(Query::Symbols, w, cx)
                });
                add("Kotlin", "Complete Identifier", "Cmd J", |s, w, cx| {
                    s.kotlin(Query::Completion, w, cx)
                });
                add("Kotlin", "Syntax Diagnostics", "", |s, w, cx| {
                    s.kotlin(Query::Diagnostics, w, cx)
                });
            }
        }
        if !self.closed.is_empty() {
            add("File", "Reopen Closed Tab", "Cmd Shift T", Self::reopen);
        }
        add("Git", "Repository History", "", Self::repo_history);
        add(
            "Application",
            "Preferences",
            "Cmd ,",
            Self::show_preferences,
        );
        add("View", "Toggle Terminal", "Option F12", Self::terminal);
        #[cfg(unix)]
        add("Gradle", "Toggle Build", "Cmd 0", Self::toggle_build);
        #[cfg(unix)]
        add("Gradle", "Sync Gradle Project", "", Self::sync_project);
        #[cfg(unix)]
        add("Kotlin", "Open Kotlin Tools", "", Self::show_kotlin_tools);
        #[cfg(unix)]
        add("Build", "Open Compose Preview", "", Self::show_preview);
        #[cfg(unix)]
        add(
            "Android",
            "Android Emulator Devices",
            "",
            Self::show_devices,
        );
        #[cfg(unix)]
        if self.builds.busy() {
            add("Gradle", "Cancel Build", "", |s, _, cx| s.cancel_build(cx));
        }
        #[cfg(unix)]
        add("Agent", "Delegate to Local Agent", "", Self::show_agent);
        #[cfg(unix)]
        if self.agent.has_proposal() {
            add("Agent", "Review Agent Proposal", "", Self::show_agent);
            add("Agent", "Show Proposal Source", "", Self::open_agent_source);
        }
        add("View", "Toggle Project", "Cmd 1", |s, _, cx| {
            s.toggle_project(cx)
        });
        add("Git", "Toggle Git Changes", "Cmd 9", Self::toggle_git);
        add("Git", "Branches and Worktrees", "", |s, w, cx| {
            s.open_repository(false, w, cx)
        });
        add("Git", "Review Commit", "", |s, w, cx| {
            s.open_repository(true, w, cx)
        });
        if !self.tabs.is_empty() {
            add("File", "Save File", "Cmd S", |s, w, cx| s.save(w, cx));
            add("File", "Close Tab", "Cmd W", |s, w, cx| {
                s.close(false, w, cx)
            });
            add("Search", "Find in Editor", "Cmd F", |s, _, cx| {
                s.editor_search(false, cx)
            });
            add("Search", "Replace in Editor", "Cmd R", |s, _, cx| {
                s.editor_search(true, cx)
            });
        }
        add("File", "New File", "Cmd N", Self::new_file);
        add("File", "Open Project", "Cmd O", |s, _, cx| s.choose(cx));
        entries
    }

    fn editor_search(&self, replace: bool, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            tab.state.update(cx, |e, cx| e.open_search(replace, cx));
        }
    }

    pub(super) fn palette_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if k.key == "escape" && self.palette.is_some() {
            self.select(self.active, w, cx);
            return true;
        }
        false
    }
}

impl Palette {
    pub(super) fn render(&self, cx: &Context<Studio>) -> Div {
        if let Some(lookup) = &self.kotlin {
            return lookup.render(&self.state, cx);
        }
        // Confirmation is deferred by the component. Its index names the
        // original unfiltered row and is valid only for this palette.
        let id = self.state.entity_id();
        let confirm = cx.listener(move |s, index: &IndexPath, w, cx| {
            let Some(p) = &s.palette else { return };
            if p.state.entity_id() != id {
                return;
            }
            let Some(run) = p.entries.get(index.row).map(|entry| entry.run) else {
                return;
            };
            s.select(s.active, w, cx);
            run(s, w, cx);
        });
        let list = Command::new(&self.state)
            .placeholder("Command Palette · Type a command")
            .aria_label("Command Palette")
            .max_h(px(224.))
            .bordered(false)
            .items(self.entries.iter().map(Entry::item))
            .on_confirm(move |index, w, cx| confirm(&index, w, cx))
            .empty(|_, _, _| {
                div()
                    .px_3()
                    .py_2()
                    .text_color(ui_color(DIM))
                    .child("No matching commands")
            });
        div()
            .border_b_1()
            .border_color(ui_color(EDGE))
            .bg(ui_color(PANEL))
            .capture_action(cx.listener(|s, _: &base::actions::Cancel, w, cx| {
                cx.stop_propagation();
                s.select(s.active, w, cx);
            }))
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_3()
                    .gap_3()
                    .text_color(ui_color(DIM))
                    .text_size(px(12.))
                    .child("↑ ↓  Select")
                    .child("Return  Run")
                    .child(div().flex_1())
                    .child(
                        action("Esc")
                            .on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                    ),
            )
    }
}

impl Entry {
    fn item(&self) -> CommandItem {
        let Self {
            group, title, keys, ..
        } = *self;
        let keys = if cfg!(target_os = "macos") {
            keys.replace("Cmd ", "⌘")
                .replace("Shift ", "⇧")
                .replace("Option ", "⌥")
        } else {
            keys.replace("Cmd ", "Ctrl+")
                .replace("Shift ", "Shift+")
                .replace("Option ", "Alt+")
        };
        let aliases: &[&str] = match title {
            "File History" => &["git history", "git log"],
            "Repository History" => &["git log", "commits"],
            "Git Blame" => &["annotate", "authors"],
            "File Diff" => &["git diff", "show diff", "compare"],
            "Branches and Worktrees" => &["git switch", "git worktree", "checkout"],
            "Review Commit" => &["git commit", "commit staged"],
            "Toggle Terminal" => &["shell"],
            "Go to File" => &["open file", "find file"],
            _ => &[],
        };
        CommandItem::new()
            .label(title)
            .keywords(aliases.iter().copied())
            .keywords([format!("{group} {title}")])
            .child(move |_, _| {
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .w(px(72.))
                            .text_color(ui_color(BLUE))
                            .text_size(px(12.))
                            .child(group),
                    )
                    .child(div().flex_1().truncate().child(title))
                    .child(div().text_color(ui_color(DIM)).child(keys.clone()))
            })
    }
}

#[cfg(all(test, feature = "ui-test"))]
mod tests {
    use super::{AppContext, Context, Mode, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::test::TestWindowExt;
    use std::fs;

    #[gpui_kit::test]
    fn filters_runs_and_dismisses_without_losing_edits(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("strand-commands-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("Loop.kt");
        fs::write(&path, "val n = 1").unwrap();
        let project = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let s = cx.new(|cx| Studio::new(project, w, cx));
                view = Some(s.clone());
                base::Root::new(s, w, cx)
            },
        );
        let v = view.unwrap();
        let shortcut = if cfg!(target_os = "macos") {
            "cmd-shift-p"
        } else {
            "ctrl-shift-p"
        };
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.press(shortcut, cx);
            // Repository History is available even without an editor.
            w.input("blame", cx);
            let p = v.read(cx).palette.as_ref().unwrap();
            assert_eq!(p.state.read(cx).matched_count(), 0);
            w.press("enter", cx);
            assert!(v.read(cx).palette.is_some());
            w.press("escape", cx);
            assert!(v.read(cx).palette.is_none());
            v.update(cx, |s, cx| s.open("Loop.kt".into(), w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.input("// ", cx);
            w.click("workbench-commands", cx);
            w.input("GIT", cx);
            let p = v.read(cx).palette.as_ref().unwrap();
            assert!(p.state.read(cx).matched_count() >= 5);
            w.press("escape", cx);
            assert!(v.read(cx).palette.is_none());
            w.press(shortcut, cx);
            w.press("down", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(
                v.read(cx)
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.mode == Mode::Text)
            );
            w.press(shortcut, cx);
            assert!(v.read(cx).picker.is_none());
            w.input("close tab", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let studio = v.read(cx);
            assert!(studio.confirm);
            assert!(studio.palette.is_none());
            assert_eq!(studio.tabs[0].state.read(cx).value(), "// val n = 1");
            w.click("Cancel", cx);
            w.press(shortcut, cx);
            w.input("save", cx);
            let p = v.read(cx).palette.as_ref().unwrap();
            let selected = p.state.read(cx).selected_index().unwrap();
            w.click(selected, cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(path).unwrap(), "// val n = 1");
        fs::remove_dir_all(root).unwrap();
    }
}
