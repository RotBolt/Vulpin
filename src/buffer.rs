//! Revision and save bookkeeping. The editor owns the live text.

use crate::{File, Project, Result};
use std::{
    io,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_BUFFER: AtomicU64 = AtomicU64::new(0);

/// Process-local identity for an exact state of one open buffer. Reopening
/// the same path, even in the same project, invalidates earlier proposals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    instance: u64,
    generation: u64,
}

pub struct Buffer {
    file: File,
    revision: Revision,
    dirty: bool,
    pending: Option<Revision>,
}

#[must_use = "execute the write and return its completion to the originating buffer"]
pub struct Save {
    file: File,
    revision: Revision,
    text: String,
}

#[must_use = "finish the save even when the write failed"]
pub struct Completion {
    file: File,
    revision: Revision,
    result: Result<()>,
}

impl Save {
    /// Run off the UI thread against the originating project.
    pub fn write(mut self, project: &Project) -> Completion {
        let result = project.save(&mut self.file, self.text);
        Completion {
            file: self.file,
            revision: self.revision,
            result,
        }
    }
}

impl Buffer {
    pub fn new(file: File) -> Self {
        Self {
            file,
            revision: Revision {
                instance: NEXT_BUFFER.fetch_add(1, Ordering::Relaxed),
                generation: 0,
            },
            dirty: false,
            pending: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    pub fn revision(&self) -> Revision {
        self.revision
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// A save owns the snapshot until its completion returns it.
    pub fn saved_text(&self) -> Option<&str> {
        (!self.saving()).then_some(self.file.saved.as_str())
    }

    /// Input notifications can arrive after a save captured the same edit.
    /// Keep the generation for proposal checks even when the bytes match.
    pub fn reconcile(&mut self, live: &str) {
        if !self.saving() {
            self.dirty = self.file.saved != live;
        }
    }

    pub fn saving(&self) -> bool {
        self.pending.is_some()
    }

    /// Report each editor change without collecting the text.
    pub fn changed(&mut self) {
        self.revision.generation += 1;
        self.dirty = true;
    }

    /// Apply a reviewed edit synchronously on the owner of the live text.
    /// The callback must leave the text intact on error. A successful edit
    /// records its own change, so the caller needn't call `changed` again.
    pub fn apply_edit(
        &mut self,
        expected: Revision,
        edit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if expected != self.revision {
            return Err(io::Error::other("Buffer changed. Review a fresh proposal."));
        }
        edit()?;
        self.changed();
        Ok(())
    }

    /// Capture the current editor snapshot. Ignore concurrent requests.
    /// A no-op save reconciles edits undone back to the saved text.
    pub fn begin_save(&mut self, text: String) -> Option<Save> {
        if self.saving() {
            return None;
        }
        self.dirty = text != self.file.saved;
        if !self.dirty {
            return None;
        }
        self.pending = Some(self.revision);
        // Lend the last disk snapshot to the single writer. Project::save
        // returns it unchanged on failure, so either result restores it.
        Some(Save {
            file: File {
                path: self.file.path.clone(),
                saved: std::mem::take(&mut self.file.saved),
            },
            revision: self.revision,
            text,
        })
    }

    pub fn expects(&self, done: &Completion) -> bool {
        self.pending == Some(done.revision)
    }

    pub fn finish_save(&mut self, done: Completion) -> Result<()> {
        if !self.expects(&done) {
            return Err(io::Error::other("Save belongs to another buffer"));
        }
        self.pending = None;
        self.file = done.file;
        self.dirty = done.result.is_err() || self.revision != done.revision;
        done.result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(test: impl FnOnce(&Project, &mut Buffer)) {
        let root = std::env::temp_dir().join(format!(
            "vulpin-buffer-{}-{}",
            std::process::id(),
            crate::TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let project = Project::open(&root).unwrap();
        let path = Path::new("Main.kt");
        fs::write(root.join(path), "original").unwrap();
        test(&project, &mut Buffer::new(project.read(path).unwrap()));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn later_edits_stay_dirty_and_next_save_checks_new_snapshot() {
        fixture(|project, buffer| {
            buffer.changed();
            let first = buffer.begin_save("one".into()).unwrap();
            buffer.changed();
            assert!(buffer.saving());
            assert!(buffer.begin_save("two".into()).is_none());
            buffer.finish_save(first.write(project)).unwrap();
            assert!(!buffer.saving());
            assert!(buffer.dirty());
            assert_eq!(project.read(buffer.path()).unwrap().saved, "one");
            let next = buffer.begin_save("two".into()).unwrap();
            buffer.finish_save(next.write(project)).unwrap();
            assert!(!buffer.dirty());
            assert_eq!(project.read(buffer.path()).unwrap().saved, "two");
        });
    }

    #[test]
    fn conflict_retains_original_snapshot_for_retry() {
        fixture(|project, buffer| {
            buffer.changed();
            let file = project.0.join(buffer.path());
            fs::write(&file, "external").unwrap();
            for _ in 0..2 {
                let request = buffer.begin_save("mine".into()).unwrap();
                assert!(buffer.finish_save(request.write(project)).is_err());
                assert!(!buffer.saving());
                assert!(buffer.dirty());
                assert_eq!(fs::read_to_string(&file).unwrap(), "external");
            }
            fs::write(&file, "original").unwrap();
            let retry = buffer.begin_save("mine".into()).unwrap();
            buffer.finish_save(retry.write(project)).unwrap();
            assert_eq!(fs::read_to_string(file).unwrap(), "mine");
            assert!(!buffer.dirty());
        });
    }

    #[test]
    fn undo_during_write_needs_a_fresh_save_check() {
        fixture(|project, buffer| {
            buffer.changed();
            let done = buffer.begin_save("one".into()).unwrap().write(project);
            buffer.changed();
            buffer.changed();
            buffer.finish_save(done).unwrap();
            assert!(buffer.dirty());
            assert!(buffer.begin_save("one".into()).is_none());
            assert!(!buffer.dirty());
        });
    }

    #[test]
    fn changed_and_reopened_buffers_reject_old_edits() {
        fixture(|project, buffer| {
            let mut text = String::from("val x = 1");
            buffer.changed();
            let reviewed = buffer.revision();
            text.push('0');
            buffer.changed();
            let replace = || {
                text.replace_range(8..9, "2");
                Ok(())
            };
            assert!(buffer.apply_edit(reviewed, replace).is_err());
            assert_eq!(text, "val x = 10");
            let current = buffer.revision();
            buffer
                .apply_edit(current, || {
                    text.replace_range(8..10, "2");
                    Ok(())
                })
                .unwrap();
            assert_eq!(text, "val x = 2");
            assert!(buffer.apply_edit(current, || panic!()).is_err());

            let mut reopened = Buffer::new(project.read(buffer.path()).unwrap());
            reopened.changed();
            assert!(reopened.apply_edit(reviewed, || panic!()).is_err());
        });
    }

    #[test]
    fn concurrent_windows_route_completions_by_instance_even_at_same_generation() {
        fixture(|project, first| {
            let mut second = Buffer::new(project.read(first.path()).unwrap());
            first.changed();
            second.changed();
            let a = first.begin_save("first".into()).unwrap();
            let b = second.begin_save("second".into()).unwrap();
            let done = a.write(project);
            assert!(!second.expects(&done));
            first.finish_save(done).unwrap();
            assert!(!first.dirty());

            let conflict = b.write(project);
            assert!(second.expects(&conflict));
            assert!(second.finish_save(conflict).is_err());
            assert!(second.dirty());
            assert_eq!(project.read(first.path()).unwrap().saved, "first");
        });
    }
}
