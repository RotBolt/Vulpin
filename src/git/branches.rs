//! Local branch operations. Call on a worker after guarding live editor buffers.
use super::{MAX_BYTES, MAX_CHANGES, private_dir, read_git, worktree};
use std::{fs, io, path::Path, process::Stdio};

/// Return exact local names, without shortening ambiguous refnames against tags.
pub fn list(root: &Path) -> io::Result<Vec<String>> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    let output = read_git(
        worktree(&root).args([
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname:strip=2)",
            "refs/heads/",
        ]),
        MAX_BYTES,
        "branch list",
    )?;
    let names = std::str::from_utf8(&output)
        .map_err(|_| io::Error::other("Local branch names must be UTF-8"))?;
    if names.lines().count() > MAX_CHANGES {
        return Err(io::Error::other("Too many local branches"));
    }
    Ok(names.lines().map(str::to_owned).collect())
}

pub(super) fn validate_name(root: &Path, name: &str) -> io::Result<()> {
    // Check a full ref to avoid Git expanding previous-checkout syntax (@{-1}).
    if matches!(name, "" | "HEAD" | "@")
        || name.starts_with('-')
        || name.starts_with("refs/")
        || name.contains('\0')
        || !worktree(root)
            .arg("check-ref-format")
            .arg(format!("refs/heads/{name}"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success()
    {
        return Err(io::Error::other("Enter a valid local branch name"));
    }
    Ok(())
}

/// Check the private Git directory, since a linked checkout has its own state.
pub(super) fn ensure_idle(dir: &Path) -> io::Result<()> {
    for marker in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "REBASE_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_START",
    ] {
        match fs::symlink_metadata(dir.join(marker)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(io::Error::other("Finish the current Git operation first")),
        }
    }
    Ok(())
}

pub(super) fn ensure_visible_paths(path: &Path) -> io::Result<()> {
    // Git status can omit edits to paths marked skip-worktree or
    // assume-unchanged. Require full visibility before changing checkouts.
    let entries = read_git(
        worktree(path).args(["ls-files", "-v", "-z"]),
        MAX_BYTES,
        "ls-files",
    )?;
    if entries
        .split(|b| *b == 0)
        .any(|e| !e.is_empty() && !e.starts_with(b"H "))
    {
        return Err(io::Error::other(
            "Cannot verify all tracked paths in this worktree",
        ));
    }
    Ok(())
}

/// Switch to a local branch or create one at HEAD. Never reset an existing
/// branch, automatically track a remote, or overwrite an ignored file.
pub fn switch(root: &Path, name: &str, create: bool) -> io::Result<()> {
    let root = root.canonicalize()?;
    let dir = private_dir(&root)?;
    validate_name(&root, name)?;
    ensure_idle(&dir)?;
    if create {
        if !worktree(&root)
            .args(["rev-parse", "--verify", "--quiet", "HEAD"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?
            .success()
        {
            return Err(io::Error::other(
                "Make an initial commit before creating a branch",
            ));
        }
    } else if !list(&root)?.iter().any(|branch| branch == name) {
        return Err(io::Error::other(
            "Local branch not found. Refresh and review.",
        ));
    }
    ensure_visible_paths(&root)?;
    let dirty = read_git(
        worktree(&root).args([
            "status",
            "--porcelain=v2",
            "-z",
            "--no-branch",
            "--no-show-stash",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ]),
        MAX_BYTES,
        "status",
    )?;
    if !dirty.is_empty() {
        return Err(io::Error::other(
            "Commit or stash all changes, including untracked files, before switching",
        ));
    }
    let mut cmd = worktree(&root);
    cmd.args([
        "switch",
        "--no-guess",
        "--no-overwrite-ignore",
        "--no-recurse-submodules",
    ]);
    if create {
        cmd.args(["--no-track", "--create", name]);
    } else {
        cmd.args(["--", name]);
    }
    let result = cmd.stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if !result.success() {
        return Err(io::Error::other(format!(
            "Git switch failed ({result}). Check the branch, worktrees and local files."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{status, tests::Repo};

    #[test]
    fn local_branch_round_trip_keeps_original_tips() {
        let repo = Repo::new();
        assert!(list(&repo.0).unwrap().is_empty());
        assert!(switch(&repo.0, "empty", true).is_err());
        repo.commit("base");
        repo.run(&["tag", "main"]);
        repo.run(&["update-ref", "refs/remotes/origin/remote", "HEAD"]);
        switch(&repo.0, "feature/α", true).unwrap();
        repo.commit("branch");
        assert!(switch(&repo.0, "main", true).is_err());
        assert!(switch(&repo.0, "remote", false).is_err());
        assert_eq!(list(&repo.0).unwrap(), ["feature/α", "main"]);
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "feature/α");
        switch(&repo.0, "main", false).unwrap();
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"base");
        switch(&repo.0, "feature/α", false).unwrap();
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"branch");
    }

    #[test]
    fn rejects_shorthand_options_nested_directories_and_in_progress_operations() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["checkout", "-b", "dev"]);
        for name in [
            "",
            " ",
            "../other",
            "-",
            "-f",
            "@",
            "@{-1}",
            "HEAD",
            "a\0b",
            "refs/heads/main",
        ] {
            assert!(switch(&repo.0, name, true).is_err());
            assert!(switch(&repo.0, name, false).is_err());
        }
        let sub = repo.0.join("src");
        fs::create_dir(&sub).unwrap();
        assert!(list(&sub).is_err());
        assert!(switch(&sub, "main", false).is_err());
        let marker = repo.0.join(".git/MERGE_HEAD");
        fs::write(&marker, "in progress").unwrap();
        assert!(switch(&repo.0, "main", false).is_err());
        assert!(switch(&repo.0, "other", true).is_err());
        assert_eq!(fs::read(marker).unwrap(), b"in progress");
        assert_eq!(list(&repo.0).unwrap(), ["dev", "main"]);
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "dev");
    }

    #[test]
    fn dirty_index_disk_and_untracked_files_block_switch_and_create() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["branch", "other"]);
        repo.run(&["config", "status.showUntrackedFiles", "no"]);
        let check = || {
            assert!(switch(&repo.0, "other", false).is_err());
            assert!(switch(&repo.0, "new", true).is_err());
            assert_eq!(status(&repo.0).unwrap().unwrap().branch, "main");
            assert_eq!(list(&repo.0).unwrap(), ["main", "other"]);
        };
        let untracked = repo.0.join("new.kt");
        fs::write(&untracked, "new").unwrap();
        check();
        assert_eq!(fs::read(&untracked).unwrap(), b"new");
        fs::remove_file(untracked).unwrap();
        fs::write(repo.0.join("a.kt"), "edit").unwrap();
        check();
        repo.run(&["add", "a.kt"]);
        check();
        assert_eq!(repo.change("a.kt").xy, *b"M.");
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"edit");
        // A stash in the repository is not a change in this checkout.
        repo.run(&["stash", "push"]);
        repo.run(&["config", "status.showStash", "true"]);
        switch(&repo.0, "other", false).unwrap();
    }

    #[test]
    fn refuses_hidden_working_edits() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["branch", "other"]);
        repo.run(&["update-index", "--assume-unchanged", "a.kt"]);
        fs::write(repo.0.join("a.kt"), "local").unwrap();
        assert!(switch(&repo.0, "other", false).is_err());
        assert!(switch(&repo.0, "new", true).is_err());
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "main");
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"local");
    }

    #[test]
    fn preserves_ignored_files_on_target_collision() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["checkout", "-b", "tracks-cache"]);
        let cache = repo.0.join("local-cache");
        fs::write(&cache, "tracked").unwrap();
        repo.run(&["add", "-f", "local-cache"]);
        repo.run(&["commit", "-m", "track cache"]);
        repo.run(&["checkout", "main"]);
        fs::write(repo.0.join(".git/info/exclude"), "local-cache\n").unwrap();
        fs::write(&cache, "private").unwrap();
        switch(&repo.0, "new", true).unwrap();
        assert!(switch(&repo.0, "tracks-cache", false).is_err());
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "new");
        assert_eq!(fs::read(cache).unwrap(), b"private");
    }

    #[test]
    fn switch_respects_busy_branches_in_linked_worktrees() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["worktree", "add", "--detach", "linked"]);
        let linked = repo.0.join("linked");
        assert!(switch(&linked, "main", false).is_err());
        switch(&linked, "topic", true).unwrap();
        assert_eq!(status(&linked).unwrap().unwrap().branch, "topic");
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "main");
        assert_eq!(list(&linked).unwrap(), ["main", "topic"]);
    }
}
