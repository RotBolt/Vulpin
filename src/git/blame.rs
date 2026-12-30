//! Line attribution for the saved working file. Run on a worker.
use super::*;

#[derive(Clone, Debug)]
pub struct Line {
    /// Empty for working changes that have no commit.
    pub oid: String,
    pub author: String,
    pub date: String,
    pub subject: String,
    /// Name at the attributed commit, which can predate a rename.
    pub path: PathBuf,
    pub text: String,
}

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Git blame record")
}

pub fn lines(root: &Path, file: &Path) -> io::Result<Vec<Line>> {
    let root = root.canonicalize()?;
    private_dir(&root)?;
    if file.as_os_str().is_empty()
        || !file
            .components()
            .all(|c| matches!(c, Component::Normal(name) if name != ".git"))
    {
        return Err(io::Error::other("Choose a project-relative file"));
    }
    let initial = disk(&root, file);
    if !matches!(
        initial,
        Disk::File {
            size: 0..=524_288,
            ..
        }
    ) {
        return Err(io::Error::other("Blame needs a regular file up to 512 KiB"));
    }
    let tracked = read_git(
        worktree(&root).args(["ls-files", "-z", "--"]).arg(file),
        8192,
        "tracked file",
    )?;
    if tracked.strip_suffix(&[0]) != Some(file.as_os_str().as_encoded_bytes()) {
        return Err(io::Error::other(
            "Blame needs a tracked file without conflicts",
        ));
    }
    let saved = crate::Project(root.clone()).read(file)?.saved;
    if saved.lines().count() > 10_000 || saved.lines().any(|line| line.len() > 4096) {
        return Err(io::Error::other(
            "Blame supports 10,000 lines up to 4,096 bytes each",
        ));
    }
    if !worktree(&root)
        .args(["rev-parse", "--quiet", "--verify", "HEAD"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success()
    {
        return Err(io::Error::other(
            "Create the first commit before using blame",
        ));
    }
    let bytes = read_git(
        worktree(&root)
            .args([
                "-c",
                "core.quotePath=true",
                "blame",
                "--line-porcelain",
                "--no-textconv",
                "--encoding=UTF-8",
                "--",
            ])
            .arg(file),
        MAX_BYTES,
        "blame",
    )?;
    if disk(&root, file) != initial {
        return Err(stale());
    }
    parse(&bytes, &saved)
}

// Git quotes unusual filename bytes with C escapes even in porcelain format.
fn filename(value: &str) -> io::Result<PathBuf> {
    let Some(quoted) = value.strip_prefix('"') else {
        return path(value.as_bytes());
    };
    let mut bytes = quoted.strip_suffix('"').ok_or_else(malformed)?.bytes();
    let mut decoded = Vec::new();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            decoded.push(b);
            continue;
        }
        decoded.push(match bytes.next().ok_or_else(malformed)? {
            b'a' => 7,
            b'b' => 8,
            b't' => 9,
            b'n' => 10,
            b'v' => 11,
            b'f' => 12,
            b'r' => 13,
            c @ (b'\\' | b'"') => c,
            a @ b'0'..=b'3' => {
                let mut digit = || match bytes.next() {
                    Some(c @ b'0'..=b'7') => Ok(c - b'0'),
                    _ => Err(malformed()),
                };
                (a - b'0') * 64 + digit()? * 8 + digit()?
            }
            _ => return Err(malformed()),
        });
    }
    if decoded.contains(&0) {
        return Err(malformed());
    }
    path(&decoded)
}

// Porcelain always uses epoch seconds and an offset, regardless of --date.
// Work in March-based Gregorian 400-year cycles so leap days end the year.
fn author_date(time: &str, zone: &str) -> io::Result<String> {
    let [sign @ (b'+' | b'-'), a, b, c, d] = *zone.as_bytes() else {
        return Err(malformed());
    };
    if ![a, b, c, d].iter().all(u8::is_ascii_digit) {
        return Err(malformed());
    }
    let hours = (a - b'0') * 10 + (b - b'0');
    let minutes = (c - b'0') * 10 + (d - b'0');
    if hours > 23 || minutes > 59 {
        return Err(malformed());
    }
    let offset =
        (i64::from(hours) * 3600 + i64::from(minutes) * 60) * if sign == b'-' { -1 } else { 1 };
    let seconds = time
        .parse::<i64>()
        .map_err(|_| malformed())?
        .checked_add(offset)
        .ok_or_else(malformed)?;
    let days = seconds.div_euclid(86400) + 719468;
    let era = days.div_euclid(146097);
    let day = days.rem_euclid(146097);
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let ordinal = day - (365 * year + year / 4 - year / 100);
    let m = (5 * ordinal + 2) / 153;
    let d = ordinal - (153 * m + 2) / 5 + 1;
    let month = if m < 10 { m + 3 } else { m - 9 };
    let year = era * 400 + year + i64::from(month <= 2);
    if !(0..=9999).contains(&year) {
        return Err(malformed());
    }
    Ok(format!("{year:04}-{month:02}-{d:02}"))
}

fn parse(data: &[u8], saved: &str) -> io::Result<Vec<Line>> {
    let text = std::str::from_utf8(data).map_err(|_| malformed())?;
    let mut records = text.lines();
    let mut result = Vec::new();
    for (i, expected) in saved.lines().enumerate() {
        let mut header = records
            .next()
            .ok_or_else(malformed)?
            .split_ascii_whitespace();
        let id = header.next().ok_or_else(malformed)?;
        if !matches!(id.len(), 40 | 64)
            || !id.as_bytes().iter().all(u8::is_ascii_hexdigit)
            || header.nth(1).and_then(|s| s.parse::<usize>().ok()) != Some(i + 1)
        {
            return Err(malformed());
        }
        let (mut author, mut time, mut zone, mut subject, mut source) = (None, "", "", None, None);
        loop {
            let line = records.next().ok_or_else(malformed)?;
            if let Some(content) = line.strip_prefix('\t') {
                // Git filters and concurrent writes must never shift attribution.
                if content != expected {
                    return Err(stale());
                }
                break;
            }
            match line.split_once(' ') {
                Some(("author", v)) => author = Some(v),
                Some(("author-time", v)) => time = v,
                Some(("author-tz", v)) => zone = v,
                Some(("summary", v)) => subject = Some(v),
                Some(("filename", v)) => source = Some(filename(v)?),
                _ => {}
            }
        }
        let local = id.bytes().all(|c| c == b'0');
        result.push(Line {
            oid: if local { String::new() } else { id.to_owned() },
            author: if local {
                "Uncommitted"
            } else {
                author.ok_or_else(malformed)?
            }
            .to_owned(),
            date: if local {
                String::new()
            } else {
                author_date(time, zone)?
            },
            subject: if local {
                "Saved changes"
            } else {
                subject.ok_or_else(malformed)?
            }
            .to_owned(),
            path: source.ok_or_else(malformed)?,
            text: expected.to_owned(),
        });
    }
    if records.next().is_some() {
        return Err(stale());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::Repo;

    #[test]
    fn saved_changes_and_renamed_sources_are_distinct() {
        let r = Repo::new();
        let old = "data \"a\"\\\t\nλ.kt";
        let new = ":(glob)*.kt";
        fs::write(r.0.join(old), "one\n\ttwo\nthree\n").unwrap();
        r.run(&["add", "."]);
        r.run(&[
            "commit",
            "-m",
            "First lines",
            "--date=2000-02-29T23:59:00-0400",
        ]);
        let first = String::from_utf8(
            r.command()
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        r.run(&["mv", old, new]);
        r.run(&["commit", "-m", "Rename"]);
        fs::write(r.0.join(new), "one\n\tnext\nthree\n").unwrap();
        r.run(&[
            "commit",
            "-am",
            "New value",
            "--author=Robin <dev@example.invalid>",
        ]);
        fs::write(r.0.join(new), "one\n\tnext\nstaged\n").unwrap();
        r.run(&["add", "."]);
        fs::write(r.0.join(new), "one\n\tnext\nstaged\nlocal").unwrap();
        let rows = lines(&r.0, Path::new(new)).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].oid, first.trim());
        assert_eq!(rows[0].path, Path::new(old));
        assert_eq!(rows[0].subject, "First lines");
        assert_eq!(rows[0].date, "2000-02-29");
        assert_eq!(rows[1].author, "Robin");
        assert_eq!(rows[1].path, Path::new(new));
        assert_eq!(rows[1].text, "\tnext");
        assert_eq!(rows[2].text, "staged");
        assert_eq!(rows[3].text, "local");
        assert!(
            rows[2..]
                .iter()
                .all(|l| l.oid.is_empty() && l.date.is_empty())
        );
    }

    #[test]
    fn refuses_untracked_binary_oversized_and_unsafe_files() {
        let r = Repo::new();
        let p = Path::new("a.kt");
        let write = |text: &str| fs::write(r.0.join(p), text).unwrap();
        write("a\n");
        assert!(lines(&r.0, p).is_err());
        r.run(&["add", "a.kt"]);
        assert!(lines(&r.0, p).is_err());
        r.commit("abc\n");
        assert!(lines(&r.0, Path::new("../a.kt")).is_err());
        assert!(lines(&r.0, Path::new(".git/config")).is_err());
        for source in ["a\0b".to_owned(), "x".repeat(4097), "\n".repeat(10_001)] {
            write(&source);
            assert!(lines(&r.0, p).is_err());
        }
        write("");
        assert!(lines(&r.0, p).unwrap().is_empty());
        #[cfg(unix)]
        {
            fs::remove_file(r.0.join(p)).unwrap();
            std::os::unix::fs::symlink(".git/config", r.0.join(p)).unwrap();
            assert!(lines(&r.0, p).is_err());
        }
    }

    #[test]
    fn date_rollovers_and_stale_or_invalid_records() {
        assert_eq!(author_date("0", "-0330").unwrap(), "1969-12-31");
        assert_eq!(author_date("86399", "+0530").unwrap(), "1970-01-02");
        assert_eq!(author_date("951782400", "+0000").unwrap(), "2000-02-29");
        assert!(author_date("0", "+0060").is_err());
        let record = format!("{} 1 1 1\nfilename a.kt\n\tab\n", "0".repeat(64));
        assert_eq!(parse(record.as_bytes(), "ab").unwrap()[0].text, "ab");
        assert!(parse(record.as_bytes(), "cd").is_err());
        assert!(parse(record.as_bytes(), "ab\ncd").is_err());
        assert!(filename("\"\\056\\056/b\"").is_err());
        assert!(filename("\"\\777\"").is_err());
    }
}
