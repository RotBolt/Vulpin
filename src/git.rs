//! Git worktree inspection and explicit index updates. Run off the UI thread.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::SystemTime,
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_CHANGES: usize = 20_000;

#[derive(Debug)]
pub struct Status {
    pub branch: String,
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub original_path: Option<PathBuf>,
    /// Porcelain v2 index and worktree codes. Untracked entries use ??.
    pub xy: [u8; 2],
    // Bind the selection to this checkout and HEAD, including exact index IDs
    // from porcelain. The displayed two-letter code alone is not a revision.
    source: Arc<Source>,
    record: Vec<u8>,
    disk: Disk,
    ordinary: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Source {
    root: PathBuf,
    head: Vec<u8>,
    oid: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Disk {
    Missing,
    Unsafe,
    File {
        size: u64,
        modified: SystemTime,
        #[cfg(unix)]
        identity: (u64, u64, i64, i64),
    },
}

fn disk(root: &Path, path: &Path) -> Disk {
    let mut current = root.to_owned();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        current.push(part);
        let meta = match current.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Disk::Missing,
            Err(_) => return Disk::Unsafe,
        };
        if parts.peek().is_some() {
            if !meta.is_dir() {
                return Disk::Unsafe;
            }
        } else if meta.is_file()
            && let Ok(modified) = meta.modified()
        {
            return Disk::File {
                size: meta.len(),
                modified,
                #[cfg(unix)]
                identity: {
                    use std::os::unix::fs::MetadataExt;
                    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
                },
            };
        }
    }
    Disk::Unsafe
}

impl Change {
    fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.path).chain(&self.original_path)
    }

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

    pub fn supports_hunks(&self) -> bool {
        self.ordinary
            && matches!(self.xy, [b'.', b'M'] | [b'M', b'.'] | [b'M', b'M'])
            && matches!(self.disk, Disk::File { .. })
    }

    pub fn can_stage(&self) -> bool {
        self.ordinary
            && match &self.xy {
                b"??" | b".M" => matches!(self.disk, Disk::File { .. }),
                b".D" => self.disk == Disk::Missing,
                _ => false,
            }
    }

    pub fn can_unstage(&self) -> bool {
        self.ordinary
            && match &self.xy {
                b"A." | b"M." | b"R." => matches!(self.disk, Disk::File { .. }),
                b"D." => self.disk == Disk::Missing,
                _ => false,
            }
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
    let root = root.canonicalize()?;
    let bytes = read_git(
        worktree(&root).args([
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-ahead-behind",
            "--renames",
            "--untracked-files=all",
        ]),
        MAX_BYTES,
        "status",
    )?;
    parse(&bytes, &root).map(Some)
}

fn read_git(command: &mut Command, limit: usize, operation: &str) -> io::Result<Vec<u8>> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        result?;
        return Err(io::Error::other(format!(
            "Git {operation} exceeded {limit} bytes"
        )));
    }
    let exit = child.wait()?;
    if !exit.success() {
        return Err(io::Error::other(format!("Git {operation} failed ({exit})")));
    }
    Ok(bytes)
}

fn worktree(root: &Path) -> Command {
    let mut command = git(root);
    command.args([
        "--no-optional-locks",
        "--git-dir=.git",
        "--work-tree=.",
        "--literal-pathspecs",
        "-c",
        "core.fsmonitor=false",
    ]);
    command
}

/// Stage the selected disk version. Refuse to replace partially staged edits.
pub fn stage(root: &Path, change: &Change) -> io::Result<()> {
    if !change.can_stage() {
        return Err(io::Error::other("Select a regular, wholly unstaged file"));
    }
    update(root, change, Edit::Stage)
}

/// Reset only the selected index entry (both entries for a staged rename).
/// Keep all working files intact, even on an unborn branch.
pub fn unstage(root: &Path, change: &Change) -> io::Result<()> {
    if !change.can_unstage() {
        return Err(io::Error::other("Select a regular, wholly staged file"));
    }
    update(root, change, Edit::Unstage)
}

fn stale() -> io::Error {
    io::Error::other("Git selection changed or overlaps another change. Refresh and review.")
}

// A linked worktree has a private index and a back pointer. Never lock or
// replace another repository's index just because a .git file points there.
fn private_dir(root: &Path) -> io::Result<PathBuf> {
    let marker = root.join(".git");
    let kind = marker.symlink_metadata()?;
    if kind.is_dir() {
        return Ok(marker);
    }
    if !kind.is_file() {
        return Err(stale());
    }
    let pointer = |file: &Path, prefix: &[u8]| -> io::Result<PathBuf> {
        let mut bytes = Vec::new();
        File::open(file)?.take(8193).read_to_end(&mut bytes)?;
        if bytes.len() > 8192 {
            return Err(invalid());
        }
        let value = bytes.strip_prefix(prefix).ok_or_else(invalid)?;
        let target = raw_path(value.strip_suffix(b"\n").unwrap_or(value))?;
        file.parent()
            .ok_or_else(invalid)?
            .join(target)
            .canonicalize()
    };
    let dir = pointer(&marker, b"gitdir: ")?;
    if pointer(&dir.join("gitdir"), b"")? != marker {
        return Err(stale());
    }
    Ok(dir)
}

struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct TemporaryIndex(PathBuf);
impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("index"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn lock_index(dir: &Path) -> io::Result<Lock> {
    let path = dir.join("index.lock");
    File::create_new(&path)
        .map_err(|e| io::Error::new(e.kind(), format!("Cannot lock Git index: {e}")))?;
    Ok(Lock(path))
}

fn copy_index(dir: &Path) -> io::Result<TemporaryIndex> {
    let index = dir.join("index");
    let scratch = dir.join(format!("strand-index-{}", std::process::id()));
    fs::create_dir(&scratch)?;
    let temp = scratch.join("index");
    let guard = TemporaryIndex(scratch);
    match index.symlink_metadata() {
        Ok(m) if m.is_file() => {
            let mut copy = File::create_new(&temp)?;
            io::copy(&mut File::open(&index)?, &mut copy)?;
            copy.set_permissions(m.permissions())?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(io::Error::other("Cannot read Git index")),
    }
    Ok(guard)
}

pub mod blame;
pub mod branches;
pub mod commits;
pub mod comparison;
pub mod conflicts;
pub mod history;
mod hunks;
pub mod log;
pub mod trees;
pub use hunks::{Hunk, apply_hunk, hunks};

enum Edit<'a> {
    Stage,
    Unstage,
    Hunk(&'a Hunk),
}

fn update(root: &Path, selected: &Change, edit: Edit<'_>) -> io::Result<()> {
    let root = root.canonicalize()?;
    if selected.source.root != root {
        return Err(stale());
    }
    let dir = private_dir(&root)?;
    let index = dir.join("index");
    let _lock = lock_index(&dir)?;

    // Hold the normal Git lock over the recheck and publication. Let Git
    // update an isolated index so a failed check never publishes a subset.
    let current = status(&root)?.ok_or_else(stale)?;
    let change = current
        .changes
        .iter()
        .find(|c| *c == selected)
        .ok_or_else(stale)?;
    for other in current.changes.iter().filter(|c| !std::ptr::eq(*c, change)) {
        for a in change.paths() {
            if other.paths().any(|b| a.starts_with(b) || b.starts_with(a)) {
                return Err(stale());
            }
        }
    }
    let _temp = copy_index(&dir)?;
    let temp = _temp.0.join("index");
    let mut cmd = worktree(&root);
    cmd.env("GIT_INDEX_FILE", &temp)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let result = match edit {
        Edit::Stage => cmd
            .args(["update-index", "--add", "--remove", "--"])
            .args(change.paths())
            .status()?,
        Edit::Unstage => cmd
            .args(["reset", "--quiet", "--no-refresh", "--"])
            .args(change.paths())
            .status()?,
        Edit::Hunk(hunk) => hunk.apply(&root, change, cmd)?,
    };
    if !result.success() {
        return Err(io::Error::other(format!(
            "Git index update failed ({result})"
        )));
    }
    if disk(&root, &change.path) != change.disk
        || change
            .original_path
            .as_ref()
            .is_some_and(|p| disk(&root, p) != Disk::Missing)
    {
        return Err(stale());
    }
    fs::rename(temp, index)
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Git status record")
}

fn raw_path(bytes: &[u8]) -> io::Result<&Path> {
    #[cfg(unix)]
    let path = {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        Path::new(OsStr::from_bytes(bytes))
    };
    #[cfg(not(unix))]
    let path = Path::new(std::str::from_utf8(bytes).map_err(|_| invalid())?);
    Ok(path)
}

fn path(bytes: &[u8]) -> io::Result<PathBuf> {
    let path = raw_path(bytes)?;
    if bytes.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(invalid());
    }
    Ok(path.to_owned())
}

fn parse(bytes: &[u8], root: &Path) -> io::Result<Status> {
    let bytes = bytes.strip_suffix(&[0]).ok_or_else(invalid)?;
    let mut records = bytes.split(|&b| b == 0);
    let mut head = None;
    let mut oid = None;
    let mut source = None;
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
        let (xy, name, original_path, ordinary) = match record {
            [b'?', b' ', name @ ..] => (*b"??", name, None, true),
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
                let mut metadata = rest.split(|&b| b == b' ');
                let ordinary = *kind != b'u'
                    && metadata.next() == Some(&b"N..."[..])
                    && metadata
                        .take(3)
                        .all(|mode| matches!(mode, b"000000" | b"100644" | b"100755"));
                ([*x, *y], name, original, ordinary)
            }
            _ => return Err(invalid()),
        };
        let path = path(name)?;
        let source = source.get_or_insert_with(|| {
            Arc::new(Source {
                root: root.to_owned(),
                head: head.unwrap_or_default().to_vec(),
                oid: oid.unwrap_or_default().to_vec(),
            })
        });
        changes.push(Change {
            source: source.clone(),
            record: record.to_vec(),
            ordinary: ordinary
                && original_path
                    .as_ref()
                    .is_none_or(|p| disk(root, p) == Disk::Missing),
            disk: disk(root, &path),
            path,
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

    pub(super) struct Repo(pub(super) PathBuf);

    impl Repo {
        pub(super) fn new() -> Self {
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

        pub(super) fn command(&self) -> Command {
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

        pub(super) fn run(&self, args: &[&str]) {
            let result = self.command().args(args).output().unwrap();
            assert!(result.status.success(), "{args:?} {result:?}");
        }

        pub(super) fn commit(&self, content: &str) {
            fs::write(self.0.join("a.kt"), content).unwrap();
            self.run(&["add", "a.kt"]);
            self.run(&["commit", "-m", "fixture"]);
        }

        pub(super) fn change(&self, name: &str) -> Change {
            status(&self.0)
                .unwrap()
                .unwrap()
                .changes
                .into_iter()
                .find(|c| c.path == Path::new(name))
                .unwrap()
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
        assert!(stage(&repo.0, c).is_err() && unstage(&repo.0, c).is_err());
        assert!(repo.change("a.kt").conflicted());
    }

    #[test]
    fn literal_paths_and_unborn_branch() {
        let repo = Repo::new();
        for name in [":(glob)*", "-n", "other"] {
            fs::write(repo.0.join(name), "first").unwrap();
        }
        for name in [":(glob)*", "-n"] {
            stage(&repo.0, &repo.change(name)).unwrap();
            assert_eq!(repo.change(name).xy, *b"A.");
        }
        unstage(&repo.0, &repo.change(":(glob)*")).unwrap();
        assert!(repo.change(":(glob)*").untracked());
        assert_eq!(repo.change("-n").xy, *b"A.");
        assert!(repo.change("other").untracked());
        unstage(&repo.0, &repo.change("-n")).unwrap();
        assert_eq!(fs::read(repo.0.join("-n")).unwrap(), b"first");
    }

    #[test]
    fn rename_resets_both_sides_and_preserves_disk_and_unrelated_index() {
        let repo = Repo::new();
        repo.commit("original");
        repo.run(&["mv", "a.kt", "renamed.kt"]);
        fs::write(repo.0.join("other"), "other").unwrap();
        repo.run(&["add", "other"]);
        unstage(&repo.0, &repo.change("renamed.kt")).unwrap();
        assert_eq!(repo.change("a.kt").xy, *b".D");
        assert!(repo.change("renamed.kt").untracked());
        assert_eq!(repo.change("other").xy, *b"A.");
        assert_eq!(fs::read(repo.0.join("renamed.kt")).unwrap(), b"original");
    }

    #[test]
    fn deletion_round_trip_stays_in_linked_worktree() {
        let repo = Repo::new();
        repo.commit("original");
        repo.run(&["worktree", "add", "--detach", "other"]);
        let other = repo.0.join("other");
        fs::remove_file(other.join("a.kt")).unwrap();
        let deletion = status(&other).unwrap().unwrap().changes.remove(0);
        assert!(stage(&repo.0, &deletion).is_err());
        stage(&other, &deletion).unwrap();
        let staged = status(&other).unwrap().unwrap().changes.remove(0);
        assert_eq!(staged.xy, *b"D.");
        unstage(&other, &staged).unwrap();
        assert_eq!(status(&other).unwrap().unwrap().changes[0].xy, *b".D");
        assert!(!other.join("a.kt").exists());
        assert!(
            repo.command()
                .args(["diff", "--cached", "--quiet"])
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn stage_one_hunk_and_reverse_without_touching_the_worktree() {
        let repo = Repo::new();
        let original = "first\n1\n2\n3\n4\n5\n6\n7\n8\n9\nlast\n";
        let edited = original
            .replace("first", "extra\nnew")
            .replace("last", "end");
        repo.commit(original);
        let file = repo.0.join("a.kt");
        fs::write(&file, &edited).unwrap();
        let change = repo.change("a.kt");
        let parts = hunks(&repo.0, &change).unwrap();
        assert_eq!(parts.len(), 2);
        apply_hunk(&repo.0, &change, &parts[1]).unwrap();
        assert!(apply_hunk(&repo.0, &change, &parts[0]).is_err());
        let index = || {
            repo.command()
                .args(["show", ":a.kt"])
                .output()
                .unwrap()
                .stdout
        };
        assert_eq!(index(), original.replace("last", "end").as_bytes());
        let partial = repo.change("a.kt");
        let parts = hunks(&repo.0, &partial).unwrap();
        assert!(parts[0].staged() && !parts[1].staged());
        apply_hunk(&repo.0, &partial, &parts[0]).unwrap();
        assert_eq!(index(), original.as_bytes());
        assert_eq!(fs::read(&file).unwrap(), edited.as_bytes());
        stage(&repo.0, &repo.change("a.kt")).unwrap();
        fs::write(&file, "different").unwrap();
        assert!(hunks(&repo.0, &repo.change("a.kt")).is_err());
        assert_eq!(index(), edited.as_bytes());
    }

    #[test]
    fn stale_partial_and_locked_index_preserve_both_versions() {
        let repo = Repo::new();
        repo.commit("original");
        let file = repo.0.join("a.kt");
        fs::write(&file, "one").unwrap();
        let old = repo.change("a.kt");
        fs::write(&file, "newer").unwrap();
        assert!(stage(&repo.0, &old).is_err());
        stage(&repo.0, &repo.change("a.kt")).unwrap();
        let staged = repo.change("a.kt");
        fs::write(&file, "third").unwrap();
        let partial = repo.change("a.kt");
        assert_eq!(partial.xy, *b"MM");
        assert!(stage(&repo.0, &partial).is_err());
        assert!(unstage(&repo.0, &partial).is_err());
        assert!(unstage(&repo.0, &staged).is_err());
        assert_eq!(
            repo.command()
                .args(["show", ":a.kt"])
                .output()
                .unwrap()
                .stdout,
            b"newer"
        );
        assert_eq!(fs::read(&file).unwrap(), b"third");
        repo.run(&["add", "a.kt"]);
        assert!(unstage(&repo.0, &staged).is_err());
        let lock = repo.0.join(".git/index.lock");
        fs::write(&lock, "other writer").unwrap();
        assert!(unstage(&repo.0, &repo.change("a.kt")).is_err());
        assert_eq!(fs::read(&lock).unwrap(), b"other writer");
    }

    #[test]
    fn overlapping_changes_and_directory_replacements_are_unsafe() {
        let repo = Repo::new();
        repo.commit("original");
        repo.run(&["rm", "--cached", "a.kt"]);
        let s = status(&repo.0).unwrap().unwrap();
        assert_eq!(s.changes.len(), 2);
        for change in s.changes {
            assert!(stage(&repo.0, &change).is_err());
            assert!(unstage(&repo.0, &change).is_err());
        }
        repo.run(&["add", "a.kt"]);
        fs::remove_file(repo.0.join("a.kt")).unwrap();
        let before = repo.change("a.kt");
        fs::create_dir(repo.0.join("a.kt")).unwrap();
        fs::write(repo.0.join("a.kt/other"), "hidden").unwrap();
        assert!(stage(&repo.0, &before).is_err());
        assert!(!repo.change("a.kt").can_stage());
        assert!(repo.change("a.kt/other").untracked());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_gitlinks_are_ineligible() {
        let repo = Repo::new();
        repo.commit("original");
        std::os::unix::fs::symlink("a.kt", repo.0.join("link")).unwrap();
        assert!(!repo.change("link").can_stage());
        repo.run(&["add", "link"]);
        assert!(!repo.change("link").can_unstage());
        let commit = repo.command().args(["rev-parse", "HEAD"]).output().unwrap();
        let hash = std::str::from_utf8(&commit.stdout).unwrap().trim();
        repo.run(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{hash},nested"),
        ]);
        assert!(!repo.change("nested").can_unstage());
    }

    #[test]
    fn incomplete_unsafe_and_oversized_results_fail_closed() {
        for malformed in [
            "? ../escape\0",
            "? /absolute\0",
            "? truncated",
            "2 R. N... a b c d e R100 name\0",
        ] {
            assert!(
                parse(
                    format!("# branch.head main\0{malformed}").as_bytes(),
                    Path::new(".")
                )
                .is_err()
            );
        }
        let large = format!("# branch.head main\0{}", "? file\0".repeat(MAX_CHANGES + 1));
        assert!(parse(large.as_bytes(), Path::new(".")).is_err());
    }
}
