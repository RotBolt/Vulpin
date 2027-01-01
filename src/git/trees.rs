//! Discover Git worktrees and manage only checkouts created by Vulpin.
use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tree {
    pub path: PathBuf,
    pub branch: String,
    pub managed: bool,
    head: Vec<u8>,
}

const MARKER: &str = "vulpin-worktree-v1";
const LEGACY_MARKER: &str = "strand-worktree-v1";

fn storage() -> io::Result<[PathBuf; 2]> {
    let home = std::env::home_dir().ok_or_else(|| io::Error::other("No home directory"))?;
    let folders = if cfg!(target_os = "macos") {
        [
            "Library/Application Support/Vulpin/Worktrees",
            "Library/Application Support/Strand/Worktrees",
        ]
    } else {
        [
            ".local/share/vulpin/worktrees",
            ".local/share/strand/worktrees",
        ]
    };
    let home = home.canonicalize()?;
    Ok(folders.map(|folder| home.join(folder)))
}

/// Include existing checkouts created outside Vulpin, even if the user has
/// not created the managed worktree directory.
pub fn list(root: &Path) -> io::Result<Vec<Tree>> {
    let [current, previous] = storage()?;
    discover(&root.canonicalize()?, &[&current, &previous])
}

fn discover(root: &Path, bases: &[&Path]) -> io::Result<Vec<Tree>> {
    private_dir(root)?;
    let bytes = read_git(
        worktree(root).args(["worktree", "list", "--porcelain", "-z"]),
        MAX_BYTES,
        "worktree list",
    )?;
    let mut fields = bytes.split(|b| *b == 0);
    let mut result = Vec::new();
    while let Some(entry) = fields.next().filter(|e| !e.is_empty()) {
        let path = raw_path(entry.strip_prefix(b"worktree ").ok_or_else(invalid)?)?.to_owned();
        if !path.is_absolute() || result.len() == 1024 {
            return Err(invalid());
        }
        let mut branch = None;
        let mut head = Vec::new();
        let mut locked = false;
        for field in fields.by_ref().take_while(|f| !f.is_empty()) {
            if let Some(name) = field.strip_prefix(b"branch refs/heads/") {
                branch = Some(String::from_utf8_lossy(name).into_owned());
            } else if let Some(id) = field.strip_prefix(b"HEAD ") {
                head = id.to_vec();
            } else if field.starts_with(b"locked") || field.starts_with(b"prunable") {
                locked = true;
            }
        }
        let managed = !result.is_empty()
            && !locked
            && branch.is_some()
            && !head.is_empty()
            && bases.iter().any(|base| owned(&path, base).unwrap_or(false));
        result.push(Tree {
            path,
            branch: branch.unwrap_or_else(|| "(detached)".into()),
            head,
            managed,
        });
    }
    if !result.iter().any(|t| t.path == root) {
        return Err(stale());
    }
    Ok(result)
}

// Location alone cannot establish ownership. Keep the receipt in Git's
// private worktree directory, outside the user's checkout and index.
fn owned(path: &Path, base: &Path) -> io::Result<bool> {
    if path.parent() != Some(base)
        || path.canonicalize()? != path
        || !path.join(".git").symlink_metadata()?.is_file()
    {
        return Ok(false);
    }
    let dir = private_dir(path)?;
    let mut marker = dir.join(MARKER);
    let metadata = match marker.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            marker = dir.join(LEGACY_MARKER);
            marker.symlink_metadata()?
        }
        result => result?,
    };
    if !metadata.is_file() {
        return Ok(false);
    }
    let mut receipt = Vec::new();
    File::open(marker)?.take(8193).read_to_end(&mut receipt)?;
    Ok(receipt == path.as_os_str().as_encoded_bytes())
}

/// Start a new branch at the current commit. Never copy local edits or reset
/// an existing branch.
pub fn create(root: &Path, branch: &str) -> io::Result<PathBuf> {
    create_in(&root.canonicalize()?, branch, &storage()?[0])
}

fn create_in(root: &Path, branch: &str, base: &Path) -> io::Result<PathBuf> {
    let trees = discover(root, &[base])?;
    branches::validate_name(root, branch)?;
    if trees.iter().any(|t| base.starts_with(&t.path)) {
        return Err(io::Error::other(
            "Worktree storage must be outside the project",
        ));
    }
    let ancestor = base.ancestors().find(|p| p.exists()).ok_or_else(stale)?;
    if ancestor.canonicalize()? != ancestor {
        return Err(io::Error::other(
            "Worktree storage must not redirect through a link",
        ));
    }
    fs::create_dir_all(base)?;
    if base.canonicalize()? != base {
        return Err(stale());
    }
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let label: String = branch.replace('/', "-").chars().take(36).collect();
    let path = base.join(format!("{label}-{:x}", time.as_nanos()));
    fs::create_dir(&path)?;
    let result = read_git(
        worktree(root)
            .args(["-c", "gc.auto=0", "-c", "gc.worktreePruneExpire=never"])
            .args(["worktree", "add", "--quiet", "-b", branch, "--"])
            .arg(&path)
            .arg("HEAD"),
        8192,
        "worktree add",
    );
    if let Err(e) = result {
        // Git can fail after populating the checkout, e.g. a hook failure.
        // Only remove our empty reservation.
        let _ = fs::remove_dir(&path);
        return Err(e);
    }
    File::create_new(private_dir(&path)?.join(MARKER))?
        .write_all(path.as_os_str().as_encoded_bytes())?;
    Ok(path)
}

/// Keep the branch. Refuse to remove the active, foreign, locked, detached,
/// changed or dirty checkout, even if its path matched an earlier selection.
pub fn remove(root: &Path, tree: &Tree) -> io::Result<()> {
    let bases = storage()?;
    let base = bases
        .iter()
        .find(|base| tree.path.parent() == Some(base.as_path()))
        .ok_or_else(stale)?;
    remove_in(&root.canonicalize()?, tree, base)
}

fn remove_in(root: &Path, tree: &Tree, base: &Path) -> io::Result<()> {
    let bases = [base];
    if !tree.managed || tree.path == root || !discover(root, &bases)?.contains(tree) {
        return Err(stale());
    }
    let path = &tree.path;
    let dir = private_dir(path)?;
    let _lock = lock_index(&dir)?;
    branches::ensure_idle(&dir)?;
    branches::ensure_visible_paths(path)?;
    let changes = read_git(
        worktree(path).args([
            "status",
            "--porcelain=v2",
            "--no-branch",
            "--no-show-stash",
            "-z",
            "--untracked-files=all",
            "--ignored",
            "--ignore-submodules=none",
        ]),
        MAX_BYTES,
        "status",
    )?;
    if !changes.is_empty() {
        return Err(io::Error::other(
            "Worktree has changes, untracked or ignored files",
        ));
    }
    if !discover(root, &bases)?.contains(tree) {
        return Err(stale());
    }
    read_git(
        worktree(root).args(["worktree", "remove", "--"]).arg(path),
        8192,
        "worktree remove",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Repo, *};

    fn fixture() -> (Repo, Repo) {
        let mut repo = Repo::new();
        repo.0 = repo.0.canonicalize().unwrap();
        repo.run(&["config", "core.hooksPath", "/dev/null"]);
        repo.commit("base");
        let path = repo.0.with_extension("worktrees");
        fs::create_dir(&path).unwrap();
        (repo, Repo(path))
    }

    #[test]
    fn checkout_is_independent_and_removal_keeps_branch() {
        let (repo, base) = fixture();
        fs::write(repo.0.join("a.kt"), "pending").unwrap();
        let path = create_in(&repo.0, "fix/loop", &base.0).unwrap();
        assert_eq!(path.parent(), Some(base.0.as_path()));
        assert_eq!(fs::read(path.join("a.kt")).unwrap(), b"base");
        let trees = discover(&path, &[&base.0]).unwrap();
        assert_eq!(trees.len(), 2);
        let tree = trees.iter().find(|t| t.path == path).unwrap();
        assert!(tree.managed);
        assert_eq!(tree.branch, "fix/loop");
        assert!(!trees[0].managed);
        assert!(remove_in(&path, tree, &base.0).is_err());
        assert!(remove_in(&repo.0, &trees[0], &base.0).is_err());
        assert!(create_in(&repo.0, "fix/loop", &base.0).is_err());
        assert!(create_in(&repo.0, "-B", &base.0).is_err());
        assert!(create_in(&repo.0, "nested", &repo.0.join("nested")).is_err());
        let lock = lock_index(&private_dir(&path).unwrap()).unwrap();
        assert!(remove_in(&repo.0, tree, &base.0).is_err());
        drop(lock);
        remove_in(&repo.0, tree, &base.0).unwrap();
        assert!(!path.exists());
        repo.run(&["show-ref", "--verify", "refs/heads/fix/loop"]);
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"pending");
    }

    #[test]
    fn earlier_managed_checkout_is_recognized_and_removable() {
        let (repo, previous) = fixture();
        let current = Repo::new();
        let path = create_in(&repo.0, "earlier", &previous.0).unwrap();
        let private = private_dir(&path).unwrap();
        fs::rename(private.join(MARKER), private.join(LEGACY_MARKER)).unwrap();
        let entries = discover(&repo.0, &[&current.0, &previous.0]).unwrap();
        let tree = entries.iter().find(|tree| tree.path == path).unwrap();
        assert!(tree.managed);
        assert!(remove_in(&repo.0, tree, &current.0).is_err());
        remove_in(&repo.0, tree, &previous.0).unwrap();
        assert!(!path.exists());
        repo.run(&["show-ref", "--verify", "refs/heads/earlier"]);
    }

    #[test]
    fn linked_source_uses_its_own_head_and_honors_missing_receipts() {
        let (repo, base) = fixture();
        let first = create_in(&repo.0, "first", &base.0).unwrap();
        let at = first.to_str().unwrap();
        fs::write(first.join("a.kt"), "isolated").unwrap();
        repo.run(&["-C", at, "commit", "-am", "independent change"]);
        let second = create_in(&first, "second", &base.0).unwrap();
        assert_eq!(fs::read(second.join("a.kt")).unwrap(), b"isolated");
        assert_eq!(fs::read(repo.0.join("a.kt")).unwrap(), b"base");
        let trees = discover(&repo.0, &[&base.0]).unwrap();
        let tree = trees.iter().find(|t| t.path == second).unwrap();
        assert!(tree.managed);
        fs::remove_file(private_dir(&second).unwrap().join(MARKER)).unwrap();
        assert!(remove_in(&first, tree, &base.0).is_err());
        assert_eq!(fs::read(second.join("a.kt")).unwrap(), b"isolated");
    }

    #[test]
    fn refuse_ignored_untracked_hidden_staged_and_modified_contents() {
        let (repo, base) = fixture();
        let path = create_in(&repo.0, "safe", &base.0).unwrap();
        let tree = discover(&repo.0, &[&base.0]).unwrap().remove(1);
        let remove = || remove_in(&repo.0, &tree, &base.0);
        fs::write(repo.0.join(".git/info/exclude"), "*.log\n").unwrap();
        for name in ["ignored.log", "new.txt"] {
            fs::write(path.join(name), "keep").unwrap();
            assert!(remove().is_err());
            assert_eq!(fs::read(path.join(name)).unwrap(), b"keep");
            fs::remove_file(path.join(name)).unwrap();
        }
        let at = path.to_str().unwrap();
        repo.run(&["-C", at, "update-index", "--assume-unchanged", "a.kt"]);
        fs::write(path.join("a.kt"), "different").unwrap();
        assert!(remove().is_err());
        repo.run(&["-C", at, "update-index", "--no-assume-unchanged", "a.kt"]);
        assert!(remove().is_err());
        repo.run(&["-C", at, "add", "a.kt"]);
        assert!(remove().is_err());
        assert_eq!(fs::read(path.join("a.kt")).unwrap(), b"different");
    }

    #[test]
    fn reject_foreign_receipt_locked_and_revised_checkouts() {
        let (repo, base) = fixture();
        let external = base.0.join("other\nfolder");
        repo.run(&[
            "worktree",
            "add",
            "-b",
            "external",
            external.to_str().unwrap(),
        ]);
        let tree = discover(&repo.0, &[&base.0]).unwrap().remove(1);
        assert_eq!(tree.path, external);
        assert!(!tree.managed);
        assert!(remove_in(&repo.0, &tree, &base.0).is_err());
        fs::remove_dir_all(&external).unwrap();
        let path = create_in(&repo.0, "job", &base.0).unwrap();
        let trees = discover(&repo.0, &[&base.0]).unwrap();
        assert!(trees.iter().any(|t| t.path == external));
        let tree = trees.iter().find(|t| t.path == path).unwrap();
        let at = path.to_str().unwrap();
        repo.run(&["worktree", "lock", at]);
        assert!(remove_in(&repo.0, tree, &base.0).is_err());
        repo.run(&["worktree", "unlock", at]);
        repo.run(&["-C", at, "commit", "--allow-empty", "-m", "advance"]);
        assert!(remove_in(&repo.0, tree, &base.0).is_err());
        assert!(path.is_dir());
    }
}
