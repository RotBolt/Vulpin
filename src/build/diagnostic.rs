use crate::Project;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// Paths are project-relative. The Kotlin compiler reports 1-based lines
/// and columns measured in UTF-16 code units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub severity: Severity,
}

impl Diagnostic {
    /// Reject stale positions and columns inside a surrogate pair.
    pub fn offset(&self, text: &str) -> Option<usize> {
        let mut lines = text.split_inclusive('\n');
        let mut start = 0;
        for _ in 1..self.line {
            let previous = lines.next()?;
            if !previous.ends_with('\n') {
                return None;
            }
            start += previous.len();
        }
        let mut remaining = self.column.checked_sub(1)?;
        let mut offset = start;
        for ch in lines
            .next()
            .unwrap_or("")
            .trim_end_matches(['\r', '\n'])
            .chars()
        {
            if remaining == 0 {
                break;
            }
            remaining = remaining.checked_sub(ch.len_utf16())?;
            offset += ch.len_utf8();
        }
        (remaining == 0 && self.line > 0).then_some(offset)
    }
}

fn local_path(project: &Project, raw: &str) -> Option<PathBuf> {
    let mut decoded = Vec::new();
    let path = if let Some(uri) = raw.strip_prefix("file:") {
        let local = uri.strip_prefix("//").unwrap_or(uri);
        if !local.starts_with('/') {
            return None;
        }
        let mut bytes = local.bytes();
        while let Some(b) = bytes.next() {
            decoded.push(if b == b'%' {
                let hi = (bytes.next()? as char).to_digit(16)?;
                let lo = (bytes.next()? as char).to_digit(16)?;
                (hi * 16 + lo) as u8
            } else {
                b
            });
        }
        Path::new(std::str::from_utf8(&decoded).ok()?)
    } else {
        Path::new(raw)
    };
    let relative = if path.is_absolute() {
        path.strip_prefix(&project.0).ok()?
    } else {
        path
    };
    project
        .resolve(relative)
        .ok()?
        .is_file()
        .then(|| relative.to_owned())
}

fn severity(line: &str) -> (Option<Severity>, &str) {
    for (tag, kind) in [
        ("e:", Severity::Error),
        ("error:", Severity::Error),
        ("ERROR:", Severity::Error),
        ("w:", Severity::Warning),
        ("warning:", Severity::Warning),
        ("WARNING:", Severity::Warning),
    ] {
        if let Some(rest) = line.strip_prefix(tag) {
            return (Some(kind), rest.trim_start());
        }
    }
    (None, line)
}

fn number(value: &str) -> Option<(usize, &str)> {
    let end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let n = value[..end].parse().ok()?;
    (n > 0).then_some((n, &value[end..]))
}

fn location(raw: &str) -> Option<(usize, usize, &str)> {
    if let Some(pair) = raw.trim_start().strip_prefix('(') {
        let (line, rest) = number(pair)?;
        let (column, rest) = number(rest.strip_prefix(',')?.trim_start())?;
        return Some((line, column, rest.strip_prefix(')')?));
    }
    let (line, rest) = number(raw)?;
    let rest = rest.strip_prefix(':')?;
    let (column, rest) = number(rest).unwrap_or((1, rest));
    Some((line, column, rest))
}

pub(super) fn parse(project: &Project, line: &str) -> Option<Diagnostic> {
    let line = line.trim();
    for kind in ["Build file", "Settings file", "Script"] {
        if let Some(value) = line.strip_prefix(kind).and_then(|s| s.strip_prefix(" '")) {
            let (file, line) = value.rsplit_once("' line: ")?;
            let (line, _) = number(line)?;
            return Some(Diagnostic {
                path: local_path(project, file)?,
                line,
                column: 1,
                severity: Severity::Error,
                message: format!("{kind} failed. See Gradle output."),
            });
        }
    }
    let (prefix, rest) = severity(line);
    // K2 file:///...:line:column, K1 path: (line, column), javac and kotlinc.
    for (index, _) in rest.match_indices(':') {
        let Some((line, column, msg)) = location(&rest[index + 1..]) else {
            continue;
        };
        let (suffix, message) = severity(msg.trim_start_matches([' ', ':', '\t']));
        let severity = prefix.or(suffix)?;
        return Some(Diagnostic {
            path: local_path(project, &rest[..index])?,
            line,
            column,
            severity,
            message: message.to_owned(),
        });
    }
    None
}
