use super::*;
use std::sync::Mutex;
use vulpin::build::PreviewSession;

#[derive(Default)]
pub(super) struct Preview {
    pub(super) image: Option<Arc<RenderImage>>,
    pub(super) stale: bool,
    pub(super) status: String,
    pub(super) auto: bool,
    session: Arc<Mutex<PreviewSession>>,
    refresh: Option<Task<()>>,
}

impl Studio {
    pub(crate) fn show_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Preview, w, cx);
    }

    pub(crate) fn preview_changed(&mut self) {
        self.builds.preview.stale = true;
    }

    pub(crate) fn clear_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.builds.preview.replace(None, w, cx);
    }

    pub(super) fn render_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.builds.preview.refresh = None;
        self.start_preview(w, cx);
    }

    fn start_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.run_job(
            Job::Preview(self.builds.preview.session.clone(), cx.svg_renderer()),
            w,
            cx,
        );
    }

    pub(super) fn toggle_preview_auto(&mut self, cx: &mut Context<Self>) {
        let preview = &mut self.builds.preview;
        preview.auto = !preview.auto;
        if !preview.auto {
            preview.refresh = None;
        }
        cx.notify();
    }

    pub(crate) fn preview_saved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.builds.preview.auto || !self.builds.visible || self.builds.page != Page::Preview {
            return;
        }
        self.builds.preview.refresh = Some(cx.spawn_in(w, async move |me, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                let check = me.update_in(cx, |s, w, cx| {
                    if !s.builds.preview.auto || !s.builds.visible || s.builds.page != Page::Preview
                    {
                        return true;
                    }
                    if s.builds.busy() {
                        return false;
                    }
                    s.start_preview(w, cx);
                    true
                });
                if !matches!(check, Ok(false)) {
                    break;
                }
            }
        }));
    }
}

impl Preview {
    pub(super) fn begin(&mut self) {
        self.stale = false;
        self.status = "Rendering Compose…".into();
    }

    pub(super) fn replace(
        &mut self,
        frame: Option<Arc<RenderImage>>,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        if let Some(old) = std::mem::replace(&mut self.image, frame) {
            cx.drop_image(old, Some(w));
        }
    }

    pub(super) fn render(&self) -> Div {
        let mut panel = div().size_full().flex().flex_col().gap_2().p_3();
        if let Some(image) = &self.image {
            if self.stale {
                panel = panel.child(
                    div()
                        .text_color(ui_color(DIM))
                        .child("Previous frame · save and refresh"),
                );
            }
            return panel.child(
                img(image.clone())
                    .min_h_0()
                    .flex_1()
                    .w_full()
                    .object_fit(ObjectFit::Contain),
            );
        }
        panel.child("Render a frame from a trusted project's Compose preview task.")
    }
}
