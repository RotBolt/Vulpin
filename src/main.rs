#[cfg(unix)]
mod agent;
#[cfg(unix)]
mod builds;
mod changes;
mod crumbs;
mod diff;
mod inspect;
mod palette;
mod preferences;
use preferences::ui_color;
mod panels;
mod repository;
mod resolve;
#[cfg(feature = "retention-bench")]
mod retention;
mod split;
mod tabs;
mod timeline;
mod workbench;
use panels::{Panel, Panels};
mod picker;
use changes::Changes;
mod terminal;
use gpui_kit::{
    component::{
        Theme, ThemeMode,
        input::{Editor, EditorState, InputEvent},
    },
    prelude::*,
    *,
};
use picker::{Mode, Picker};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context as PollContext, Poll, Waker},
    time::Instant,
};
use terminal::Shell;
use vulpin::{Entry, File, Project, buffer::Buffer, language};

const BG: u32 = 0x1b1d22;
const PANEL: u32 = 0x23262d;
const EDGE: u32 = 0x373c46;
const DIM: u32 = 0xaab2c0;
const INK: u32 = 0xe3e8f2;
const BLUE: u32 = 0x86afff;
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
struct Tab {
    visited: u64,
    buffer: Buffer,
    state: Entity<EditorState>,
    _sub: Subscription,
    _focus: Subscription,
}
struct OpenTiming {
    started: Option<Instant>,
    launch: bool,
}

// Native file panels are shared across the app's windows.
struct PathDialog(Weak<()>);
impl Global for PathDialog {}

impl PathDialog {
    fn begin(cx: &mut App) -> Option<Rc<()>> {
        if cx
            .try_global::<Self>()
            .is_some_and(|dialog| dialog.0.strong_count() > 0)
        {
            return None;
        }
        let pending = Rc::new(());
        cx.set_global(Self(Rc::downgrade(&pending)));
        Some(pending)
    }
}

struct Studio {
    #[cfg(unix)]
    devices: builds::Devices,
    #[cfg(unix)]
    builds: builds::Builds,
    #[cfg(unix)]
    agent: agent::Agent,
    project: Project,
    folders: HashMap<PathBuf, Vec<Entry>>,
    expanded: HashSet<PathBuf>,
    tabs: Vec<Tab>,
    tab_scroll: ScrollHandle,
    closed: Vec<PathBuf>,
    crumbs: Option<crumbs::Menu>,
    timeline: Option<timeline::Timeline>,
    reading_timeline: bool,
    active: usize,
    status: String,
    root_focus: FocusHandle,
    term_focus: FocusHandle,
    #[cfg(unix)]
    review_focus: FocusHandle,
    shell: Option<Shell>,
    visible: bool,
    confirm: bool,
    show_preferences: bool,
    picker: Option<Picker>,
    palette: Option<palette::Palette>,
    split: Option<split::Split>,
    inspection: Option<inspect::Inspection>,
    reading_patch: bool,
    open_request: u64,
    show_project: bool,
    changes: Changes,
    repository: Option<repository::Screen>,
    resolution: Option<resolve::Resolution>,
    scan_generation: u64,
    panels: Panels,
    profile: bool,
}
impl Studio {
    fn new(project: Project, w: &mut Window, cx: &mut Context<Self>) -> Self {
        repository::register(&project.0, cx);
        cx.observe_window_appearance(w, |_, _, cx| preferences::system_changed(cx))
            .detach();
        let me = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            me.update(cx, |s, cx| s.can_close(cx)).unwrap_or(true)
        });
        let s = Self {
            #[cfg(unix)]
            devices: builds::Devices::default(),
            #[cfg(unix)]
            builds: builds::Builds::default(),
            #[cfg(unix)]
            agent: agent::Agent::default(),
            project,
            folders: HashMap::new(),
            expanded: HashSet::new(),
            tabs: vec![],
            tab_scroll: ScrollHandle::new(),
            closed: Vec::new(),
            crumbs: None,
            timeline: None,
            reading_timeline: false,
            active: 0,
            status: "Ready".into(),
            root_focus: cx.focus_handle(),
            term_focus: cx.focus_handle(),
            #[cfg(unix)]
            review_focus: cx.focus_handle(),
            shell: None,
            visible: false,
            confirm: false,
            show_preferences: false,
            picker: None,
            palette: None,
            split: None,
            inspection: None,
            reading_patch: false,
            open_request: 0,
            show_project: false,
            changes: Changes::default(),
            repository: None,
            resolution: None,
            scan_generation: 0,
            panels: Panels::default(),
            profile: std::env::var_os("VULPIN_PROFILE")
                .or_else(|| std::env::var_os("STRAND_PROFILE"))
                .is_some(),
        };
        s.root_focus.focus(w, cx);
        s
    }
    fn can_close(&mut self, cx: &mut Context<Self>) -> bool {
        #[cfg(unix)]
        if self.builds.busy() || self.devices.busy() {
            self.status = "Finish or cancel the active Build or Devices operation".into();
            cx.notify();
            return false;
        }
        self.status =
            if self.changes.updating_index || self.repository.as_ref().is_some_and(|r| r.busy) {
                "Wait for the Git operation to finish".into()
            } else if self.tabs.iter().any(|t| {
                t.buffer.dirty()
                    || t.buffer
                        .saved_text()
                        .is_none_or(|saved| t.state.read(cx).text() != saved)
            }) {
                "Save or close modified tabs before quitting".into()
            } else {
                return true;
            };
        cx.notify();
        false
    }
    fn scan(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let generation = self.scan_generation;
        let p = self.project.clone();
        let key = path.clone();
        let task = cx
            .background_executor()
            .spawn(async move { p.children(&path) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.scan_generation != generation {
                    return;
                }
                match result {
                    Ok(v) => {
                        s.folders.insert(key, v);
                    }
                    Err(e) => s.status = e.to_string(),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn rows(&self, key: &Path, rows: &mut Vec<Entry>) {
        if let Some(items) = self.folders.get(key) {
            for r in items {
                rows.push(r.clone());
                if r.folder && self.expanded.contains(&r.path) {
                    self.rows(&r.path, rows)
                }
            }
        }
    }
    fn select(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.open_request += 1;
        self.crumbs = None;
        self.picker = None;
        self.palette = None;
        self.confirm = false;
        self.select_pane(i);
        self.active = i;
        if let Some(tab) = self.tabs.get_mut(i) {
            self.tab_scroll.scroll_to_item(i);
            tab.visited = self.open_request;
            tab.state.update(cx, |e, cx| e.focus(w, cx));
            self.status = tab.buffer.path().display().to_string()
        } else {
            self.root_focus.focus(w, cx);
            self.status = "Ready".into()
        }
        cx.notify()
    }
    fn open(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.open_at(path, None, w, cx)
    }
    fn open_initial(
        &mut self,
        mut task: Task<vulpin::Result<File>>,
        start: Instant,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let timing = OpenTiming {
            started: self.profile.then_some(start),
            launch: true,
        };
        // The read runs in parallel with platform startup. Mount the editor
        // before the first draw when ready and never wait on I/O.
        match Pin::new(&mut task).poll(&mut PollContext::from_waker(Waker::noop())) {
            Poll::Ready(result) => self.finish_open(result, None, timing, w, cx),
            Poll::Pending => self.await_open(task, None, timing, w, cx),
        }
    }
    fn open_at(
        &mut self,
        path: PathBuf,
        target: Option<(std::ops::Range<usize>, String)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(i) = self.tabs.iter().position(|t| t.buffer.path() == path) {
            self.select(i, w, cx);
            self.reveal(target, cx);
            return;
        }
        let p = self.project.clone();
        let started = self.profile.then(Instant::now);
        let task = cx.background_executor().spawn(async move { p.read(&path) });
        self.await_open(
            task,
            target,
            OpenTiming {
                started,
                launch: false,
            },
            w,
            cx,
        );
    }
    fn await_open(
        &mut self,
        task: Task<vulpin::Result<File>>,
        target: Option<(std::ops::Range<usize>, String)>,
        timing: OpenTiming,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_request += 1;
        let request = self.open_request;
        cx.spawn_in(w, async move |me, cx| {
            let result = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                if s.open_request == request {
                    s.finish_open(result, target, timing, w, cx);
                }
            });
        })
        .detach()
    }
    fn finish_open(
        &mut self,
        result: vulpin::Result<File>,
        target: Option<(std::ops::Range<usize>, String)>,
        timing: OpenTiming,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(file) => {
                let bytes = file.saved.len();
                self.mount(file, w, cx);
                self.reveal(target, cx);
                if let Some(start) = timing.started {
                    if timing.launch {
                        eprintln!("vulpin: first_editor_us={}", start.elapsed().as_micros());
                    }
                    eprintln!(
                        "vulpin: open bytes={bytes} tabs={} focused_us={}",
                        self.tabs.len(),
                        start.elapsed().as_micros()
                    );
                    w.on_next_frame(move |_, _| {
                        eprintln!("vulpin: open_frame_us={}", start.elapsed().as_micros())
                    });
                }
            }
            Err(e) => {
                self.status = e.to_string();
                cx.notify()
            }
        }
    }
    fn mount(&mut self, file: File, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.buffer.path() == file.path) {
            self.select(i, w, cx);
            return;
        }
        if self.show_project {
            self.reveal_in_project(&file.path, cx);
        }
        let state = cx.new(|cx| {
            EditorState::new(w, cx)
                .language(language(&file.path))
                .line_number(true)
                .folding(true)
                .soft_wrap(false)
                .default_value(file.saved.clone())
        });
        let sub = cx.subscribe(&state, |s, source, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(t) = s.tabs.iter_mut().find(|t| t.state == source)
            {
                let refresh = !t.buffer.dirty() || s.confirm;
                #[cfg(unix)]
                let refresh = refresh || s.agent.visible;
                t.buffer.changed();
                #[cfg(unix)]
                {
                    s.invalidate_analysis(cx);
                    s.preview_changed();
                    s.schedule_kotlin(cx);
                    if let Some(i) = s.tabs.iter().position(|t| t.state == source) {
                        s.config_changed(i, cx);
                    }
                }
                s.confirm = false;
                if s.picker.as_ref().is_some_and(|p| p.mode == Mode::Text) {
                    s.query(cx);
                }
                if refresh {
                    cx.notify()
                }
            }
        });
        let id = state.entity_id();
        let focus = cx.on_focus(&state.read(cx).focus_handle(cx), w, move |s, w, cx| {
            if let Some(i) = s.tabs.iter().position(|t| t.state.entity_id() == id)
                && i != s.active
                && s.split.is_some()
                && s.tabs[i].state.read(cx).focus_handle(cx).is_focused(w)
            {
                s.select(i, w, cx);
            }
        });
        self.tabs.push(Tab {
            visited: 0,
            buffer: Buffer::new(file),
            state,
            _sub: sub,
            _focus: focus,
        });
        self.select(self.tabs.len() - 1, w, cx)
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get_mut(self.active) else {
            return;
        };
        if t.buffer.saving() {
            return;
        }
        let txt = t.state.read(cx).text().to_string();
        self.confirm = false;
        let Some(save) = t.buffer.begin_save(txt) else {
            self.status = "No changes to save".into();
            cx.notify();
            return;
        };
        let project = self.project.clone();
        self.status = "Saving…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { save.write(&project) });
        cx.spawn_in(w, async move |me, cx| {
            let done = task.await;
            let _ = me.update_in(cx, |s, w, cx| {
                if let Some(t) = s.tabs.iter_mut().find(|t| t.buffer.expects(&done)) {
                    let result = t.buffer.finish_save(done);
                    #[cfg(unix)]
                    let saved = result.is_ok();
                    #[cfg(not(unix))]
                    let _ = w;
                    s.status = match result {
                        Ok(()) => {
                            if t.buffer.dirty() {
                                t.buffer.reconcile(&t.state.read(cx).value());
                            }
                            format!(
                                "Saved {}{}",
                                t.buffer.path().display(),
                                if t.buffer.dirty() {
                                    " · newer edits unsaved"
                                } else {
                                    ""
                                }
                            )
                        }
                        Err(e) => e.to_string(),
                    };
                    if s.changes.visible {
                        s.refresh_changes(cx);
                    }
                    #[cfg(unix)]
                    if saved {
                        s.preview_saved(w, cx);
                    }
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn close(&mut self, discard: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.close_at(self.active, discard, w, cx);
    }
    fn close_at(&mut self, index: usize, discard: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(index) else {
            return;
        };
        if t.buffer.saving() {
            return;
        }
        // The change notification may still be pending, or undo may have
        // restored the original bytes. Compare the live rope at close time.
        if !discard
            && t.buffer
                .saved_text()
                .is_none_or(|text| t.state.read(cx).text() != text)
        {
            self.select(index, w, cx);
            self.confirm = true;
            cx.notify();
            return;
        }
        let shifted = |i: usize| if i > index { i - 1 } else { i };
        let next = if index == self.active {
            self.split.take().and_then(|s| s.other).map(shifted)
        } else {
            // Middle-clicking a background tab leaves visible panes in place.
            if self.split.as_ref().is_some_and(|s| s.other == Some(index)) {
                self.split = None;
            } else if let Some(split) = &mut self.split {
                split.other = split.other.map(shifted);
            }
            self.active = shifted(self.active);
            Some(self.active)
        };
        let removed = self.tabs.remove(index);
        #[cfg(unix)]
        self.invalidate_analysis(cx);
        let path = removed.buffer.path().to_owned();
        self.closed.retain(|p| *p != path);
        self.closed.push(path);
        if self.closed.len() > 32 {
            self.closed.remove(0);
        }
        self.select(
            next.unwrap_or(self.active.min(self.tabs.len().saturating_sub(1))),
            w,
            cx,
        )
    }
    fn new_file(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = PathDialog::begin(cx) else {
            return;
        };
        let project = self.project.clone();
        let parent = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.buffer.path().parent())
            .unwrap_or(Path::new(""));
        let pick = cx.prompt_for_new_path(&project.0.join(parent), Some("NewFile.kt"));
        let request = self.open_request;
        cx.spawn_in(w, async move |me, cx| {
            let selection = pick.await;
            drop(pending);
            let result = match selection {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(path))) => {
                    cx.background_executor()
                        .spawn(async move {
                            let rel = path
                                .strip_prefix(&project.0)
                                .map_err(|_| "Choose a location inside this project".to_string())?;
                            project.create(rel, false).map_err(|error| {
                                if error.kind() == std::io::ErrorKind::AlreadyExists {
                                    format!("{} already exists", rel.display())
                                } else {
                                    format!("Could not create {} · {error}", rel.display())
                                }
                            })?;
                            Ok(rel.to_owned())
                        })
                        .await
                }
                Ok(Err(error)) => Err(format!("Could not open New File · {error}")),
                Err(_) => Err("The New File dialog did not return a location".into()),
            };
            let _ = me.update_in(cx, |s, w, cx| {
                match result {
                    Ok(rel) => {
                        let parent = rel.parent().unwrap_or(Path::new(""));
                        if s.show_project || s.folders.contains_key(parent) {
                            s.scan(parent.to_owned(), cx);
                        }
                        if s.open_request == request {
                            s.open(rel, w, cx);
                        }
                    }
                    Err(error) => s.status = error,
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = PathDialog::begin(cx) else {
            return;
        };
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open project".into()),
        });
        cx.spawn(async move |me, cx| {
            let selection = pick.await;
            drop(pending);
            let result = match selection {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(paths))) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    cx.background_executor()
                        .spawn(async move { Project::open(path) })
                        .await
                        .map_err(|error| format!("Could not open project · {error}"))
                }
                Ok(Err(error)) => Err(format!("Could not open the project dialog · {error}")),
                Err(_) => Err("The project dialog did not return a folder".into()),
            };
            match result {
                Ok(project) => cx.update(|cx| launch(project, None, cx)),
                Err(error) => {
                    let _ = me.update(cx, |s, cx| {
                        s.status = error;
                        cx.notify();
                    });
                }
            }
        })
        .detach()
    }
    fn terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.crumbs = None;
        self.palette = None;
        self.picker = None;
        self.open_request += 1;
        if self.visible {
            self.visible = false;
            self.select(self.active, w, cx);
            return;
        }
        if self.shell.as_ref().is_none_or(|t| t.ended) {
            match Shell::start(&self.project.0) {
                Ok((mut t, rx)) => {
                    t.font = terminal::font_family(cx);
                    self.shell = Some(t);
                    cx.spawn(async move |me, cx| {
                        loop {
                            let b = rx.recv().await.ok();
                            let done = b.is_none();
                            if me
                                .update(cx, |s, cx| {
                                    if let Some(t) = &mut s.shell {
                                        if let Some(b) = b {
                                            t.process(&b);
                                            for _ in 0..31 {
                                                if let Ok(m) = rx.try_recv() {
                                                    t.vt.process(&m)
                                                } else {
                                                    break;
                                                }
                                            }
                                        } else {
                                            t.end()
                                        }
                                        if s.visible {
                                            cx.notify()
                                        }
                                    }
                                })
                                .is_err()
                                || done
                            {
                                break;
                            }
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(16))
                                .await;
                        }
                    })
                    .detach()
                }
                Err(e) => {
                    self.status = e;
                    cx.notify();
                    return;
                }
            }
        }
        self.visible = true;
        self.changes.visible = false;
        #[cfg(unix)]
        {
            self.builds.visible = false;
            self.agent.visible = false;
        }
        self.term_focus.focus(w, cx);
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let command = m.platform || (!cfg!(target_os = "macos") && m.control);
        if self.profile
            && !command
            && k.key_char.is_some()
            && let Some(tab) = self.tabs.get(self.active)
            && tab.state.read(cx).focus_handle(cx).is_focused(w)
        {
            let start = Instant::now();
            w.on_next_frame(move |_, _| {
                eprintln!("vulpin: input_frame_us={}", start.elapsed().as_micros())
            });
        }
        if command && k.key == "," || self.show_preferences && k.key == "escape" {
            self.show_preferences(w, cx);
            cx.stop_propagation();
            return;
        }
        if self.crumbs.is_some() && self.crumb_key(k, w, cx) {
            cx.stop_propagation();
            return;
        }
        if self.palette.is_some() && self.palette_key(k, w, cx) {
            cx.stop_propagation();
            return;
        }
        if self.picker.is_some() && self.picker_key(k, w, cx) {
            cx.stop_propagation();
            return;
        }
        #[cfg(unix)]
        if k.key == "escape" && self.agent.visible && self.review_focus.contains_focused(w, cx) {
            self.toggle_agent(w, cx);
            cx.stop_propagation();
            return;
        }
        if self.visible && self.term_focus.is_focused(w) && !m.platform && k.key != "f12" {
            let shell = self.shell.as_mut().unwrap();
            if m.shift && matches!(k.key.as_str(), "pageup" | "pagedown") {
                let n = shell.vt.screen().scrollback();
                shell.scrollback(if k.key == "pageup" {
                    n + 10
                } else {
                    n.saturating_sub(10)
                });
                cx.notify();
                cx.stop_propagation();
                return;
            }
            shell.scrollback(0);
            let bytes = match k.key.as_str() {
                "enter" => "\r",
                "backspace" => "\x7f",
                "tab" => "\t",
                "escape" => "\x1b",
                "space" => " ",
                "up" => "\x1b[A",
                "down" => "\x1b[B",
                "left" => "\x1b[D",
                "right" => "\x1b[C",
                _ if m.control && k.key.len() == 1 => {
                    let _ = self
                        .shell
                        .as_ref()
                        .unwrap()
                        .send(vec![k.key.as_bytes()[0] & 31]);
                    cx.stop_propagation();
                    return;
                }
                _ => k.key_char.as_deref().unwrap_or(""),
            };
            if !bytes.is_empty() && !self.shell.as_ref().unwrap().send(bytes.as_bytes().to_vec()) {
                self.status = "Terminal unavailable".into();
                cx.notify()
            }
        } else if k.key == "f12" && m.alt {
            self.terminal(w, cx)
        } else if k.key == "f7" && m.alt {
            self.kotlin(vulpin::kotlin::Query::Usages, w, cx)
        } else if cfg!(unix) && k.key == "f6" && m.shift {
            #[cfg(unix)]
            self.rename_kotlin(w, cx);
        } else if k.key == "tab" && m.control && !self.tabs.is_empty() {
            self.last_tab(w, cx)
        } else if command {
            match k.key.as_str() {
                "e" => self.show_picker(Mode::Tabs, w, cx),
                #[cfg(unix)]
                "0" => self.toggle_build(w, cx),
                #[cfg(unix)]
                "k" if m.alt => self.check_kotlin(w, cx),
                "b" => self.kotlin(vulpin::kotlin::Query::Definition, w, cx),
                "j" => self.kotlin(vulpin::kotlin::Query::Completion, w, cx),
                "o" if m.alt => self.kotlin(vulpin::kotlin::Query::Symbols, w, cx),
                "t" if m.shift => self.reopen(w, cx),
                "left" | "right" if m.alt && (self.show_project || self.tool_visible()) => {
                    self.step_panel(&k.key, w, cx)
                }
                "up" | "down"
                    if m.alt
                        && self.tool_visible()
                        && self.tool_width(
                            w.viewport_size(),
                            self.project_width(w.viewport_size()),
                        ) == px(0.) =>
                {
                    self.step_panel(&k.key, w, cx)
                }
                "o" if m.shift => self.show_picker(Mode::Files, w, cx),
                "p" if m.shift => self.show_palette(w, cx),
                "\\" => self.toggle_split(w, cx),
                "p" => self.show_picker(Mode::Files, w, cx),
                "f" if m.shift => self.show_picker(Mode::Text, w, cx),
                "r" if self.picker.is_none() && self.palette.is_none() => {
                    if let Some(tab) = self.tabs.get(self.active) {
                        tab.state.update(cx, |e, cx| e.open_search(true, cx));
                    }
                }
                "1" => self.toggle_project(cx),
                "9" => self.toggle_git(w, cx),
                "[" | "]" if m.shift && !self.tabs.is_empty() => {
                    let n = self.tabs.len();
                    self.select(
                        (self.active + if k.key == "[" { n - 1 } else { 1 }) % n,
                        w,
                        cx,
                    )
                }
                "s" => self.save(w, cx),
                "w" => self.close(false, w, cx),
                "o" => self.choose(cx),
                "n" => self.new_file(w, cx),
                "q" => {
                    if self.can_close(cx) {
                        w.remove_window()
                    }
                }
                _ => return,
            }
        } else {
            return;
        }
        cx.stop_propagation()
    }
}
fn action(label: &'static str) -> impl StatefulInteractiveElement + IntoElement + Styled {
    div()
        .id(label)
        .test_support()
        .px_2()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .text_color(ui_color(INK))
        .hover(|d| d.bg(ui_color(EDGE)))
        .child(label)
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(view) = &self.timeline {
            return view.render(self, w.viewport_size().width, cx);
        }
        if let Some(view) = &self.inspection {
            return view.render(self, w.viewport_size().width, cx);
        }
        if let Some(screen) = &self.repository {
            return screen.render(self, cx);
        }
        if let Some(resolution) = &self.resolution {
            return resolution.render(self, w.viewport_size().width, cx);
        }
        let viewport = w.viewport_size();
        let panel = Panel::Project;
        let width = self.project_width(viewport);
        let tool_width = self.tool_width(viewport, width);
        let tool_height = if tool_width > px(0.) {
            viewport.height - panels::HEADER_HEIGHT - panels::STATUS_HEIGHT
        } else {
            self.panels.extent(Panel::ToolStack, viewport)
        };
        let current = self.tabs.get(self.active);
        let sidebar = self.show_project.then(|| {
            let content = {
                let mut rows = vec![];
                self.rows(Path::new(""), &mut rows);
                div()
                    .flex_shrink_0()
                    .bg(ui_color(PANEL))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .h(px(39.))
                            .child("Project")
                            .child(action("Refresh").on_click(cx.listener(|s, _, _, cx| {
                                for p in s
                                    .expanded
                                    .iter()
                                    .cloned()
                                    .chain([PathBuf::new()])
                                    .collect::<Vec<_>>()
                                {
                                    s.scan(p, cx)
                                }
                            }))),
                    )
                    .child(
                        div()
                            .id("tree")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(rows.into_iter().enumerate().map(|(i, e)| {
                                let p = e.path;
                                let open = self.expanded.contains(&p);
                                let active = current.is_some_and(|t| t.buffer.path() == p);
                                let symbol = if e.folder {
                                    if open { "▾" } else { "▸" }
                                } else if language(&p) == "kotlin" {
                                    "K"
                                } else {
                                    "·"
                                };
                                div()
                                    .id(("row", i))
                                    .test_support()
                                    .cursor_pointer()
                                    .h(px(27.))
                                    .flex()
                                    .items_center()
                                    .pl(px(12. + 14. * (p.components().count() - 1) as f32))
                                    .gap_2()
                                    .when(active, |d| d.bg(ui_color(0x324561)))
                                    .hover(|d| d.bg(ui_color(0x313945)))
                                    .child(
                                        div()
                                            .text_color(ui_color(if symbol == "K" {
                                                0xcaabff
                                            } else {
                                                DIM
                                            }))
                                            .child(symbol),
                                    )
                                    .child(div().truncate().child(name(&p)))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if e.folder {
                                            if !s.expanded.remove(&p) {
                                                s.expanded.insert(p.clone());
                                                s.scan(p.clone(), cx)
                                            }
                                            cx.notify()
                                        } else {
                                            s.open(p.clone(), w, cx)
                                        }
                                    }))
                            })),
                    )
            };
            content
                .relative()
                .w(width)
                .overflow_hidden()
                .child(panel.handle(cx))
        });
        let bar = self.workbench_header(cx);
        #[cfg(unix)]
        let review_width = self.review_width(viewport, width);
        #[cfg(not(unix))]
        let review_width = px(0.);
        let mut body = div().flex_1().min_w_0().min_h_0().flex().flex_col();
        if self.tabs.len() > 1 {
            body = body.child(self.tab_strip(cx));
        }
        if current.is_some() {
            body = body.child(self.breadcrumbs(cx));
        }
        if let Some(p) = &self.palette {
            body = body.child(p.render(cx));
        } else if let Some(p) = &self.picker {
            body = body.child(p.render(cx));
        }
        if self.show_preferences {
            body = body.child(self.preferences_panel(cx));
        }
        if self.confirm {
            body = body.child(
                div()
                    .flex()
                    .bg(ui_color(0x503831))
                    .items_center()
                    .gap_2()
                    .px_3()
                    .child("Unsaved changes")
                    .child(action("Save file").on_click(cx.listener(|s, _, w, cx| s.save(w, cx))))
                    .child(
                        action("Discard & close")
                            .on_click(cx.listener(|s, _, w, cx| s.close(true, w, cx))),
                    )
                    .child(
                        action("Cancel")
                            .on_click(cx.listener(|s, _, w, cx| s.select(s.active, w, cx))),
                    ),
            )
        }
        body = body.child(if current.is_some() {
            self.editors(viewport, width + review_width + tool_width, cx)
        } else {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().text_size(px(22.)).child(name(&self.project.0)))
                .child(
                    div()
                        .text_color(ui_color(DIM))
                        .child("Open a file to start working"),
                )
                .child(
                    action("Go to File  ⌘P")
                        .on_click(cx.listener(|s, _, w, cx| s.show_picker(Mode::Files, w, cx))),
                )
                .child(action("Open project…").on_click(cx.listener(|s, _, _, cx| s.choose(cx))))
        });
        let mut tool = self.changes.visible.then(|| {
            self.changes
                .panel(current.map(|tab| tab.buffer.path()), cx)
                .into_any_element()
        });
        #[cfg(unix)]
        if self.builds.visible {
            tool = Some(
                self.builds
                    .panel(&self.devices, current, cx)
                    .into_any_element(),
            );
        }
        if self.visible
            && let Some(t) = &mut self.shell
        {
            let columns = if tool_width > px(0.) {
                tool_width
            } else {
                viewport.width - width
            };
            let (rows, cols) = panels::grid(columns, tool_height, t.font.clone(), cx);
            t.resize(rows, cols);
            let (rows, cols) = t.vt.screen().size();
            let ended = t.ended;
            let font = t.font.clone();
            let lines = t.render_lines(
                ui_color(INK).into(),
                ui_color(0x15171c).into(),
                preferences::is_light(),
            );
            tool = Some(
                div()
                    .id("terminal-panel")
                    .relative()
                    .track_focus(&self.term_focus)
                    .bg(ui_color(0x15171c))
                    .flex_shrink_0()
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(cx.listener(|s, _, w, cx| s.term_focus.focus(w, cx)))
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .h(px(32.))
                            .border_b_1()
                            .border_color(ui_color(EDGE))
                            .child(div().min_w_0().truncate().text_color(ui_color(BLUE)).child(
                                if ended {
                                    "Terminal · shell exited".into()
                                } else {
                                    format!("Terminal · {cols} × {rows}")
                                },
                            ))
                            .child(
                                workbench::control("hide-terminal", "Hide")
                                    .on_click(cx.listener(|s, _, w, cx| s.terminal(w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .id("shell")
                            .flex_1()
                            .min_h_0()
                            .overflow_x_scroll()
                            .on_scroll(cx.listener(|s, event: &ScrollEvent, _, cx| {
                                let delta = (event.delta.pixel_delta(panels::LINE).y / panels::LINE)
                                    .round() as isize;
                                if delta != 0
                                    && let Some(shell) = &mut s.shell
                                {
                                    let screen = shell.vt.screen();
                                    if !screen.alternate_screen() {
                                        shell.scrollback(
                                            screen.scrollback().saturating_add_signed(delta),
                                        );
                                        cx.notify();
                                    }
                                }
                            }))
                            .px_3()
                            .font_family(font)
                            .text_size(panels::FONT)
                            .line_height(panels::LINE)
                            .whitespace_nowrap()
                            .children(lines.map(|l| div().h(panels::LINE).child(l))),
                    )
                    .into_any_element(),
            );
        }
        let mut side = None;
        if let Some(tool) = tool {
            let shell = div()
                .relative()
                .min_w_0()
                .min_h_0()
                .flex_shrink_0()
                .overflow_hidden()
                .bg(ui_color(PANEL))
                .border_color(ui_color(EDGE))
                .child(tool);
            if tool_width > px(0.) {
                side = Some(
                    shell
                        .w(tool_width)
                        .h_full()
                        .border_l_1()
                        .child(Panel::Tool.handle(cx)),
                );
            } else {
                body = body.child(
                    shell
                        .h(tool_height)
                        .border_t_1()
                        .child(Panel::ToolStack.handle(cx)),
                );
            }
        }
        #[cfg(unix)]
        if self.agent.visible && !self.tool_visible() && review_width == px(0.) {
            body = body.child(self.agent.panel(self, cx).h(tool_height));
        }
        let canvas = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .when_some(sidebar, |d, sidebar| d.child(sidebar))
            .child(body)
            .when_some(side, |d, side| d.child(side));
        #[cfg(unix)]
        let canvas = canvas
            .when(review_width > px(0.), |d| {
                d.child(
                    self.agent
                        .panel(self, cx)
                        .w(review_width)
                        .border_t_0()
                        .border_l_1()
                        .child(Panel::Review.handle(cx)),
                )
            })
            .when(self.agent.visible && self.tool_visible(), |d| {
                d.child(
                    self.agent
                        .panel(self, cx)
                        .absolute()
                        .right_0()
                        .top_0()
                        .bottom_0()
                        .w(px(390.).min(viewport.width))
                        .border_t_0()
                        .border_l_1(),
                )
            });
        div()
            .track_focus(&self.root_focus)
            // GPUI handles its macOS Replace shortcut before raw key events.
            .when(cfg!(target_os = "macos"), |d| {
                d.capture_action(cx.listener(
                    |s, _: &gpui_kit::component::input::Replace, w, cx| {
                        cx.stop_propagation();
                        s.show_picker(Mode::Text, w, cx);
                    },
                ))
            })
            .capture_key_down(cx.listener(Self::key))
            .on_drag_move(cx.listener(Self::drag_panel))
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .bg(ui_color(BG))
            .text_color(ui_color(INK))
            .child(bar)
            .child(canvas)
            .child(self.workbench_status(cx))
    }
}
fn launch(project: Project, initial: Option<(Task<vulpin::Result<File>>, Instant)>, cx: &mut App) {
    let now = Instant::now();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1180.), px(760.)),
            cx,
        ))),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |w, cx| {
        w.set_window_title(&format!("{} — Vulpin", name(&project.0)));
        let view = cx.new(|cx| Studio::new(project, w, cx));
        if let Some((task, start)) = initial {
            view.update(cx, |s, cx| {
                #[cfg(feature = "retention-bench")]
                retention::start(s, w, cx);
                s.open_initial(task, start, w, cx)
            });
        }
        eprintln!("vulpin: window model ready in {:?}", now.elapsed());
        view
    })
    .detach_and_log_err(cx);
}
fn main() {
    let start = Instant::now();
    let mut args = std::env::args_os().skip(1);
    let p = args.next().unwrap_or_else(|| ".".into());
    let initial = args.next().map(PathBuf::from);
    let project = Project::open(p).unwrap_or_else(|e| {
        eprintln!("vulpin: {e}");
        std::process::exit(1)
    });
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    let initial = initial.map(|path| {
        let project = project.clone();
        let task = app
            .background_executor()
            .spawn(async move { project.read(&path) });
        (task, start)
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        preferences::init(cx);
        cx.activate(true);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        launch(project, initial, cx)
    });
}

#[cfg(all(test, feature = "ui-test"))]
mod workflow {
    use super::Panel;
    use super::{AppContext, Context, Path, Project, Studio, TestAppContext, base, px, size};
    use gpui_kit::point;
    use gpui_kit::test::TestWindowExt;

    #[gpui_kit::test]
    fn initial_file_mounts_during_window_build(cx: &mut TestAppContext) {
        use super::{Instant, Task};

        let root = tempfile::tempdir().unwrap();
        let path = Path::new("Trail.kt");
        let text = "data class Trail(val name: String)\n";
        std::fs::write(root.path().join(path), text).unwrap();
        let project = Project::open(root.path()).unwrap();
        let read = Task::ready(project.read(path));
        cx.update(gpui_kit::init);
        cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let view = cx.new(|cx| Studio::new(project, w, cx));
                view.update(cx, |studio, cx| {
                    studio.open_initial(read, Instant::now(), w, cx);
                    assert_eq!(studio.tabs.len(), 1);
                    assert_eq!(studio.tabs[studio.active].buffer.path(), path);
                    assert_eq!(studio.tabs[studio.active].state.read(cx).value(), text);
                });
                base::Root::new(view, w, cx)
            },
        );
    }

    #[gpui_kit::test]
    fn file_dialogs_preserve_the_workspace_and_existing_files(cx: &mut TestAppContext) {
        use std::{fs, path::PathBuf};

        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("Trails");
        let second = root.path().join("Second Project");
        let outside = root.path().join("Outside.kt");
        let source = Path::new("src/Trail.kt");
        let new = Path::new("src/Route.kt");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir(&second).unwrap();
        fs::write(project.join(source), "class Trail\n").unwrap();
        let workspace = Project::open(&project).unwrap();
        let second = Project::open(second).unwrap().0;
        let project = workspace.0.clone();
        cx.update(gpui_kit::init);
        let mut opened = None;
        let window = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let studio = cx.new(|cx| Studio::new(workspace, w, cx));
                opened = Some(studio.clone());
                base::Root::new(studio, w, cx)
            },
        );
        let studio = opened.unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            studio.update(cx, |s, cx| s.open(source.into(), w, cx));
        })
        .unwrap();
        cx.run_until_parked();

        for selection in [
            None,
            Some(outside.clone()),
            Some(project.join(source)),
            Some(project.join(new)),
        ] {
            cx.update_window(window.into(), |_, w, cx| {
                studio.update(cx, |s, cx| {
                    s.new_file(w, cx);
                    s.choose(cx);
                });
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
            assert!(!cx.did_prompt_for_paths());
            let expected_status = match selection.as_deref() {
                None => Some(source.to_str().unwrap()),
                Some(path) if path == outside => Some("Choose a location inside this project"),
                Some(path) if path == project.join(source) => Some("src/Trail.kt already exists"),
                _ => None,
            };
            cx.simulate_new_path_selection(|directory| {
                assert_eq!(directory, project.join("src"));
                selection
            });
            cx.run_until_parked();
            if let Some(status) = expected_status {
                cx.update(|cx| assert_eq!(studio.read(cx).status, status));
            }
        }
        assert!(!outside.exists());
        assert_eq!(
            fs::read_to_string(project.join(source)).unwrap(),
            "class Trail\n"
        );
        assert_eq!(fs::read_to_string(project.join(new)).unwrap(), "");
        cx.update(|cx| {
            let state = studio.read(cx);
            assert_eq!(state.tabs[state.active].buffer.path(), new);
        });

        for selection in [None, Some(second)] {
            let expected_windows = if selection.is_some() { 2 } else { 1 };
            cx.update(|cx| studio.update(cx, |s, cx| s.choose(cx)));
            assert!(cx.did_prompt_for_paths());
            cx.simulate_path_prompt_response(|options| {
                assert!(options.directories && !options.files && !options.multiple);
                selection.map(|path: PathBuf| vec![path])
            });
            cx.run_until_parked();
            cx.update(|cx| {
                assert_eq!(cx.windows().len(), expected_windows);
                let state = studio.read(cx);
                assert_eq!(state.project.0, project);
                assert_eq!(state.tabs[state.active].buffer.path(), new);
            });
        }
    }

    #[gpui_kit::test]
    fn git_and_panel_workflow(cx: &mut TestAppContext) {
        use std::{fs, process::Command};
        let root = std::env::temp_dir().join(format!("vulpin-git-window-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let mut cmd = Command::new("git");
            for (key, _) in std::env::vars_os() {
                if key.as_encoded_bytes().starts_with(b"GIT_") {
                    cmd.env_remove(key);
                }
            }
            let result = cmd
                .current_dir(&root)
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "user.email=vulpin@example.invalid",
                    "-c",
                    "user.name=Vulpin",
                ])
                .args(args)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            result.stdout
        };
        git(&["init", "-b", "main"]);
        fs::write(root.join("Loop.kt"), "val n = 1\n").unwrap();
        git(&["add", "Loop.kt"]);
        git(&["commit", "-m", "base"]);
        fs::write(root.join("Loop.kt"), "val n = 2\n").unwrap();
        let p = Project::open(&root).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let s = cx.new(|cx| Studio::new(p, w, cx));
                view = Some(s.clone());
                base::Root::new(s, w, cx)
            },
        );
        let v = view.unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(!v.read(cx).show_project);
            w.click("tools-files", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("row", 0usize), cx);
            w.click("tools-git", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(v.read(cx).show_project);
            assert!(v.read(cx).changes.visible);
            let viewport = w.viewport_size();
            let project = v.read(cx).project_width(viewport);
            let divider = viewport.width - v.read(cx).tool_width(viewport, project);
            w.drag(
                point(divider + px(2.), px(290.)),
                point(divider - px(35.), px(290.)),
                cx,
            );
            let grown = v.read(cx).tool_width(viewport, project);
            assert!(grown > viewport.width - divider);
            assert_eq!(project, px(238.));
            use gpui_kit::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent};
            w.render_frame(cx);
            let start = point(viewport.width - grown + px(2.), px(290.));
            w.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: start,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.render_frame(cx);
            w.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: point(start.x + px(20.), start.y),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            assert!(v.read(cx).tool_width(viewport, project) < grown);
            w.click(("file-diff", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("Side by side", cx);
            w.click("Next hunk", cx);
            w.click("Unified", cx);
            w.click("History", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click(("revision", 0usize), cx);
            w.click("File diff", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("Side by side", cx);
            w.press("escape", cx);
            assert!(v.read(cx).inspection.is_none());
            w.click(("diff", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| w.click(("Stage hunk", 0usize), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(git(&["show", ":Loop.kt"]), b"val n = 2\n");
        cx.update_window(h.into(), |_, w, cx| {
            w.click("workbench-commands", cx);
            w.input("File Diff", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            w.click("Previous hunk", cx);
            w.click("‹ Back", cx);
        })
        .unwrap();
        cx.update_window(h.into(), |_, w, cx| w.click(("Unstage", 0usize), cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(git(&["show", ":Loop.kt"]), b"val n = 1\n");
        cx.update_window(h.into(), |_, w, cx| {
            let editor = v.read(cx).tabs[0].state.clone();
            w.click(("input", editor.entity_id()), cx);
            w.input("x", cx);
            assert!(editor.read(cx).value().contains('x'));
            w.click(("Stage", 0usize), cx);
            assert!(v.read(cx).status.contains("Save edits"));
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(git(&["show", ":Loop.kt"]), b"val n = 1\n");
        fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn edit_switch_save_and_guard(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("vulpin-window-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let p = Project::open(&root).unwrap();
        for file in ["A.kt", "B.kts"] {
            p.create(Path::new(file), false).unwrap()
        }
        cx.update(gpui_kit::init);
        let mut view = None;
        let h = cx.open_window(
            size(px(1180.), px(760.)),
            |w, cx: &mut Context<base::Root>| {
                let s = cx.new(|cx| Studio::new(p.clone(), w, cx));
                view = Some(s.clone());
                base::Root::new(s, w, cx)
            },
        );
        let v = view.unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(!v.read(cx).show_project);
            w.click("tools-files", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(v.read(cx).folders[Path::new("")].len(), 2);
            w.drag(point(px(236.), px(160.)), point(px(335.), px(160.)), cx);
            assert_eq!(
                v.read(cx).panels.extent(Panel::Project, w.viewport_size()),
                px(335.)
            );
            w.click(("row", 0usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let editor = v.read(cx).tabs[0].state.clone();
            assert_eq!(editor.read(cx).language_name(), "kotlin");
            w.click(("input", editor.entity_id()), cx);
            w.input("val vulpin = 42", cx);
            assert_eq!(editor.read(cx).value(), "val vulpin = 42");
            w.click("workbench-commands", cx);
            w.input("Split Editor", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(v.read(cx).picker.is_some());
            w.press("escape", cx);
            w.click(("row", 1usize), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert_eq!(v.read(cx).active, 1);
            assert_eq!(v.read(cx).split.as_ref().unwrap().other, Some(0));
            let first = v.read(cx).tabs[0].state.entity_id();
            let second = v.read(cx).tabs[1].state.entity_id();
            w.click(("input", first), cx);
            assert_eq!(v.read(cx).active, 0);
            w.click(("input", second), cx);
            assert_eq!(v.read(cx).active, 1);
            w.input("second", cx);
            w.click("workbench-commands", cx);
            w.input("Unsplit Editor", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            assert!(v.read(cx).split.is_none());
            w.click("workbench-commands", cx);
            w.input("Split Editor", cx);
            w.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, w, cx| {
            let first = v.read(cx).tabs[0].state.entity_id();
            w.click(("tab", 0usize), cx);
            assert_eq!(v.read(cx).tabs[1].state.read(cx).value(), "second");
            assert_eq!(v.read(cx).tabs[0].state.entity_id(), first);
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-w"
                } else {
                    "ctrl-w"
                },
                cx,
            );
            assert!(v.read(cx).confirm);
            assert_eq!(v.read(cx).tabs.len(), 2);
            w.click("Save file", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(p.read(Path::new("A.kt")).unwrap().saved, "val vulpin = 42");
        cx.update(|cx| assert!(!v.read(cx).tabs[0].buffer.dirty()));
        cx.update_window(h.into(), |_, w, cx| {
            let editor = v.read(cx).tabs[0].state.clone();
            w.click(("input", editor.entity_id()), cx);
            w.input("x", cx);
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-s"
                } else {
                    "ctrl-s"
                },
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            let tab = &v.read(cx).tabs[0];
            assert!(tab.state.read(cx).value().contains("x"));
            assert_eq!(
                tab.state.read(cx).value().to_string(),
                p.read(Path::new("A.kt")).unwrap().saved
            );
            assert!(!tab.buffer.dirty());
        });
        let weak = cx.update(|cx| v.read(cx).tabs[0].state.downgrade());
        cx.update_window(h.into(), |_, w, cx| {
            w.press(
                if cfg!(target_os = "macos") {
                    "cmd-w"
                } else {
                    "ctrl-w"
                },
                cx,
            );
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(weak.upgrade().is_none(), "closed tab still owns its editor");
        cx.update(|cx| {
            let studio = v.read(cx);
            assert!(studio.split.is_none());
            assert_eq!(studio.tabs[studio.active].state.read(cx).value(), "second");
            assert!(studio.tabs[studio.active].buffer.dirty());
        });
        std::fs::remove_dir_all(root).unwrap();
    }
}
