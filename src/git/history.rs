//! Read-only file history. Run on a worker. Each patch is pinned to a
//! historical name and commit even if the checkout moves after listing.
use super::*;

#[derive(Clone, Debug)]
pub struct Entry {
    pub oid: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    root: PathBuf,
    requested: PathBuf,
    at_commit: PathBuf,
    renamed_from: Option<PathBuf>,
}

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid file history record")
}

fn object_id(oid: &[u8]) -> bool {
    matches!(oid.len(), 40 | 64) && oid.iter().all(u8::is_ascii_hexdigit)
}

/// Latest 100 changes on the first-parent chain. Merges show what entered
/// the branch, and Git's --follow detection supplies earlier file names.
pub fn list(root: &Path, path: &Path) -> io::Result<Vec<Entry>> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(io::Error::other("Choose a project-relative file"));
    }
    let head = worktree(&root)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if head.code() == Some(1) {
        return Ok(Vec::new());
    }
    let bytes = read_git(
        worktree(&root)
            .args([
                "log",
                "--root",
                "--max-count=100",
                "--first-parent",
                "--diff-merges=first-parent",
                "--follow",
                "--find-renames",
                "--name-status",
                "-z",
                "--format=%H%x00%an%x00%as%x00%s",
                "--encoding=UTF-8",
                "--no-show-signature",
                "--no-notes",
                "--no-color",
                "--no-relative",
                "--no-ext-diff",
                "--no-textconv",
                "HEAD",
                "--",
            ])
            .arg(path),
        512 * 1024,
        "file history",
    )?;
    parse_log(&root, path, &bytes)
}

fn parse_log(root: &Path, requested: &Path, bytes: &[u8]) -> io::Result<Vec<Entry>> {
    // With -z Git separates fields with NUL and inserts a newline between
    // the last format field and the status code. Paths may contain newlines.
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut fields = bytes
        .strip_suffix(&[0])
        .ok_or_else(malformed)?
        .split(|&b| b == 0);
    let mut entries = Vec::new();
    let mut expected = requested.to_owned();
    while let Some(oid) = fields.next() {
        if !object_id(oid) || entries.len() == 100 {
            return Err(malformed());
        }
        let mut next = || fields.next().ok_or_else(malformed);
        let author = String::from_utf8_lossy(next()?).into_owned();
        let date = String::from_utf8_lossy(next()?).into_owned();
        let subject = String::from_utf8_lossy(next()?).into_owned();
        let status = next()?.strip_prefix(b"\n").ok_or_else(malformed)?;
        let previous = match status {
            [b'R' | b'C', ..] => Some(path(next()?)?),
            b"A" | b"M" | b"D" | b"T" => None,
            _ => return Err(malformed()),
        };
        let at_commit = path(next()?)?;
        if at_commit != expected {
            return Err(malformed());
        }
        if let Some(old) = &previous {
            expected.clone_from(old);
        }
        entries.push(Entry {
            oid: String::from_utf8_lossy(oid).into_owned(),
            subject,
            author,
            date,
            root: root.to_owned(),
            requested: requested.to_owned(),
            at_commit,
            // A copied file is an addition. Including its source in the
            // patch could reveal unrelated changes to the source file.
            renamed_from: previous.filter(|_| status.starts_with(b"R")),
        });
    }
    Ok(entries)
}

/// The selected file's complete text patch, including root commits and
/// rename metadata. Never consult pending index or working tree contents.
pub fn patch(root: &Path, path: &Path, entry: &Entry) -> io::Result<String> {
    let root = root.canonicalize()?;
    if root != entry.root || path != entry.requested || !object_id(entry.oid.as_bytes()) {
        return Err(stale());
    }
    private_dir(&root)?;
    let bytes = read_git(
        worktree(&root)
            .env("LC_ALL", "C")
            .args([
                "show",
                "--format=",
                "--no-follow",
                "--root",
                "--diff-merges=first-parent",
                "--no-show-signature",
                "--no-notes",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-relative",
                "--src-prefix=a/",
                "--dst-prefix=b/",
                "--find-renames",
                "--unified=3",
                &entry.oid,
                "--",
            ])
            .arg(&entry.at_commit)
            .args(&entry.renamed_from),
        128 * 1024,
        "historical patch",
    )?;
    let patch = String::from_utf8(bytes)
        .map_err(|_| io::Error::other("Review non-UTF-8 changes in Git"))?;
    comparison::validate(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repo;

    #[test]
    fn follows_rename_and_pins_literal_file_after_another_commit() {
        let repo = Repo::new();
        repo.run(&["config", "log.showroot", "false"]);
        repo.run(&["config", "log.follow", "true"]);
        let filename = ":(glob)*\nλ.kt";
        let file = Path::new(filename);
        assert!(list(&repo.0, file).unwrap().is_empty());
        repo.commit("first\n");
        repo.run(&["mv", "a.kt", filename]);
        repo.run(&["commit", "-m", "Rename λ"]);
        fs::write(repo.0.join(file), "next\n").unwrap();
        fs::write(repo.0.join("other.kt"), "unrelated").unwrap();
        repo.run(&["add", "."]);
        repo.run(&["commit", "-m", "Edit files"]);
        let log = list(&repo.0, file).unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(log[0].subject, "Edit files");
        assert_eq!(log[0].author, "Test");
        assert_eq!(log[0].date.len(), 10);
        assert_eq!(log[1].subject, "Rename λ");
        fs::write(repo.0.join(file), "later\n").unwrap();
        repo.run(&["commit", "-am", "Later"]);
        let diff = patch(&repo.0, file, &log[0]).unwrap();
        assert!(diff.contains("-first\n+next\n"));
        assert!(!diff.contains("unrelated"));
        assert!(!diff.contains("later"));
        assert!(
            patch(&repo.0, file, &log[1])
                .unwrap()
                .contains("rename from a.kt")
        );
        assert!(patch(&repo.0, file, &log[2]).unwrap().contains("+first"));
        assert!(patch(&repo.0, Path::new("other.kt"), &log[0]).is_err());
        assert!(list(&repo.0, Path::new("unknown")).unwrap().is_empty());
    }

    #[test]
    fn merge_patch_compares_to_the_first_parent() {
        let repo = Repo::new();
        repo.commit("base\n");
        repo.run(&["checkout", "-b", "topic"]);
        repo.commit("topic\n");
        repo.run(&["checkout", "main"]);
        repo.run(&["merge", "--no-ff", "topic", "-m", "Integrate"]);
        let file = Path::new("a.kt");
        let log = list(&repo.0, file).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "Integrate");
        let diff = patch(&repo.0, file, &log[0]).unwrap();
        assert!(diff.contains("-base\n+topic\n"));
    }

    #[test]
    fn history_records_require_complete_matching_paths_and_obey_limit() {
        let record = format!("{}\0A\0date\0subject\0\nM\0a.kt\0", "a".repeat(40));
        let parse = |data: &str| parse_log(Path::new("."), Path::new("a.kt"), data.as_bytes());
        assert_eq!(parse(&record.repeat(100)).unwrap().len(), 100);
        assert!(parse(&record.repeat(101)).is_err());
        assert!(parse(&record[..record.len() - 1]).is_err());
        assert!(parse(&record.replace("a.kt", "other.kt")).is_err());
    }

    #[test]
    fn rejects_unsafe_inputs_and_unsupported_patches() {
        let repo = Repo::new();
        for p in ["", ".", "/tmp", "../a.kt", "dir/../file"] {
            assert!(list(&repo.0, Path::new(p)).is_err());
        }
        let file = Path::new("a.kt");
        repo.commit("a\0b");
        repo.commit(&"x".repeat(4097));
        repo.commit(&"a\n".repeat(900));
        repo.commit("end");
        let log = list(&repo.0, file).unwrap();
        assert_eq!(log.len(), 4);
        for entry in log {
            assert!(patch(&repo.0, file, &entry).is_err());
        }
    }
}
