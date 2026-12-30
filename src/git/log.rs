//! Read-only repository history. Run on a worker. Only the commit list
//! consults HEAD: selection and patch requests use full commit IDs.
use super::*;

const METADATA_LIMIT: usize = 512 * 1024;

#[derive(Clone, Debug)]
pub struct Commit {
    pub oid: String,
    pub subject: String,
    pub author: String,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub original_path: Option<PathBuf>,
    pub status: String,
}

fn malformed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid repository history record",
    )
}

fn valid_id(id: &[u8]) -> bool {
    matches!(id.len(), 40 | 64) && id.iter().all(u8::is_ascii_hexdigit)
}

/// The 100 most recent commits reachable from HEAD, including merged branches.
pub fn list(root: &Path) -> io::Result<Vec<Commit>> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    let head = worktree(&root)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if head.code() == Some(1) {
        return Ok(Vec::new());
    }
    let raw = read_git(
        worktree(&root).args([
            "log",
            "--max-count=100",
            "--date-order",
            "--no-follow",
            "--no-patch",
            "--no-show-signature",
            "--no-notes",
            "--no-color",
            "--encoding=UTF-8",
            "-z",
            "--format=%H%x00%an%x00%as%x00%s",
            "HEAD",
            "--",
        ]),
        METADATA_LIMIT,
        "repository history",
    )?;
    let mut fields = raw
        .strip_suffix(&[0])
        .ok_or_else(malformed)?
        .split(|b| *b == 0);
    let mut commits = Vec::new();
    while let Some(id) = fields.next() {
        if !valid_id(id) || commits.len() == 100 {
            return Err(malformed());
        }
        let mut text = || {
            fields
                .next()
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .ok_or_else(malformed)
        };
        commits.push(Commit {
            oid: String::from_utf8_lossy(id).into_owned(),
            author: text()?,
            date: text()?,
            subject: text()?,
        });
    }
    Ok(commits)
}

fn show(root: &Path) -> Command {
    let mut command = worktree(root);
    command.env("LC_ALL", "C").args([
        "show",
        "--format=",
        "--root",
        "--diff-merges=first-parent",
        "--find-renames",
        "--no-follow",
        "--no-show-signature",
        "--no-notes",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--ignore-submodules=none",
        "--submodule=short",
    ]);
    command
}

/// List paths changed against the first parent or the empty tree.
pub fn files(root: &Path, oid: &str) -> io::Result<Vec<ChangedFile>> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    // git show also accepts trees, blobs and tag names. Require the exact
    // commit ID, including in repositories with a different object format.
    if !valid_id(oid.as_bytes())
        || read_git(
            worktree(&root).args(["rev-parse", "--verify", &format!("{oid}^{{commit}}")]),
            65,
            "commit ID",
        )? != format!("{oid}\n").as_bytes()
    {
        return Err(io::Error::other("Select a full Git commit ID"));
    }
    let bytes = read_git(
        show(&root).args(["--name-status", "-z", oid, "--"]),
        METADATA_LIMIT,
        "changed files",
    )?;
    parse_files(&bytes)
}

fn parse_files(bytes: &[u8]) -> io::Result<Vec<ChangedFile>> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = bytes
        .strip_suffix(&[0])
        .ok_or_else(malformed)?
        .split(|b| *b == 0);
    let mut files = Vec::new();
    while let Some(code) = fields.next() {
        if files.len() == 2000 {
            return Err(io::Error::other("Review commits over 2,000 paths in Git"));
        }
        let mut next_path = || path(fields.next().ok_or_else(malformed)?);
        let original_path = match code {
            [b'R' | b'C', score @ ..]
                if !score.is_empty() && score.iter().all(u8::is_ascii_digit) =>
            {
                Some(next_path()?)
            }
            b"A" | b"D" | b"M" | b"T" => None,
            _ => return Err(malformed()),
        };
        files.push(ChangedFile {
            path: next_path()?,
            original_path,
            status: char::from(code[0]).to_string(),
        });
    }
    Ok(files)
}

/// Verify both paths against the requested commit. A literal pathspec can
/// still select descendants if a commit replaces a file with a directory.
pub fn patch(root: &Path, oid: &str, file: &ChangedFile) -> io::Result<String> {
    let root = root.canonicalize()?;
    if !files(&root, oid)?.contains(file) {
        return Err(stale());
    }
    let mut cmd = show(&root);
    cmd.args([
        "--patch",
        "--unified=3",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        oid,
        "--",
    ])
    .arg(&file.path);
    if file.status == "R" {
        cmd.args(&file.original_path);
    }
    let bytes = read_git(&mut cmd, 128 * 1024, "commit patch")?;
    let patch = String::from_utf8(bytes)
        .map_err(|_| io::Error::other("Review non-UTF-8 changes in Git"))?;
    if patch
        .lines()
        .filter(|line| line.starts_with("diff --git "))
        .count()
        != 1
    {
        return Err(io::Error::other("Review this path transition in Git"));
    }
    comparison::validate(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repo;

    #[test]
    fn root_rename_and_literal_patch_stay_pinned_to_commit() {
        let r = Repo::new();
        r.run(&["config", "log.follow", "true"]);
        r.run(&["config", "log.showroot", "false"]);
        assert!(list(&r.0).unwrap().is_empty());
        r.commit("initial\n");
        let name = ":(glob)*\nλ.kt";
        r.run(&["mv", "a.kt", name]);
        r.run(&["commit", "-m", "Rename file"]);
        fs::write(r.0.join(name), "edited\n").unwrap();
        fs::write(r.0.join("b.kt"), "unrelated\n").unwrap();
        r.run(&["add", "."]);
        r.run(&["commit", "-m", "Edit both"]);
        let log = list(&r.0).unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].author, "Test");
        assert_eq!(log[0].date.len(), 10);
        assert_eq!(log[1].subject, "Rename file");
        r.commit("later");
        let root = &log[2].oid;
        let added = files(&r.0, root).unwrap();
        assert_eq!(added[0].status, "A");
        assert!(patch(&r.0, root, &added[0]).unwrap().contains("+initial"));
        let renamed = files(&r.0, &log[1].oid).unwrap();
        assert_eq!(renamed[0].status, "R");
        assert_eq!(renamed[0].original_path.as_deref(), Some(Path::new("a.kt")));
        assert!(
            patch(&r.0, &log[1].oid, &renamed[0])
                .unwrap()
                .contains("rename from a.kt")
        );
        let edited = files(&r.0, &log[0].oid).unwrap();
        let file = edited.iter().find(|f| f.path == Path::new(name)).unwrap();
        let diff = patch(&r.0, &log[0].oid, file).unwrap();
        assert!(diff.contains("-initial\n+edited"));
        assert!(!diff.contains("unrelated"));
    }

    #[test]
    fn merged_branch_is_visible_and_merge_uses_first_parent() {
        let r = Repo::new();
        r.commit("base\n");
        r.run(&["switch", "-c", "topic"]);
        r.commit("topic\n");
        r.run(&["switch", "main"]);
        fs::write(r.0.join("b.kt"), "main only").unwrap();
        r.run(&["add", "b.kt"]);
        r.run(&["commit", "-m", "Independent"]);
        r.run(&["merge", "--no-ff", "topic", "-m", "Merge topic"]);
        let log = list(&r.0).unwrap();
        assert_eq!(log.len(), 4);
        assert_eq!(log[0].subject, "Merge topic");
        let merge = &log[0].oid;
        let paths = files(&r.0, merge).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].status, "M");
        assert!(
            patch(&r.0, merge, &paths[0])
                .unwrap()
                .contains("-base\n+topic")
        );
    }

    #[test]
    fn reject_bad_ids_paths_and_unbounded_patches() {
        let r = Repo::new();
        r.commit("a\0b");
        r.run(&["commit", "--allow-empty", "-m", "Empty"]);
        let log = list(&r.0).unwrap();
        assert!(files(&r.0, &log[0].oid).unwrap().is_empty());
        let root = &log[1].oid;
        let mut file = files(&r.0, root).unwrap().remove(0);
        assert!(patch(&r.0, root, &file).is_err());
        for id in ["HEAD", "--all", &root[..8], &"0".repeat(40)] {
            assert!(files(&r.0, id).is_err());
        }
        let tree = r
            .command()
            .args(["rev-parse", "HEAD^{tree}"])
            .output()
            .unwrap();
        assert!(files(&r.0, String::from_utf8(tree.stdout).unwrap().trim()).is_err());
        file.path = "../private".into();
        assert!(patch(&r.0, root, &file).is_err());
        for data in [b"M\0..\0".as_slice(), b"R100\0old\0", b"A\0x", b"D\0/tmp\0"] {
            assert!(parse_files(data).is_err());
        }
        assert!(parse_files(&b"A\0x\0".repeat(2001)).is_err());
        r.commit("small\n");
        r.commit(&"x".repeat(129 * 1024));
        let large = &list(&r.0).unwrap()[0].oid;
        let entry = files(&r.0, large).unwrap().remove(0);
        assert!(patch(&r.0, large, &entry).is_err());
    }

    #[test]
    fn file_replaced_by_directory_never_includes_descendant_patches() {
        let r = Repo::new();
        r.commit("before\n");
        let original = r.0.join("a.kt");
        fs::remove_file(&original).unwrap();
        fs::create_dir(&original).unwrap();
        fs::write(original.join("child"), "after\n").unwrap();
        r.run(&["add", "-A"]);
        r.run(&["commit", "-m", "Replace file with directory"]);
        let id = &list(&r.0).unwrap()[0].oid;
        let paths = files(&r.0, id).unwrap();
        let deleted = paths.iter().find(|f| f.status == "D").unwrap();
        assert!(patch(&r.0, id, deleted).is_err());
        let added = paths.iter().find(|f| f.status == "A").unwrap();
        assert!(patch(&r.0, id, added).unwrap().contains("+after"));
    }
}
