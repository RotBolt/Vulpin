use super::*;

#[derive(Default)]
pub(super) struct Preview {
    pub(super) image: Option<Arc<RenderImage>>,
    pub(super) stale: bool,
    pub(super) status: String,
}

impl Studio {
    pub(crate) fn show_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_page(Page::Preview, w, cx);
    }

    pub(crate) fn preview_changed(&mut self) {
        self.builds.preview.stale = true;
    }

    pub(crate) fn clear_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.builds.preview.begin(w, cx);
    }

    pub(super) fn render_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.run_job(Job::Preview(cx.svg_renderer()), w, cx);
    }
}

impl Preview {
    pub(super) fn begin(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        if let Some(old) = self.image.take() {
            cx.drop_image(old, Some(w));
        }
        self.stale = false;
        self.status = "Rendering Compose…".into();
    }

    pub(super) fn render(&self) -> Div {
        let panel = div().size_full().flex().flex_col().gap_3().p_3();
        if self.stale && self.image.is_some() {
            return panel.child("Source changed. Save and render the preview again.");
        }
        if let Some(image) = &self.image {
            return panel.child(
                img(image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
        }
        panel.child("Render a Compose frame from the project's strandComposePreview Gradle task.")
    }
}
