//! Read-only Git inspection. Call on a background worker.
use std::{
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_CHANGES: usize = 20_000;

#[derive(Debug)]
pub struct Status {
    pub branch: String,
    pub changes: Vec<Change>,
}

#[derive(Debug)]
pub struct Change {
    pub path: PathBuf,
    pub original_path: Option<PathBuf>,
    /// Porcelain v2 index and worktree codes. Untracked entries use ??.
    pub xy: [u8; 2],
}

impl Change {
    pub fn staged(&self) -> bool {
        !self.untracked() && !self.conflicted() && self.xy[0] != b'.'
    }

    pub fn unstaged(&self) -> bool {
        !self.untracked() && !self.conflicted() && self.xy[1] != b'.'
    }

    pub fn untracked(&self) -> bool {
        self.xy == *b"??"
    }

    pub fn conflicted(&self) -> bool {
        self.xy.contains(&b'U') || matches!(&self.xy, b"AA" | b"DD")
    }
}

fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    // A parent process (e.g. a Git hook) may have exported an unrelated index.
    for (key, _) in std::env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd.current_dir(root).stdin(Stdio::null());
    cmd
}

/// Only inspect worktree roots, including linked worktrees with a .git file.
/// Never fall back to discovering repositories in ancestor directories.
pub fn status(root: &Path) -> io::Result<Option<Status>> {
    match root.join(".git").symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(m) if m.is_file() || m.is_dir() => {}
        Ok(_) => return Err(io::Error::other("Unsupported .git entry")),
    }
    let mut child = git(root)
        .args([
            "--no-optional-locks",
            "--git-dir=.git",
            "--work-tree=.",
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-ahead-behind",
            "--renames",
            "--untracked-files=all",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > MAX_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        result?;
        return Err(io::Error::other("Git status exceeded 4 MiB"));
    }
    let exit = child.wait()?;
    if !exit.success() {
        return Err(io::Error::other(format!("Git status failed ({exit})")));
    }
    parse(&bytes).map(Some)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Git status record")
}

fn path(bytes: &[u8]) -> io::Result<PathBuf> {
    #[cfg(unix)]
    let path = {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        Path::new(OsStr::from_bytes(bytes))
    };
    #[cfg(not(unix))]
    let path = Path::new(std::str::from_utf8(bytes).map_err(|_| invalid())?);
    if bytes.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(invalid());
    }
    Ok(path.to_owned())
}

fn parse(bytes: &[u8]) -> io::Result<Status> {
    let bytes = bytes.strip_suffix(&[0]).ok_or_else(invalid)?;
    let mut records = bytes.split(|&b| b == 0);
    let mut head = None;
    let mut oid = None;
    let mut changes = Vec::new();
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix(b"# ") {
            if let Some(value) = header.strip_prefix(b"branch.head ") {
                head = Some(value);
            } else if let Some(value) = header.strip_prefix(b"branch.oid ") {
                oid = Some(value);
            }
            continue;
        }
        if changes.len() == MAX_CHANGES {
            return Err(io::Error::other("Git status exceeded 20,000 paths"));
        }
        // Split only the fixed fields. Paths can contain spaces and newlines.
        let (xy, name, original_path) = match record {
            [b'?', b' ', name @ ..] => (*b"??", name, None),
            [kind @ (b'1' | b'2' | b'u'), b' ', x, y, b' ', rest @ ..] => {
                let fields = match kind {
                    b'1' => 7,
                    b'2' => 8,
                    _ => 9,
                };
                let name = rest
                    .splitn(fields, |&b| b == b' ')
                    .nth(fields - 1)
                    .ok_or_else(invalid)?;
                let original = if *kind == b'2' {
                    Some(path(records.next().ok_or_else(invalid)?)?)
                } else {
                    None
                };
                ([*x, *y], name, original)
            }
            _ => return Err(invalid()),
        };
        changes.push(Change {
            path: path(name)?,
            original_path,
            xy,
        });
    }
    let branch = match head.ok_or_else(invalid)? {
        b"(detached)" => {
            let short = oid.and_then(|id: &[u8]| id.get(..7)).ok_or_else(invalid)?;
            format!("HEAD @ {}", String::from_utf8_lossy(short))
        }
        b"" => return Err(invalid()),
        name => String::from_utf8_lossy(name).into_owned(),
    };
    Ok(Status { branch, changes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Repo(PathBuf);

    impl Repo {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "strand-git-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            let repo = Self(path);
            repo.run(&["init", "-b", "main"]);
            repo.run(&["config", "core.excludesFile", "/dev/null"]);
            repo
        }

        fn command(&self) -> Command {
            let mut cmd = git(&self.0);
            cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ]);
            cmd
        }

        fn run(&self, args: &[&str]) {
            let result = self.command().args(args).output().unwrap();
            assert!(result.status.success(), "{args:?} {result:?}");
        }

        fn commit(&self, content: &str) {
            fs::write(self.0.join("a.kt"), content).unwrap();
            self.run(&["add", "a.kt"]);
            self.run(&["commit", "-m", "fixture"]);
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn paths_and_index_states_survive_renames() {
        let repo = Repo::new();
        let initial = status(&repo.0).unwrap().unwrap();
        assert_eq!(initial.branch, "main");
        assert!(initial.changes.is_empty());
        repo.commit("first");
        let renamed = " b\nfile.kt";
        repo.run(&["mv", "a.kt", renamed]);
        let staged = status(&repo.0).unwrap().unwrap();
        assert_eq!(staged.changes[0].xy, *b"R.");
        assert!(staged.changes[0].staged() && !staged.changes[0].unstaged());
        fs::write(repo.0.join(renamed), "second").unwrap();
        fs::create_dir(repo.0.join("src")).unwrap();
        fs::write(repo.0.join("src/untracked file.kt"), "").unwrap();
        let index = fs::read(repo.0.join(".git/index")).unwrap();
        let s = status(&repo.0).unwrap().unwrap();
        assert_eq!(index, fs::read(repo.0.join(".git/index")).unwrap());
        assert_eq!(s.changes.len(), 2);
        let moved = s.changes.iter().find(|c| c.staged()).unwrap();
        assert_eq!(moved.path, Path::new(renamed));
        assert_eq!(moved.original_path.as_deref(), Some(Path::new("a.kt")));
        assert_eq!(moved.xy, *b"RM");
        assert!(moved.unstaged());
        let new = s.changes.iter().find(|c| c.untracked()).unwrap();
        assert_eq!(new.path, Path::new("src/untracked file.kt"));
        assert!(!new.staged() && !new.unstaged());
        assert!(status(&repo.0.join("src")).unwrap().is_none());
    }

    #[test]
    fn detached_worktree_is_independent() {
        let repo = Repo::new();
        repo.commit("first");
        repo.run(&["worktree", "add", "--detach", "other"]);
        let other = repo.0.join("other");
        fs::remove_file(other.join("a.kt")).unwrap();
        let s = status(&other).unwrap().unwrap();
        assert!(s.branch.starts_with("HEAD @ "));
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.changes[0].xy, *b".D");
        assert!(!s.changes[0].staged() && s.changes[0].unstaged());
        assert_eq!(status(&repo.0).unwrap().unwrap().branch, "main");
    }

    #[test]
    fn merge_conflicts_are_separate_from_the_index_and_worktree() {
        let repo = Repo::new();
        repo.commit("base");
        repo.run(&["checkout", "-b", "side"]);
        repo.commit("theirs");
        repo.run(&["checkout", "main"]);
        repo.commit("ours");
        let merge = repo.command().args(["merge", "side"]).output().unwrap();
        assert_eq!(merge.status.code(), Some(1));
        let s = status(&repo.0).unwrap().unwrap();
        assert_eq!(s.changes.len(), 1);
        let c = &s.changes[0];
        assert_eq!(c.path, Path::new("a.kt"));
        assert!(c.conflicted() && !c.staged() && !c.unstaged());
    }

    #[test]
    fn incomplete_unsafe_and_oversized_results_fail_closed() {
        for malformed in [
            "? ../escape\0",
            "? /absolute\0",
            "? truncated",
            "2 R. N... a b c d e R100 name\0",
        ] {
            assert!(parse(format!("# branch.head main\0{malformed}").as_bytes()).is_err());
        }
        let large = format!("# branch.head main\0{}", "? file\0".repeat(MAX_CHANGES + 1));
        assert!(parse(large.as_bytes()).is_err());
    }
}
