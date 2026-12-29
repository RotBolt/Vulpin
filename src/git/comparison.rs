//! Saved and staged text comparisons, independent of the index-editing rules.
use super::*;

/// Default to the working comparison unless only the index has changed.
pub fn saved(root: &Path, file: &Path, staged: Option<bool>) -> io::Result<(bool, String)> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    let current = || {
        status(&root)?
            .and_then(|s| s.changes.into_iter().find(|c| c.path == file))
            .ok_or_else(|| io::Error::other("No saved Git changes for this file"))
    };
    // Match the literal path against Git's own list before reading anything.
    let change = current()?;
    let staged = staged.unwrap_or(change.staged() && !change.unstaged());
    if !change.ordinary || matches!(change.disk, Disk::Unsafe) || change.conflicted() {
        return Err(io::Error::other(
            "Review conflicts, links and submodules in Git",
        ));
    }
    if staged && !change.staged() {
        return Err(io::Error::other("No staged changes"));
    }
    if !staged && !change.unstaged() && !change.untracked() {
        return Err(io::Error::other("No unstaged changes"));
    }
    let patch = if change.untracked() {
        let text = crate::Project(root.clone()).read(file)?.saved;
        if text.len() > 128 * 1024 {
            return Err(io::Error::other("File too large for review"));
        }
        let mut patch = format!("new file\n@@ -0,0 +1,{} @@\n", text.lines().count());
        for line in text.split_inclusive('\n') {
            patch.push('+');
            patch.push_str(line);
        }
        if !text.is_empty() && !text.ends_with('\n') {
            patch.push_str("\n\\ No newline at end of file\n");
        }
        patch
    } else {
        let mut cmd = worktree(&root);
        cmd.env("LC_ALL", "C").args([
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-relative",
            "--find-renames",
            "--unified=3",
            "--src-prefix=a/",
            "--dst-prefix=b/",
        ]);
        if staged {
            cmd.arg("--cached");
        }
        cmd.arg("--").arg(file);
        if staged {
            cmd.args(&change.original_path);
        }
        let raw = read_git(&mut cmd, 128 * 1024, "file diff")?;
        String::from_utf8(raw).map_err(|_| io::Error::other("Review non-UTF-8 changes in Git"))?
    };
    let patch = validate(patch)?;
    if current()? != change {
        return Err(stale());
    }
    Ok((staged, patch))
}

pub(super) fn validate(patch: String) -> io::Result<String> {
    if patch.is_empty()
        || patch.contains('\0')
        || patch.len() > 128 * 1024
        || patch.lines().count() > 800
        || patch
            .lines()
            .any(|l| l.len() > 4096 || l.starts_with("Binary files "))
    {
        return Err(io::Error::other(
            "No supported text patch. Review large or binary changes in Git.",
        ));
    }
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repo;

    fn patch(root: &Path, file: &Path, staged: bool) -> io::Result<String> {
        saved(root, file, Some(staged)).map(|(_, text)| text)
    }

    #[test]
    fn separate_index_and_disk_even_when_the_same_line_changed() {
        let r = Repo::new();
        r.commit("base\n");
        fs::write(r.0.join("a.kt"), "stage\n").unwrap();
        r.run(&["add", "a.kt"]);
        fs::write(r.0.join("a.kt"), "live\n").unwrap();
        let file = Path::new("a.kt");
        assert!(patch(&r.0, file, true).unwrap().contains("-base\n+stage"));
        assert!(patch(&r.0, file, false).unwrap().contains("-stage\n+live"));
        assert_eq!(r.change("a.kt").xy, *b"MM");
        fs::remove_file(r.0.join(file)).unwrap();
        assert!(patch(&r.0, file, false).unwrap().contains("-stage"));
    }

    #[test]
    fn literal_untracked_text_only_and_bounded() {
        let r = Repo::new();
        let file = Path::new("*.kt");
        fs::write(r.0.join(file), "abc").unwrap();
        assert!(
            patch(&r.0, file, false)
                .unwrap()
                .contains("+abc\n\\ No newline")
        );
        assert!(patch(&r.0, file, true).is_err());
        assert!(patch(&r.0, Path::new("../a.kt"), false).is_err());
        fs::write(r.0.join(file), [0, 1]).unwrap();
        assert!(patch(&r.0, file, false).is_err());
        fs::write(r.0.join(file), "a\n".repeat(801)).unwrap();
        assert!(patch(&r.0, file, false).is_err());
    }
}
