//! Review both unmerged blobs, edit only in the live buffer and stage the
//! exact saved result. Run Git operations on a worker.
use super::*;
use std::ops::Range;

const LIMIT: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub path: PathBuf,
    pub ours: String,
    pub theirs: String,
    pub working: String,
    change: Change,
    index: Disk,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Ours,
    Theirs,
    Both,
}

fn marker(line: &str) -> Option<(u8, usize)> {
    let kind = *line.as_bytes().first()?;
    if !matches!(kind, b'<' | b'|' | b'=' | b'>') {
        return None;
    }
    let len = line.bytes().take_while(|&b| b == kind).count();
    (len >= 7).then_some((kind, len))
}

pub fn has_markers(text: &str) -> bool {
    text.lines().any(|line| marker(line.trim_start()).is_some())
}

struct Block {
    full: Range<usize>,
    ours: Range<usize>,
    theirs: Range<usize>,
}

// Retain byte offsets so a user can resolve just one block without
// reconstructing adjacent text, including CRLF line endings and Unicode.
fn parse_blocks(text: &str) -> io::Result<Vec<Block>> {
    let malformed = || io::Error::other("Incomplete or ambiguous conflict. Edit it manually.");
    let mut result = vec![];
    let mut offset = 0;
    let mut width = 0;
    let mut markers = text.split_inclusive('\n').filter_map(|line| {
        let start = offset;
        offset += line.len();
        let (kind, len) = marker(line.trim_start())?;
        if width == 0 {
            width = len;
        }
        let suffix = line.trim_start()[len..].trim_end();
        let valid = width == len
            && line.starts_with(kind as char)
            && (suffix.is_empty() || (kind != b'=' && suffix.starts_with(' ')));
        Some(if valid {
            Ok((kind, start..offset))
        } else {
            Err(malformed())
        })
    });
    while let Some(open) = markers.next() {
        let (b'<', start) = open? else {
            return Err(malformed());
        };
        let (kind, middle) = markers.next().ok_or_else(malformed)??;
        let ours = start.end..middle.start;
        let separator = match kind {
            b'|' => {
                let (b'=', sep) = markers.next().ok_or_else(malformed)?? else {
                    return Err(malformed());
                };
                sep
            }
            b'=' => middle,
            _ => return Err(malformed()),
        };
        let (b'>', end) = markers.next().ok_or_else(malformed)?? else {
            return Err(malformed());
        };
        result.push(Block {
            full: start.start..end.end,
            ours,
            theirs: separator.end..end.start,
        });
    }
    Ok(result)
}

pub fn blocks(text: &str) -> io::Result<Vec<Range<usize>>> {
    Ok(parse_blocks(text)?.into_iter().map(|b| b.full).collect())
}

/// Keep all material outside the marked blocks, including automatic merges
/// and previous hand edits. Reject broken or nested blocks as a unit.
pub fn resolve(text: &str, choice: Choice) -> io::Result<String> {
    let blocks = parse_blocks(text)?;
    if blocks.is_empty() {
        return Err(io::Error::other("No conflict markers found"));
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    for block in blocks {
        output.push_str(&text[cursor..block.full.start]);
        if choice != Choice::Theirs {
            output.push_str(&text[block.ours]);
        }
        if choice != Choice::Ours {
            output.push_str(&text[block.theirs]);
        }
        cursor = block.full.end;
    }
    output.push_str(&text[cursor..]);
    Ok(output)
}

fn validate(text: String) -> io::Result<String> {
    if text.contains('\0')
        || text.len() > LIMIT
        || text.lines().count() > 4096
        || text.lines().any(|l| l.len() > 4096)
    {
        return Err(io::Error::other("Review binary or large conflicts in Git"));
    }
    Ok(text)
}

fn blob(root: &Path, oid: &[u8]) -> io::Result<String> {
    if !matches!(oid.len(), 40 | 64) || !oid.iter().all(u8::is_ascii_hexdigit) {
        return Err(invalid());
    }
    let bytes = read_git(
        worktree(root)
            .args(["--no-replace-objects", "cat-file", "blob"])
            .arg(std::str::from_utf8(oid).map_err(|_| invalid())?),
        LIMIT,
        "conflict file",
    )?;
    validate(
        String::from_utf8(bytes)
            .map_err(|_| io::Error::other("Resolve non-UTF-8 conflicts in Git"))?,
    )
}

fn index_stamp(dir: &Path) -> Disk {
    disk(dir, Path::new("index"))
}

pub fn review(root: &Path, change: &Change) -> io::Result<Review> {
    let root = root.canonicalize()?;
    if change.source.root != root || !change.conflicted() {
        return Err(stale());
    }
    let dir = private_dir(&root)?;
    let index = index_stamp(&dir);
    let status = status(&root)?.ok_or_else(stale)?;
    if !status.changes.contains(change) {
        return Err(stale());
    }
    // Porcelain v2 unmerged entries carry exact stage IDs, even for AA
    // where there is no common ancestor. Split only the fixed fields.
    let fields: Vec<_> = change.record.splitn(11, |&b| b == b' ').collect();
    let [
        b"u",
        b"UU" | b"AA",
        b"N...",
        base,
        ours,
        theirs,
        mode,
        _,
        left,
        right,
        _,
    ] = fields.as_slice()
    else {
        return Err(io::Error::other(
            "Resolve delete or rename conflicts in Git",
        ));
    };
    if !matches!(*mode, b"100644" | b"100755")
        || ours != mode
        || theirs != mode
        || (*base != b"000000" && base != mode)
        || !matches!(change.disk, Disk::File { size, .. } if size <= LIMIT as u64)
        || !matches!(index, Disk::File { .. })
    {
        return Err(io::Error::other(
            "Choose a regular text conflict up to 128 KiB without mode changes",
        ));
    }
    // Short markers could otherwise be mistaken for ordinary text.
    let attr = read_git(
        worktree(&root)
            .args(["check-attr", "-z", "conflict-marker-size", "--"])
            .arg(&change.path),
        8192,
        "conflict marker size",
    )?;
    let size = attr.split(|&c| c == 0).nth(2).ok_or_else(invalid)?;
    if !matches!(size, b"unspecified" | b"unset" | b"set")
        && !std::str::from_utf8(size)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|n| n >= 7)
    {
        return Err(io::Error::other(
            "Resolve custom short conflict markers in Git",
        ));
    }
    let review = Review {
        path: change.path.clone(),
        ours: blob(&root, left)?,
        theirs: blob(&root, right)?,
        working: validate(crate::Project(root.clone()).read(&change.path)?.saved)?,
        change: change.clone(),
        index,
    };
    if index_stamp(&dir) != review.index || disk(&root, &review.path) != change.disk {
        return Err(stale());
    }
    Ok(review)
}

/// A resolution updates only the index. The editor owns working file writes.
pub fn stage(root: &Path, reviewed: &Review) -> io::Result<()> {
    if has_markers(&reviewed.working) {
        return Err(io::Error::other(
            "Remove conflict markers and save before staging",
        ));
    }
    let root = root.canonicalize()?;
    if reviewed.change.source.root != root {
        return Err(stale());
    }
    let dir = private_dir(&root)?;
    let _lock = lock_index(&dir)?;
    if &review(&root, &reviewed.change)? != reviewed {
        return Err(stale());
    }
    let copy = copy_index(&dir)?;
    let temp = copy.0.join("index");
    let command = || {
        let mut cmd = worktree(&root);
        cmd.env("GIT_INDEX_FILE", &temp);
        cmd
    };
    read_git(
        command()
            .args(["update-index", "--add", "--"])
            .arg(&reviewed.path),
        4096,
        "conflict resolution",
    )?;
    // Reject unexpected normalization or clean-filter output. Only promote
    // an index containing one stage-zero entry with the exact reviewed text.
    let entries = read_git(
        command()
            .args(["ls-files", "--stage", "-z", "--"])
            .arg(&reviewed.path),
        8192,
        "resolved entry",
    )?;
    let tab = entries.iter().position(|&b| b == b'\t').ok_or_else(stale)?;
    let mut fields = entries[..tab].split(|&b| b == b' ');
    let mode = fields.next().ok_or_else(stale)?;
    let oid = fields.next().ok_or_else(stale)?;
    if fields.next() != Some(&b"0"[..])
        || entries[tab + 1..].strip_suffix(&[0])
            != Some(reviewed.path.as_os_str().as_encoded_bytes())
        || reviewed.change.record.split(|&b| b == b' ').nth(6) != Some(mode)
        || blob(&root, oid)? != reviewed.working
        || index_stamp(&dir) != reviewed.index
        || disk(&root, &reviewed.path) != reviewed.change.disk
    {
        return Err(io::Error::other(
            "Resolution changed during staging. Check Git filters and refresh.",
        ));
    }
    fs::rename(temp, dir.join("index"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repo;

    fn conflict() -> Repo {
        let repo = Repo::new();
        repo.commit("base\n");
        repo.run(&["checkout", "-b", "side"]);
        repo.commit("theirs\n");
        repo.run(&["checkout", "main"]);
        repo.commit("ours\n");
        let merge = repo.command().args(["merge", "side"]).output().unwrap();
        assert_eq!(merge.status.code(), Some(1));
        repo
    }

    #[test]
    fn choices_preserve_context_line_endings_and_other_blocks() {
        let first = "<<<<<<< HEAD\r\na\r\n||||||| base\r\nx\r\n=======\r\nb\r\n>>>>>>> side\r\n";
        let second = "<<<<<<<\n=======\nλ\n>>>>>>> side";
        let input = format!("🙂\n{first}automatic\n{second}");
        let ranges = blocks(&input).unwrap();
        assert_eq!(ranges.len(), 2);
        assert_eq!(&input[ranges[0].clone()], first);
        assert_eq!(&input[ranges[1].clone()], second);
        let mut mixed = input.clone();
        for (range, choice) in ranges.into_iter().zip([Choice::Ours, Choice::Theirs]).rev() {
            let result = resolve(&mixed[range.clone()], choice).unwrap();
            mixed.replace_range(range, &result);
        }
        assert_eq!(mixed, "🙂\na\r\nautomatic\nλ\n");
        assert_eq!(
            resolve(&input, Choice::Both).unwrap(),
            "🙂\na\r\nb\r\nautomatic\nλ\n"
        );
        assert_eq!(
            resolve(&input, Choice::Ours).unwrap(),
            "🙂\na\r\nautomatic\n"
        );
        assert!(!has_markers(&mixed));
        assert!(blocks(&mixed).unwrap().is_empty());
    }

    #[test]
    fn malformed_blocks_fail_closed() {
        for input in [
            "<<<<<<<\n=======\n",
            "=======\n>>>>>>>",
            "<<<<<<<\n<<<<<<<\n=======\n>>>>>>>\n>>>>>>>",
            "<<<<<<<\n========\n>>>>>>>",
            "　<<<<<<<\n=======\n>>>>>>>",
            "<<<<<<<\n=======\n>>>>>>>\n|||||||",
        ] {
            assert!(has_markers(input));
            assert!(blocks(input).is_err());
            assert!(resolve(input, Choice::Both).is_err());
        }
    }

    #[test]
    fn review_then_stage_manual_text_leaves_disk_and_other_paths_intact() {
        let r = conflict();
        let file = r.0.join("a.kt");
        let review_file = || review(&r.0, &r.change("a.kt")).unwrap();
        let before = review_file();
        assert_eq!(before.ours, "ours\n");
        assert_eq!(before.theirs, "theirs\n");
        assert_eq!(before.working, fs::read_to_string(&file).unwrap());
        assert_eq!(
            resolve(&before.working, Choice::Theirs).unwrap(),
            before.theirs
        );
        assert!(stage(&r.0, &before).is_err());
        assert!(r.change("a.kt").conflicted());
        fs::write(r.0.join("other"), "staged").unwrap();
        r.run(&["add", "other"]);
        fs::write(r.0.join("other"), "not staged").unwrap();
        let saved = "ours\n// reviewed\ntheirs\n";
        fs::write(&file, saved).unwrap();
        let after = review_file();
        stage(&r.0, &after).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), saved);
        assert!(r.change("a.kt").staged());
        let show = |path| r.command().args(["show", path]).output().unwrap().stdout;
        assert_eq!(show(":a.kt"), saved.as_bytes());
        assert_eq!(show(":other"), b"staged");
        assert_eq!(fs::read(r.0.join("other")).unwrap(), b"not staged");
        assert!(r.0.join(".git/MERGE_HEAD").is_file());
        assert!(stage(&r.0, &after).is_err());
    }

    #[test]
    fn reject_stale_disk_index_root_and_lock() {
        let r = conflict();
        let file = r.0.join("a.kt");
        fs::write(&file, "manual\n").unwrap();
        let before = review(&r.0, &r.change("a.kt")).unwrap();
        let lock = r.0.join(".git/index.lock");
        fs::write(&lock, "other writer").unwrap();
        assert!(stage(&r.0, &before).is_err());
        assert_eq!(fs::read(&lock).unwrap(), b"other writer");
        fs::remove_file(&lock).unwrap();
        assert!(stage(&Repo::new().0, &before).is_err());
        fs::write(r.0.join("b.kt"), "new").unwrap();
        r.run(&["add", "b.kt"]);
        assert!(stage(&r.0, &before).is_err());
        let updated = review(&r.0, &r.change("a.kt")).unwrap();
        fs::write(&file, "newer\n").unwrap();
        assert!(stage(&r.0, &updated).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"newer\n");
        assert!(r.change("a.kt").conflicted());
        assert!(r.change("b.kt").staged());
    }

    #[test]
    fn refuse_short_markers_binary_oversized_and_clean_filtered_content() {
        let r = conflict();
        let file = r.0.join("a.kt");
        let attrs = r.0.join(".gitattributes");
        let read = || review(&r.0, &r.change("a.kt"));
        fs::write(&attrs, "a.kt conflict-marker-size=5\n").unwrap();
        assert!(read().is_err());
        fs::write(&attrs, "a.kt text\n").unwrap();
        fs::write(&file, "a\0b").unwrap();
        assert!(read().is_err());
        fs::write(&file, vec![b'x'; LIMIT + 1]).unwrap();
        assert!(read().is_err());
        fs::write(&file, "resolved\r\n").unwrap();
        let item = read().unwrap();
        assert!(stage(&r.0, &item).is_err());
        assert!(r.change("a.kt").conflicted());
        assert_eq!(fs::read(&file).unwrap(), b"resolved\r\n");
    }
}
