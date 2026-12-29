use super::Studio;
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::{
    App, Axis, Context, DragMoveEvent, Empty, MouseButton, MouseUpEvent, Pixels, Point, Size,
    Window, base::InteractiveElementExt, font, prelude::*, px,
};

pub(super) const STATUS_HEIGHT: Pixels = px(32.);
pub(super) const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};
pub(super) const LINE: Pixels = px(17.);
pub(super) const FONT: Pixels = px(13.);

#[derive(Clone, Copy)]
pub(super) enum Panel {
    Project,
    Git,
    Terminal,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Panel {
    pub(super) fn handle(self, cx: &Context<Studio>) -> impl IntoElement {
        let (id, axis, edge) = match self {
            Self::Project | Self::Git => ("sidebar-edge", Axis::Horizontal, HandleEdge::Trailing),
            Self::Terminal => ("terminal-edge", Axis::Vertical, HandleEdge::Leading),
        };
        resize_handle(id, axis)
            .inside(edge)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui_kit::MouseDownEvent, _, _| {
                    s.panels.grab = Some((self, e.position));
                }),
            )
            .on_mouse_up_out(MouseButton::Left, cx.listener(Studio::release_panel))
            .capture_any_mouse_up(cx.listener(Studio::release_panel))
            .on_drag(self, |panel, _, _, cx| cx.new(|_| *panel))
            .on_double_click(cx.listener(move |s, _, _, cx| {
                s.panels.set(self, Panels::default().preferred(self));
                cx.notify();
            }))
    }
}

pub(super) struct Panels {
    grab: Option<(Panel, Point<Pixels>)>,
    project: Pixels,
    git: Pixels,
    terminal: Pixels,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            grab: None,
            project: px(238.),
            git: px(306.),
            terminal: px(228.),
        }
    }
}

impl Panels {
    fn preferred(&self, panel: Panel) -> Pixels {
        match panel {
            Panel::Project => self.project,
            Panel::Git => self.git,
            Panel::Terminal => self.terminal,
        }
    }

    fn set(&mut self, panel: Panel, value: Pixels) {
        match panel {
            Panel::Project => self.project = value,
            Panel::Git => self.git = value,
            Panel::Terminal => self.terminal = value,
        }
    }

    // Leave space for the editor. A smaller viewport only constrains the
    // rendered size, so restoring a window also restores the user's layout.
    fn bounded(panel: Panel, value: Pixels, viewport: Size<Pixels>) -> Pixels {
        let (min, max) = match panel {
            Panel::Project => (px(156.), viewport.width - px(320.)),
            Panel::Git => (px(224.), viewport.width - px(320.)),
            Panel::Terminal => (px(100.), viewport.height - STATUS_HEIGHT - px(210.)),
        };
        value.max(min).min(max.max(px(0.)))
    }

    pub(super) fn extent(&self, panel: Panel, viewport: Size<Pixels>) -> Pixels {
        Self::bounded(panel, self.preferred(panel), viewport)
    }
}

impl Studio {
    // A quick drag can deliver the entire movement in the final mouse-up.
    fn release_panel(&mut self, event: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left
            && let Some((panel, start)) = self.panels.grab.take()
            && (event.position - start).magnitude() > 2.
        {
            self.resize_panel(panel, event.position, w, cx);
        }
    }

    pub(super) fn step_panel(&mut self, key: &str, w: &Window, cx: &mut Context<Self>) {
        let panel = match key {
            "up" | "down" => Panel::Terminal,
            _ if self.changes.visible => Panel::Git,
            _ => Panel::Project,
        };
        let viewport = w.viewport_size();
        let delta = if matches!(key, "up" | "right") {
            px(32.)
        } else {
            px(-32.)
        };
        let extent = self.panels.extent(panel, viewport) + delta;
        self.panels
            .set(panel, Panels::bounded(panel, extent, viewport));
        cx.notify();
    }

    pub(super) fn drag_panel(
        &mut self,
        event: &DragMoveEvent<Panel>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resize_panel(*event.drag(cx), event.event.position, w, cx);
    }

    fn resize_panel(
        &mut self,
        panel: Panel,
        pointer: Point<Pixels>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let view = w.viewport_size();
        let size = match panel {
            Panel::Project | Panel::Git => pointer.x,
            Panel::Terminal => view.height - STATUS_HEIGHT - pointer.y,
        };
        self.panels.set(panel, Panels::bounded(panel, size, view));
        cx.notify();
    }
}

pub(super) fn grid(width: Pixels, height: Pixels, cx: &App) -> (u16, u16) {
    let fonts = cx.text_system();
    let font_id = fonts.resolve_font(&font(MONO));
    let cell = fonts
        .advance(font_id, FONT, '0')
        .map_or(px(8.), |s| s.width)
        .max(px(1.));
    // Header, horizontal insets, and room for the insertion cursor.
    (
        ((height - px(32.)) / LINE) as u16,
        ((width - px(28.)) / cell) as u16,
    )
}

#[cfg(test)]
#[test]
fn smaller_windows_preserve_preferences_and_editor_space() {
    use gpui_kit::size;
    let panels = Panels::default();
    let small = size(px(530.), px(400.));
    assert_eq!(panels.extent(Panel::Git, small), px(210.));
    assert_eq!(panels.extent(Panel::Terminal, small), px(158.));
    assert_eq!(
        panels.extent(Panel::Git, size(px(900.), px(730.))),
        px(306.)
    );
}
