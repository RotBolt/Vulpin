//! Only Git-generated, reviewed patches can reach the temporary index.
use super::*;
use std::process::ExitStatus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    header: Arc<str>,
    body: Arc<str>,
    staged: bool,
}

impl Hunk {
    pub fn text(&self) -> &str {
        &self.body
    }
    pub fn staged(&self) -> bool {
        self.staged
    }

    // Ignore the new line number, which can shift when an earlier hunk is
    // staged. Require the same starting point in HEAD and identical context.
    fn matches_disk(&self, other: &Hunk) -> bool {
        self.body.split_ascii_whitespace().nth(1) == other.body.split_ascii_whitespace().nth(1)
            && self.body.split_once('\n').map(|v| v.1) == other.body.split_once('\n').map(|v| v.1)
    }

    pub(super) fn apply(
        &self,
        root: &Path,
        change: &Change,
        mut cmd: Command,
    ) -> io::Result<ExitStatus> {
        if !hunks(root, change)?.contains(self) {
            return Err(stale());
        }
        cmd.args(["apply", "--cached", "--whitespace=nowarn"]);
        if self.staged {
            cmd.arg("--reverse");
        }
        let mut child = cmd.arg("-").stdin(Stdio::piped()).spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let result = input
            .write_all(self.header.as_bytes())
            .and_then(|_| input.write_all(self.body.as_bytes()));
        drop(input);
        let status = child.wait()?;
        result?;
        Ok(status)
    }
}

/// Return the selected file's staged and unstaged text hunks. A partial
/// index may contain edits absent from disk. Never offer to overwrite them.
pub fn hunks(root: &Path, change: &Change) -> io::Result<Vec<Hunk>> {
    let root = root.canonicalize()?;
    if !change.supports_hunks()
        || change.source.root != root
        || disk(&root, &change.path) != change.disk
    {
        return Err(stale());
    }
    let mut result = Vec::new();
    if change.staged() {
        result = diff(&root, change, Some("--cached"))?;
        if change.unstaged() {
            let disk = diff(&root, change, Some("HEAD"))?;
            if !result
                .iter()
                .all(|h| disk.iter().any(|d| h.matches_disk(d)))
            {
                return Err(io::Error::other(
                    "Overlapping or index-only edits. Review in Git.",
                ));
            }
        }
    }
    if change.unstaged() {
        result.extend(diff(&root, change, None)?);
    }
    Ok(result)
}

pub fn apply_hunk(root: &Path, change: &Change, hunk: &Hunk) -> io::Result<()> {
    update(root, change, Edit::Hunk(hunk))
}

fn diff(root: &Path, change: &Change, comparison: Option<&str>) -> io::Result<Vec<Hunk>> {
    let mut cmd = worktree(root);
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=3",
        "--no-relative",
    ])
    .args(comparison)
    .arg("--")
    .arg(&change.path);
    let bytes = read_git(&mut cmd, 64 * 1024, "diff")?;
    let unsupported = || io::Error::other("Hunks require a UTF-8 text diff without mode changes");
    let text = std::str::from_utf8(&bytes).map_err(|_| unsupported())?;
    if text.lines().count() > 400 || text.lines().any(|l| l.len() > 2048) {
        return Err(io::Error::other("Diff too large for inline review"));
    }
    let mut starts = text.match_indices("\n@@ ").map(|(i, _)| i + 1).peekable();
    let header: Arc<str> = text[..*starts.peek().ok_or_else(unsupported)?].into();
    if header
        .lines()
        .any(|line| line.starts_with("old mode ") || line.starts_with("new mode "))
    {
        return Err(unsupported());
    }
    let mut result = Vec::new();
    while let Some(start) = starts.next() {
        let end = starts.peek().copied().unwrap_or(text.len());
        result.push(Hunk {
            header: header.clone(),
            body: text[start..end].into(),
            staged: comparison == Some("--cached"),
        });
    }
    Ok(result)
}
