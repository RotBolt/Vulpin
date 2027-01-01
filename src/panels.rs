use super::Studio;
use gpui_kit::component::resizable::{HandleEdge, resize_handle};
use gpui_kit::{
    App, Axis, Context, DragMoveEvent, Empty, MouseButton, MouseUpEvent, Pixels, Point,
    SharedString, Size, Window, base::InteractiveElementExt, font, prelude::*, px,
};

pub(super) const HEADER_HEIGHT: Pixels = px(44.);
pub(super) const STATUS_HEIGHT: Pixels = px(44.);
pub(super) const MIN_EDITOR_PANE: Pixels = px(200.);
pub(super) const MIN_SIDE_TOOL: Pixels = px(280.);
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
    Tool,
    ToolStack,
    Split,
    Review,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Panel {
    pub(super) fn handle(self, cx: &Context<Studio>) -> impl IntoElement {
        let (id, axis, edge) = match self {
            Self::Project => ("sidebar-edge", Axis::Horizontal, HandleEdge::Trailing),
            Self::Tool => ("tool-edge", Axis::Horizontal, HandleEdge::Leading),
            Self::ToolStack => ("tool-stack-edge", Axis::Vertical, HandleEdge::Leading),
            Self::Split => ("split-edge", Axis::Horizontal, HandleEdge::Trailing),
            Self::Review => ("review-edge", Axis::Horizontal, HandleEdge::Leading),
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
    tool: Pixels,
    tool_stack: Pixels,
    split: Pixels,
    review: Pixels,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            grab: None,
            project: px(238.),
            tool: px(0.),
            tool_stack: px(248.),
            split: px(0.),
            review: px(390.),
        }
    }
}

impl Panels {
    fn preferred(&self, panel: Panel) -> Pixels {
        match panel {
            Panel::Project => self.project,
            Panel::Tool => self.tool,
            Panel::ToolStack => self.tool_stack,
            Panel::Split => self.split,
            Panel::Review => self.review,
        }
    }

    fn set(&mut self, panel: Panel, value: Pixels) {
        match panel {
            Panel::Project => self.project = value,
            Panel::Tool => self.tool = value,
            Panel::ToolStack => self.tool_stack = value,
            Panel::Split => self.split = value,
            Panel::Review => self.review = value,
        }
    }

    // Leave space for the editor. A smaller viewport only constrains the
    // rendered size, so restoring a window also restores the user's layout.
    fn bounded(panel: Panel, value: Pixels, viewport: Size<Pixels>) -> Pixels {
        let (min, max) = match panel {
            Panel::Split => {
                let half = viewport.width * 0.5;
                let min = MIN_EDITOR_PANE.min(half);
                return if value == px(0.) {
                    half
                } else {
                    value.max(min).min(viewport.width - min)
                };
            }
            Panel::Project => (px(156.), viewport.width - px(320.)),
            Panel::Tool => {
                let min = MIN_SIDE_TOOL.min(viewport.width * 0.5);
                let desired = if value == px(0.) {
                    viewport.width * 0.48
                } else {
                    value
                };
                return desired.max(min).min(viewport.width - min);
            }
            Panel::Review => (px(302.), viewport.width - px(426.)),
            Panel::ToolStack => (
                px(130.),
                viewport.height - HEADER_HEIGHT - STATUS_HEIGHT - px(118.),
            ),
        };
        value.max(min).min(max.max(px(0.)))
    }

    pub(super) fn extent(&self, panel: Panel, viewport: Size<Pixels>) -> Pixels {
        Self::bounded(panel, self.preferred(panel), viewport)
    }

    pub(super) fn side_tool_width(&self, available: Pixels, split: bool) -> Pixels {
        let min = if split {
            MIN_EDITOR_PANE * 2. + MIN_SIDE_TOOL
        } else {
            px(640.)
        };
        if available < min {
            return px(0.);
        }
        Self::bound_side_tool(
            self.preferred(Panel::Tool),
            Size {
                width: available,
                height: px(0.),
            },
            split,
        )
    }

    fn bound_side_tool(value: Pixels, viewport: Size<Pixels>, split: bool) -> Pixels {
        let width = Self::bounded(Panel::Tool, value, viewport);
        if split {
            width.min((viewport.width - MIN_EDITOR_PANE * 2.).max(px(0.)))
        } else {
            width
        }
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
        let mut viewport = w.viewport_size();
        let sidebar = self.project_width(viewport);
        let panel = if matches!(key, "up" | "down") {
            Panel::ToolStack
        } else if self.tool_width(viewport, sidebar) > px(0.) {
            viewport.width -= sidebar;
            Panel::Tool
        } else {
            Panel::Project
        };
        let delta = if match panel {
            Panel::Tool => key == "left",
            _ => matches!(key, "up" | "right"),
        } {
            px(32.)
        } else {
            px(-32.)
        };
        let extent = if matches!(panel, Panel::Tool) {
            let width = self
                .panels
                .side_tool_width(viewport.width, self.split.is_some());
            Panels::bound_side_tool(width + delta, viewport, self.split.is_some())
        } else {
            Panels::bounded(panel, self.panels.extent(panel, viewport) + delta, viewport)
        };
        self.panels.set(panel, extent);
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
        let mut view = w.viewport_size();
        let sidebar = || {
            if self.show_project {
                self.panels.extent(Panel::Project, view)
            } else {
                px(0.)
            }
        };
        let size = match panel {
            Panel::Split => {
                let sidebar = sidebar();
                #[cfg(unix)]
                let review = self.review_width(view, sidebar);
                #[cfg(not(unix))]
                let review = px(0.);
                view.width -= sidebar + review + self.tool_width(view, sidebar);
                pointer.x - sidebar
            }
            Panel::Review => {
                let extent = view.width - pointer.x;
                view.width -= sidebar();
                extent
            }
            Panel::Project => pointer.x,
            Panel::Tool => {
                let extent = view.width - pointer.x;
                view.width -= sidebar();
                extent
            }
            Panel::ToolStack => view.height - STATUS_HEIGHT - pointer.y,
        };
        let extent = if matches!(panel, Panel::Tool) {
            Panels::bound_side_tool(size, view, self.split.is_some())
        } else {
            Panels::bounded(panel, size, view)
        };
        self.panels.set(panel, extent);
        cx.notify();
    }
}

pub(super) fn grid(width: Pixels, height: Pixels, family: SharedString, cx: &App) -> (u16, u16) {
    let fonts = cx.text_system();
    let font_id = fonts.resolve_font(&font(family));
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
    assert_eq!(panels.extent(Panel::Split, small), px(265.));
    assert_eq!(Panels::bounded(Panel::Split, px(700.), small), px(330.));
    assert_eq!(
        Panels::bounded(Panel::Split, px(210.), size(px(320.), px(500.))),
        px(160.)
    );
    assert_eq!(panels.extent(Panel::ToolStack, small), px(194.));
    assert_eq!(
        Panels::bounded(Panel::Tool, px(640.), size(px(750.), px(600.))),
        px(470.)
    );
    assert_eq!(
        panels.extent(Panel::Review, size(px(728.), px(600.))),
        px(302.)
    );
    assert_eq!(
        panels.extent(Panel::Review, size(px(1180.), px(760.))),
        px(390.)
    );
    assert_eq!(
        panels.extent(Panel::ToolStack, size(px(900.), px(730.))),
        px(248.)
    );
}
