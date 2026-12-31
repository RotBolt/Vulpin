//! On-demand FIR reference queries and validation of reviewed, single-buffer edits.
use super::*;
use crate::kotlin::Results;
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct ReferenceReport {
    pub subject: String,
    pub definition: Option<Hit>,
    pub hits: Vec<Hit>,
    pub truncated: bool,
    pub(super) renameable: bool,
}

impl Session {
    pub fn references<T: Display>(
        &mut self,
        project: &Project,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<ReferenceReport> {
        let snapshots = project.kotlin_snapshots(active, live, scope, cancel)?;
        let result = self.query(
            project,
            snapshots,
            active,
            offset,
            Request::References,
            scope,
            cancel,
        )?;
        Ok(result.references)
    }

    /// Validate the replacement against an isolated snapshot with the same
    /// compiler scope. The caller must still compare the editor revision.
    pub fn verify_rename<T: Display>(
        &mut self,
        project: &Project,
        plan: &RenamePlan,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let mut snapshots = project.kotlin_snapshots(&plan.path, live, scope, cancel)?;
        let target = snapshots
            .iter_mut()
            .find(|snapshot| snapshot.path == plan.path)
            .ok_or_else(|| err("Missing rename source"))?;
        target.text.clone_from(&plan.text);
        let result = self
            .query(
                project,
                snapshots,
                &plan.path,
                plan.definition.start,
                Request::References,
                scope,
                cancel,
            )?
            .references;
        if result.renameable
            && !result.truncated
            && result.subject == plan.name
            && result
                .definition
                .is_some_and(|hit| hit.path == plan.path && hit.range == plan.definition)
            && result.hits.iter().all(|hit| hit.path == plan.path)
            && result
                .hits
                .iter()
                .map(|hit| &hit.range)
                .eq(&plan.references)
        {
            return Ok(());
        }
        Err(err(
            "The new name changes resolution or introduces compiler errors",
        ))
    }
}

impl ReferenceReport {
    pub fn into_results(self) -> Results {
        Results {
            subject: self.subject,
            hits: self.hits,
            truncated: self.truncated,
            ..Default::default()
        }
    }

    pub fn can_rename(&self, active: &Path) -> bool {
        self.renameable
            && !self.truncated
            && self
                .definition
                .as_ref()
                .is_some_and(|hit| hit.path == active && hit.text == self.subject)
            && self
                .hits
                .iter()
                .all(|hit| hit.path == active && hit.text == self.subject)
    }

    pub fn rename(&self, active: &Path, source: &str, new_name: &str) -> io::Result<RenamePlan> {
        if !self.can_rename(active) {
            return Err(err(
                "Rename requires an error-free local or file-private function",
            ));
        }
        if !simple_name(new_name) || new_name == self.subject {
            return Err(err(
                "Enter a different Kotlin identifier, using letters, digits or underscores",
            ));
        }
        if source.contains(&format!("@{}", self.subject))
            || source.contains(&format!("@`{}`", self.subject))
        {
            return Err(err(
                "Rename is unavailable when this name is used as a label",
            ));
        }
        if source.match_indices(new_name).any(|(start, _)| {
            let end = start + new_name.len();
            !source[..start].chars().next_back().is_some_and(identifier)
                && !source[end..].chars().next().is_some_and(identifier)
        }) {
            return Err(err("The new name already occurs in this file"));
        }
        let definition = self.definition.as_ref().unwrap();
        let mut edits: Vec<_> = self.hits.iter().map(|hit| (hit, false)).collect();
        edits.push((definition, true));
        edits.sort_unstable_by_key(|(hit, _)| hit.range.start);
        let start = edits[0].0.range.start;
        let mut plan = RenamePlan {
            path: active.to_owned(),
            name: new_name.into(),
            text: String::with_capacity(source.len()),
            definition: 0..0,
            references: Vec::with_capacity(self.hits.len()),
            old_range: start..start,
            new_end: start,
        };
        let mut cursor = 0;
        for (hit, is_definition) in edits {
            let prefix = source
                .get(cursor..hit.range.start)
                .filter(|_| source.get(hit.range.clone()) == Some(self.subject.as_str()))
                .ok_or_else(|| err("The source changed since the rename was reviewed"))?;
            plan.text.push_str(prefix);
            let start = plan.text.len();
            plan.text.push_str(new_name);
            let range = start..plan.text.len();
            if is_definition {
                plan.definition = range;
            } else {
                plan.references.push(range);
            }
            cursor = hit.range.end;
        }
        plan.old_range.end = cursor;
        plan.new_end = plan.text.len();
        plan.text.push_str(&source[cursor..]);
        Ok(plan)
    }

    pub(super) fn collect(
        &mut self,
        mut spans: Vec<(usize, usize, usize)>,
        snapshots: &[Snapshot],
    ) -> io::Result<()> {
        spans.sort_unstable();
        spans.dedup();
        for locations in spans.chunk_by(|a, b| a.0 == b.0) {
            let file = snapshots
                .get(locations[0].0)
                .ok_or_else(|| err("Unknown Kotlin compiler input"))?;
            let mut positions = SourcePositions::new(&file.text);
            for &(_, start, end) in locations {
                let (byte, line, line_start) = positions.seek(start)?;
                // A separate cursor permits nested ranges without rescanning the prefix.
                let (end, _, _) = positions.clone().seek(end)?;
                let text = file
                    .text
                    .get(byte..end)
                    .filter(|s| !s.is_empty() && s.len() <= 512)
                    .ok_or_else(|| err("Invalid Kotlin reference range"))?;
                self.hits.push(Hit {
                    path: file.path.clone(),
                    line,
                    range: byte..end,
                    text: text.into(),
                    detail: "K2 reference".into(),
                    preview: file.text[line_start..]
                        .chars()
                        .take(160)
                        .take_while(|c| !matches!(c, '\r' | '\n'))
                        .collect::<String>()
                        .trim()
                        .into(),
                });
            }
        }
        Ok(())
    }
}

pub struct RenamePlan {
    path: PathBuf,
    pub name: String,
    text: String,
    pub definition: Range<usize>,
    references: Vec<Range<usize>>,
    old_range: Range<usize>,
    new_end: usize,
}

impl RenamePlan {
    pub fn edit(&self) -> (Range<usize>, &str) {
        (
            self.old_range.clone(),
            &self.text[self.old_range.start..self.new_end],
        )
    }
}

#[derive(Clone)]
struct SourcePositions<'a> {
    remaining: std::iter::Peekable<std::str::CharIndices<'a>>,
    byte: usize,
    units: usize,
    line: usize,
    line_start: usize,
}

impl<'a> SourcePositions<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            remaining: text.char_indices().peekable(),
            byte: 0,
            units: 0,
            line: 1,
            line_start: 0,
        }
    }

    fn seek(&mut self, target: usize) -> io::Result<(usize, usize, usize)> {
        while self.units < target {
            let (index, ch) = self
                .remaining
                .next()
                .ok_or_else(|| err("Invalid Kotlin reference offset"))?;
            self.byte = index + ch.len_utf8();
            if ch == '\r' && self.remaining.peek().is_some_and(|(_, c)| *c == '\n') {
                continue;
            }
            self.units += ch.len_utf16();
            if ch == '\n' {
                self.line += 1;
                self.line_start = self.byte;
            }
        }
        if self.units != target {
            return Err(err("Invalid Kotlin reference offset"));
        }
        Ok((self.byte, self.line, self.line_start))
    }
}

fn identifier(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn simple_name(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= 96
        && chars
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}
