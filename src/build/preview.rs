//! The project's explicitly configured preview task renders one PNG.
mod session;
pub use session::PreviewSession;

use super::{BuildEvent, BuildResult};
use crate::{Project, err};
use std::{
    ffi::OsString,
    fs,
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_PNG: u64 = 4 * 1024 * 1024;
const MAX_SIDE: u32 = 2048;

impl Project {
    pub fn render_compose_preview(
        &self,
        cancel: &AtomicBool,
        emit: impl FnMut(BuildEvent),
    ) -> io::Result<(BuildResult, Option<Vec<u8>>)> {
        let scratch = tempfile::Builder::new()
            .prefix("vulpin-preview-")
            .tempdir()?;
        let frame = scratch.path().join("frame.png");
        let (task, property) = if self.declares_root_gradle_task("vulpinComposePreview") {
            (":vulpinComposePreview", "-Dvulpin.preview.output=")
        } else {
            (":strandComposePreview", "-Dstrand.preview.output=")
        };
        let mut output = OsString::from(property);
        output.push(&frame);
        let result = self.run_gradle_args(&[&output, task.as_ref()], cancel, emit)?;
        if !result.success || cancel.load(Ordering::Acquire) {
            return Ok((result, None));
        }
        read_png(&frame).map(|png| (result, Some(png)))
    }
}

fn read_png(frame: &std::path::Path) -> io::Result<Vec<u8>> {
    if !frame
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_PNG)
    {
        return Err(err("Preview task must write a regular PNG up to 4 MiB"));
    }
    let mut png = Vec::new();
    fs::File::open(frame)?
        .take(MAX_PNG + 1)
        .read_to_end(&mut png)?;
    if png.len() as u64 > MAX_PNG
        || png.len() < 24
        || &png[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"
        || png[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|n| !(1..=MAX_SIDE).contains(&u32::from_be_bytes(*n)))
    {
        return Err(err("Preview output must be a PNG up to 2048 × 2048"));
    }
    Ok(png)
}
