//! Bind the reviewed staged diff to an immutable tree, parent and local branch.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    root: PathBuf,
    branch: String,
    parent: String,
    tree: String,
    patch: Arc<str>,
}

impl Review {
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn patch(&self) -> &str {
        &self.patch
    }
    pub fn tree(&self) -> &str {
        &self.tree
    }
}

fn line(command: &mut Command) -> io::Result<String> {
    let bytes = read_git(command, 4096, "commit review")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid())?;
    Ok(text.strip_suffix('\n').ok_or_else(invalid)?.to_owned())
}

fn snapshot(root: &Path, dir: &Path) -> io::Result<Review> {
    branches::ensure_idle(dir)?;
    let status = status(root)?.ok_or_else(stale)?;
    if status.changes.iter().any(Change::conflicted) {
        return Err(io::Error::other("Resolve conflicts before committing"));
    }
    let first = status
        .changes
        .iter()
        .find(|c| c.staged())
        .ok_or_else(|| io::Error::other("Stage a change before reviewing a commit"))?;
    if first.source.head == b"(detached)" {
        return Err(io::Error::other(
            "Switch to a local branch before committing",
        ));
    }
    let branch = String::from_utf8(first.source.head.clone()).map_err(|_| invalid())?;
    let parent = String::from_utf8(first.source.oid.clone()).map_err(|_| invalid())?;
    let temp = copy_index(dir)?;
    let mut command = worktree(root);
    let tree = line(
        command
            .env("GIT_INDEX_FILE", temp.0.join("index"))
            .arg("write-tree"),
    )?;
    // Diff the exact objects that commit-tree will use, even if HEAD moves
    // during review. Derive the empty tree ID in the repository's hash format.
    let base = if parent == "(initial)" {
        line(worktree(root).args(["hash-object", "-t", "tree", "--stdin"]))?
    } else {
        parent.clone()
    };
    let bytes = read_git(
        worktree(root).args([
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--no-relative",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--submodule=short",
            "--ignore-submodules=none",
            "--unified=3",
            &base,
            &tree,
            "--",
        ]),
        128 * 1024,
        "staged diff",
    )?;
    let patch = std::str::from_utf8(&bytes)
        .map_err(|_| io::Error::other("Review non-UTF-8 changes in Git"))?;
    if patch.is_empty()
        || patch.lines().count() > 800
        || patch
            .lines()
            .any(|l| l.len() > 4096 || l.starts_with("Binary files "))
    {
        return Err(io::Error::other("Review large or binary changes in Git"));
    }
    Ok(Review {
        root: root.to_owned(),
        branch,
        parent,
        tree,
        patch: patch.into(),
    })
}

pub fn review(root: &Path) -> io::Result<Review> {
    let root = root.canonicalize()?;
    let dir = private_dir(&root)?;
    let _lock = lock_index(&dir)?;
    snapshot(&root, &dir)
}

/// Git's plumbing does not run commit hooks. Decline repositories that need
/// them rather than silently bypassing their checks or modifying a reviewed tree.
fn check_policy(root: &Path) -> io::Result<()> {
    let hooks = root.join(line(worktree(root).args([
        "rev-parse",
        "--git-path",
        "hooks",
    ]))?);
    for hook in [
        "pre-commit",
        "prepare-commit-msg",
        "commit-msg",
        "post-commit",
    ] {
        match hooks.join(hook).metadata() {
            Ok(meta) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o111 == 0 {
                        continue;
                    }
                }
                return Err(io::Error::other(format!("Use Git to run the {hook} hook")));
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) => {}
            Err(e) => return Err(e),
        }
    }
    if line(worktree(root).args([
        "config",
        "--type=bool",
        "--default=false",
        "--get",
        "commit.gpgsign",
    ]))? != "false"
    {
        return Err(io::Error::other("Use Git to sign this commit"));
    }
    Ok(())
}

/// Publish exactly the reviewed tree to its original branch, conditional on
/// the expected old tip. Never rewrite the real index or working files.
pub fn commit(root: &Path, reviewed: &Review, message: &str) -> io::Result<String> {
    let message = message.trim();
    if message.is_empty() || message.len() > 4096 || message.contains('\0') {
        return Err(io::Error::other("Enter a commit message up to 4 KiB"));
    }
    let root = root.canonicalize()?;
    if root != reviewed.root {
        return Err(stale());
    }
    let dir = private_dir(&root)?;
    let _lock = lock_index(&dir)?;
    if &snapshot(&root, &dir)? != reviewed {
        return Err(io::Error::other(
            "Staged changes or branch changed. Review again.",
        ));
    }
    check_policy(&root)?;
    let mut command = worktree(&root);
    command.args(["commit-tree", &reviewed.tree]);
    let initial = reviewed.parent == "(initial)";
    if !initial {
        command.args(["-p", &reviewed.parent]);
    }
    let oid = line(command.args(["-m", message]))
        .map_err(|_| io::Error::other("Could not create commit. Check Git author and email."))?;
    let reference = format!("refs/heads/{}", reviewed.branch);
    if line(worktree(&root).args(["symbolic-ref", "HEAD"]))? != reference {
        return Err(stale());
    }
    let expected = if initial { "" } else { &reviewed.parent };
    let summary = format!("commit: {}", message.lines().next().unwrap_or_default());
    read_git(
        worktree(&root).args([
            "update-ref",
            "--no-deref",
            "-m",
            &summary,
            &reference,
            &oid,
            expected,
        ]),
        4096,
        "branch update",
    )?;
    Ok(oid)
}

#[cfg(test)]
mod tests {
    use super::super::tests::Repo;
    use super::*;

    fn fixture() -> Repo {
        let r = Repo::new();
        for (key, value) in [
            ("user.name", "Vulpin"),
            ("user.email", "dev@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            r.run(&["config", key, value]);
        }
        r
    }

    #[test]
    fn commits_only_reviewed_blobs_even_after_disk_changes() {
        let r = fixture();
        assert!(review(&r.0).is_err());
        fs::write(r.0.join("a.kt"), "staged\n").unwrap();
        r.run(&["add", "a.kt"]);
        let plan = review(&r.0).unwrap();
        assert!(plan.patch().contains("+staged"));
        fs::write(r.0.join("a.kt"), "later\n").unwrap();
        assert!(commit(&r.0, &plan, "  ").is_err());
        let oid = commit(&r.0, &plan, "Initial Kotlin file").unwrap();
        assert_eq!(line(r.command().args(["rev-parse", "HEAD"])).unwrap(), oid);
        assert_eq!(
            line(r.command().args(["show", "HEAD:a.kt"])).unwrap(),
            "staged"
        );
        assert_eq!(r.change("a.kt").xy, *b".M");
        assert!(commit(&r.0, &plan, "repeat").is_err());
        r.run(&["add", "a.kt"]);
        let next = review(&r.0).unwrap();
        commit(&r.0, &next, "Record later edit").unwrap();
        assert_eq!(line(r.command().args(["rev-parse", "HEAD^"])).unwrap(), oid);
        assert_eq!(
            line(r.command().args(["show", "HEAD:a.kt"])).unwrap(),
            "later"
        );
    }

    #[test]
    fn review_excludes_intent_to_add_paths_without_staged_content() {
        let r = fixture();
        r.commit("base");
        fs::write(r.0.join("a.kt"), "next").unwrap();
        r.run(&["add", "a.kt"]);
        fs::write(r.0.join("later.kt"), "unstaged").unwrap();
        r.run(&["add", "-N", "later.kt"]);
        let plan = review(&r.0).unwrap();
        assert!(plan.patch().contains("+next"));
        assert!(!plan.patch().contains("later.kt"));
        commit(&r.0, &plan, "Only a.kt").unwrap();
        assert_eq!(
            line(r.command().args(["ls-tree", "--name-only", "HEAD"])).unwrap(),
            "a.kt"
        );
    }

    #[test]
    fn refuses_replaced_index_same_tip_branch_and_policy_bypass() {
        let r = fixture();
        r.commit("base");
        let file = r.0.join("a.kt");
        fs::write(&file, "one").unwrap();
        r.run(&["add", "a.kt"]);
        let reviewed = review(&r.0).unwrap();
        fs::write(&file, "two").unwrap();
        r.run(&["add", "a.kt"]);
        assert!(commit(&r.0, &reviewed, "stale").is_err());
        let current = review(&r.0).unwrap();
        r.run(&["switch", "-c", "another"]);
        assert!(commit(&r.0, &current, "wrong branch").is_err());
        let plan = review(&r.0).unwrap();
        r.run(&["config", "commit.gpgsign", "true"]);
        assert!(commit(&r.0, &plan, "unsigned").is_err());
        r.run(&["config", "commit.gpgsign", "false"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let hook = r.0.join(".git/hooks/pre-commit");
            fs::create_dir_all(hook.parent().unwrap()).unwrap();
            fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(commit(&r.0, &plan, "skip").is_err());
        }
        assert_eq!(
            line(r.command().args(["log", "-1", "--format=%s"])).unwrap(),
            "fixture"
        );
        assert_eq!(r.change("a.kt").xy, *b"M.");
    }
}
