//! One-shot, read-only JVM frontend analysis of private editor snapshots.
//! The Kotlin distribution stays outside Strand. No project code is executed.
mod refactor;
mod worker;
pub use refactor::{ReferenceReport, RenamePlan};

use crate::{
    Project,
    build::{Diagnostic, Severity},
    err,
    kotlin::Hit,
};
use std::{
    collections::HashSet,
    env,
    fmt::Display,
    fs,
    io::{self, Read, Write},
    os::unix::{io::OwnedFd, net::UnixStream},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const SOURCE_COUNT: usize = 1024;
const SOURCE_BYTES: usize = 16 * 1024 * 1024;
const OUTPUT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// Project-relative directories. Empty selects the whole project.
    pub roots: Vec<PathBuf>,
    /// Roots participating as common Kotlin. None uses conventional names for
    /// inspection outside a synced compilation.
    pub common_roots: Option<Vec<PathBuf>>,
    /// Absolute binary dependencies read by the compiler frontend.
    pub classpath: Vec<PathBuf>,
    /// Kotlin's JVM default applies when the compilation does not specify one.
    pub jvm_target: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Analysis {
    pub diagnostics: Vec<Diagnostic>,
    /// Validated navigation targets in the original (possibly unsaved) text.
    pub locations: Vec<Option<Hit>>,
    pub inferred: Option<String>,
    pub definition: Option<Hit>,
    pub sources: usize,
    pub truncated: bool,
    pub reused_model: bool,
    pub changed_sources: usize,
    members: Vec<Member>,
    references: ReferenceReport,
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Inspect,
    Complete(&'a str),
    References,
}

struct Snapshot {
    common: bool,
    path: PathBuf,
    text: String,
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn relative(path: &Path) -> bool {
    path.components().all(|p| matches!(p, Component::Normal(_)))
}

fn source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("kt" | "java")
    )
}

#[derive(Debug, Clone)]
struct Member {
    name: String,
    kind: String,
    value_type: String,
}

#[derive(Default)]
pub struct Session {
    worker: Option<worker::Worker>,
}

impl Project {
    /// One-shot frontend analysis for clients that do not need a session.
    pub fn analyze_kotlin<T: Display>(
        &self,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Analysis> {
        Session::default().inspect(self, active, offset, live, scope, cancel)
    }

    fn kotlin_snapshots<T: Display>(
        &self,
        active: &Path,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Vec<Snapshot>> {
        check(cancel)?;
        if !relative(active) || active.extension().is_none_or(|ext| ext != "kt") {
            return Err(err("Compiler analysis needs a project .kt file"));
        }
        if scope
            .roots
            .iter()
            .chain(scope.common_roots.iter().flatten())
            .any(|p| !relative(p))
        {
            return Err(err("Use project-relative Kotlin source roots"));
        }
        let selected =
            |p: &Path| scope.roots.is_empty() || scope.roots.iter().any(|root| p.starts_with(root));
        if !selected(active) {
            return Err(err("The open file is outside the active source sets"));
        }
        let mut folders = scope.roots.clone();
        if folders.is_empty() {
            folders.push(PathBuf::new());
        }
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        let mut add = |p: &Path| -> io::Result<()> {
            if source(p) && relative(p) && selected(p) && seen.insert(p.to_owned()) {
                if paths.len() >= SOURCE_COUNT {
                    return Err(err(
                        "Over 1024 compiler inputs. Choose narrower source roots",
                    ));
                }
                paths.push(p.to_owned());
            }
            Ok(())
        };
        add(active)?;
        for (path, _) in live {
            add(path)?;
        }
        let mut visited = HashSet::new();
        while let Some(dir) = folders.pop() {
            check(cancel)?;
            if !visited.insert(dir.clone()) {
                continue;
            }
            let entries = match self.children(&dir) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            for e in entries {
                if e.folder {
                    folders.push(e.path);
                } else {
                    add(&e.path)?;
                }
            }
        }
        paths.sort();
        let mut remaining = SOURCE_BYTES;
        paths
            .into_iter()
            .map(|path| {
                check(cancel)?;
                let text = match live.iter().find(|(p, _)| *p == path) {
                    Some((_, rope)) => rope.to_string(),
                    None => self.read(&path)?.saved,
                };
                remaining = remaining.checked_sub(text.len()).ok_or_else(|| {
                    err("Over 16 MiB of compiler inputs. Choose narrower source roots")
                })?;
                let common = path.extension().is_some_and(|ext| ext == "kt")
                    && scope.common_roots.as_ref().map_or_else(
                        || path.iter().any(|p| p == "commonMain" || p == "commonTest"),
                        |roots| roots.iter().any(|root| path.starts_with(root)),
                    );
                Ok(Snapshot { path, text, common })
            })
            .collect()
    }
}

impl Session {
    pub fn inspect<T: Display>(
        &mut self,
        project: &Project,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Analysis> {
        let snapshots = project.kotlin_snapshots(active, live, scope, cancel)?;
        self.query(
            project,
            snapshots,
            active,
            offset,
            Request::Inspect,
            scope,
            cancel,
        )
    }

    /// Complete public instance members using the FIR scope of the resolved receiver.
    /// None indicates that the source is not a qualified identifier completion site.
    pub fn complete<T: Display>(
        &mut self,
        project: &Project,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Option<crate::kotlin::Results>> {
        let text = match live.iter().find(|(path, _)| path == active) {
            Some((_, source)) => source.to_string(),
            None => project.read(active)?.saved,
        };
        let Some((replace, receiver)) = member_site(&text, offset) else {
            return Ok(None);
        };
        let prefix = &text[replace.start..offset];
        let snapshots = project.kotlin_snapshots(active, live, scope, cancel)?;
        let query_text = snapshots
            .iter()
            .find(|s| s.path == active)
            .map(|s| s.text.as_str());
        if query_text != Some(&text) {
            return Err(err("Kotlin source changed during completion"));
        }
        let analysis = self.query(
            project,
            snapshots,
            active,
            receiver,
            Request::Complete(prefix),
            scope,
            cancel,
        )?;
        let line = text[..offset].bytes().filter(|c| *c == b'\n').count() + 1;
        let already_called = text[replace.end..].trim_start().starts_with('(');
        Ok(Some(crate::kotlin::Results {
            subject: prefix.into(),
            replace,
            hits: analysis
                .members
                .into_iter()
                .map(|member| {
                    let insertion = if member.kind == "Function" && !already_called {
                        // The user supplies arguments if this overload needs them.
                        format!("{}(", member.name)
                    } else {
                        member.name.clone()
                    };
                    Hit {
                        path: active.into(),
                        line,
                        range: offset..offset,
                        text: insertion,
                        detail: format!("{} · {}", member.kind, member.value_type),
                        preview: member.name,
                    }
                })
                .collect(),
            ..Default::default()
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn query(
        &mut self,
        project: &Project,
        snapshots: Vec<Snapshot>,
        active: &Path,
        offset: usize,
        request: Request<'_>,
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Analysis> {
        check(cancel)?;
        let active = snapshots
            .iter()
            .position(|s| s.path == active)
            .ok_or_else(|| err("Missing active Kotlin snapshot"))?;
        let caret = snapshots[active]
            .text
            .get(..offset)
            .ok_or_else(|| err("Invalid Kotlin caret"))?
            .replace("\r\n", "\n")
            .encode_utf16()
            .count();
        if !self
            .worker
            .as_ref()
            .is_some_and(|w| w.matches(project, scope))
        {
            self.worker = None;
            self.worker = Some(worker::Worker::start(project, scope)?);
        }
        let result = self
            .worker
            .as_mut()
            .unwrap()
            .query(snapshots, active, caret, request, cancel);
        if result.is_err() {
            self.worker = None;
        }
        result
    }
}

fn member_site(text: &str, offset: usize) -> Option<(std::ops::Range<usize>, usize)> {
    let identifier = |c: char| c.is_alphanumeric() || c == '_';
    let before = text.get(..offset)?;
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| identifier(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !identifier(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    let target = text[..start].trim_end().strip_suffix('.')?;
    let receiver = target.strip_suffix('?').unwrap_or(target).trim_end().len();
    (receiver > 0 && start + 96 >= offset).then_some((start..end, receiver))
}

fn toolchain() -> io::Result<(PathBuf, PathBuf)> {
    let sdkman = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".sdkman/candidates"));
    let mut homes = vec![];
    let mut java = vec![];
    if let Some(path) = env::var_os("KOTLIN_HOME") {
        homes.push(PathBuf::from(path));
    }
    if let Some(path) = env::var_os("JAVA_HOME") {
        java.push(PathBuf::from(path).join("bin/java"));
    }
    if let Some(path) = sdkman {
        homes.push(path.join("kotlin/current"));
        java.push(path.join("java/current/bin/java"));
    }
    for dir in
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute())
    {
        if let Ok(compiler) = dir.join("kotlinc").canonicalize()
            && let Some(home) = compiler.parent().and_then(Path::parent)
        {
            homes.push(home.into());
            homes.push(home.join("libexec"));
        }
    }
    for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
        homes.push(Path::new(prefix).join("kotlin/libexec"));
        java.push(Path::new(prefix).join("openjdk/libexec/openjdk.jdk/Contents/Home/bin/java"));
    }
    java.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()).map(|p| p.join("java")));
    let home = homes
        .into_iter()
        .find(|p| p.is_absolute() && p.join("lib/kotlin-compiler.jar").is_file())
        .ok_or_else(|| err("Install Kotlin 2.3.20 or set KOTLIN_HOME"))?;
    let java = java
        .into_iter()
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or_else(|| err("Install a JDK (17+) or set JAVA_HOME"))?;
    Ok((java, home))
}

fn parse(output: &str, snapshots: &[Snapshot]) -> io::Result<Analysis> {
    let mut result = Analysis {
        sources: snapshots.len(),
        ..Default::default()
    };
    let mut references = Vec::new();
    let number = |n: &str| {
        n.parse::<usize>()
            .map_err(|_| err("Invalid Kotlin compiler location"))
    };
    let snapshot = |idx: &str| {
        snapshots
            .get(number(idx)?)
            .ok_or_else(|| err("Unknown Kotlin compiler input"))
    };
    for line in output.lines() {
        match line.splitn(5, '\t').collect::<Vec<_>>().as_slice() {
            ["error" | "warning", file, row, column, text] => result.diagnostics.push(Diagnostic {
                path: snapshot(file)?.path.clone(),
                line: number(row)?,
                column: number(column)?,
                message: text.to_string(),
                severity: if line.starts_with("error") {
                    Severity::Error
                } else {
                    Severity::Warning
                },
            }),
            ["fatal", message] => return Err(err(message)),
            ["type", value] => result.inferred = Some(value.to_string()),
            ["def", file, start, end] => {
                result.definition = declaration(snapshot(file)?, number(start)?, number(end)?)
            }
            ["symbol", name] => result.references.subject = name.to_string(),
            ["use", file, start, end] => {
                references.push((number(file)?, number(start)?, number(end)?))
            }
            ["usage-limit"] => result.references.truncated = true,
            ["renameable"] => result.references.renameable = true,
            ["member", name, kind, value_type] => result.members.push(Member {
                name: name.to_string(),
                kind: kind.to_string(),
                value_type: value_type.to_string(),
            }),
            ["truncated"] => result.truncated = true,
            ["done"] => {
                if !result.references.subject.is_empty() {
                    result.references.definition = result.definition.take();
                    result.references.collect(references, snapshots)?;
                }
                result.locations = result
                    .diagnostics
                    .iter()
                    .map(|d| {
                        let file = snapshots.iter().find(|s| s.path == d.path)?;
                        let offset = d.offset(&file.text)?;
                        let fragment = &file.text[offset..];
                        let mut end = offset;
                        for ch in fragment.chars().take(128) {
                            if matches!(ch, '\r' | '\n') {
                                break;
                            }
                            if !ch.is_alphanumeric() && ch != '_' {
                                if offset == end {
                                    end += ch.len_utf8();
                                }
                                break;
                            }
                            end += ch.len_utf8();
                        }
                        Some(Hit {
                            path: d.path.clone(),
                            range: offset..end,
                            text: file.text[offset..end].to_owned(),
                            line: d.line,
                            preview: String::new(),
                            detail: d.message.clone(),
                        })
                    })
                    .collect();
                return Ok(result);
            }
            _ => {}
        }
    }
    Err(err("Incomplete Kotlin compiler response"))
}

// FIR offsets refer to UTF-16 in the normalized snapshot. Return byte ranges
// in the original live text, preserving CRLF and non-BMP characters.
fn declaration(file: &Snapshot, start: usize, end: usize) -> Option<Hit> {
    let to_byte = |target: usize| {
        let mut units = 0;
        for (i, ch) in file.text.char_indices() {
            if units == target {
                return Some(i);
            }
            if ch != '\r' || !file.text[i..].starts_with("\r\n") {
                units += ch.len_utf16();
            }
        }
        (units == target).then_some(file.text.len())
    };
    let range = to_byte(start)?..to_byte(end)?;
    let text = file.text.get(range.clone())?;
    if text.is_empty() || text.len() > 512 {
        return None;
    }
    let before = &file.text[..range.start];
    let line = before.bytes().filter(|c| *c == b'\n').count() + 1;
    let preview = file.text[before.rfind('\n').map_or(0, |i| i + 1)..]
        .lines()
        .next()?
        .trim()
        .chars()
        .take(160)
        .collect();
    Some(Hit {
        path: file.path.clone(),
        line,
        range,
        text: text.to_owned(),
        detail: "Kotlin definition".into(),
        preview,
    })
}

#[cfg(test)]
mod tests;
