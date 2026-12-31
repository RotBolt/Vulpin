//! One-shot, read-only JVM frontend analysis of private editor snapshots.
//! The Kotlin distribution stays outside Strand. No project code is executed.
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
    io::{self, Read},
    os::unix::{io::OwnedFd, net::UnixStream},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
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
    /// Absolute binary dependencies read by the compiler frontend.
    pub classpath: Vec<PathBuf>,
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
}

struct Snapshot {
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

impl Project {
    /// Blocking. Offset is in bytes in the active snapshot. Supply live ropes
    /// for all open editors. Discard results if any input changes.
    pub fn analyze_kotlin<T: Display>(
        &self,
        active: &Path,
        offset: usize,
        live: &[(PathBuf, T)],
        scope: &Scope,
        cancel: &AtomicBool,
    ) -> io::Result<Analysis> {
        check(cancel)?;
        if !relative(active) || active.extension().is_none_or(|ext| ext != "kt") {
            return Err(err("Compiler analysis needs a project .kt file"));
        }
        if scope.roots.iter().any(|p| !relative(p)) {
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
        let temp = tempfile::Builder::new().prefix("strand-k2-").tempdir()?;
        let root = temp.path().canonicalize()?;
        let mut files = String::new();
        let mut common = String::new();
        let mut snapshots = vec![];
        let mut remaining = SOURCE_BYTES;
        for (i, path) in paths.into_iter().enumerate() {
            check(cancel)?;
            let text = match live.iter().find(|(p, _)| *p == path) {
                Some((_, rope)) => rope.to_string(),
                None => self.read(&path)?.saved,
            };
            remaining = remaining.checked_sub(text.len()).ok_or_else(|| {
                err("Over 16 MiB of compiler inputs. Choose narrower source roots")
            })?;
            // Numbered directories prevent collisions on case-insensitive disks.
            let directory = root.join(i.to_string());
            fs::create_dir(&directory)?;
            let path_copy = directory.join(path.file_name().ok_or_else(|| err("Expected a file"))?);
            let name = path_copy
                .to_str()
                .filter(|s| !s.contains(['\r', '\n']))
                .ok_or_else(|| err("Compiler input needs a single-line UTF-8 file name"))?;
            fs::write(&path_copy, text.replace("\r\n", "\n"))?;
            files.push_str(name);
            files.push('\n');
            if path.iter().any(|s| s == "commonMain" || s == "commonTest") {
                common.push_str(name);
                common.push('\n');
            }
            snapshots.push(Snapshot { path, text });
        }
        let caret = snapshots[0]
            .text
            .get(..offset)
            .ok_or_else(|| err("Invalid Kotlin caret"))?
            .replace("\r\n", "\n")
            .encode_utf16()
            .count();
        if scope.classpath.iter().any(|p| !p.is_absolute()) {
            return Err(err("Use absolute Kotlin classpath entries"));
        }
        let cp = env::join_paths(scope.classpath.iter().filter(|p| p.exists()))
            .map_err(io::Error::other)?;
        fs::write(
            root.join("classpath"),
            cp.to_str()
                .ok_or_else(|| err("Expected a UTF-8 Kotlin classpath"))?,
        )?;
        fs::write(root.join("sources"), files)?;
        fs::write(root.join("common"), common)?;
        fs::write(
            root.join("StrandK2.java"),
            include_str!("compiler/StrandK2.java"),
        )?;
        check(cancel)?;
        let output = run(&root, caret, cancel)?;
        check(cancel)?;
        parse(&output, &snapshots)
    }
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

fn run(root: &Path, caret: usize, cancel: &AtomicBool) -> io::Result<String> {
    let (java, home) = toolchain()?;
    let (mut reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    let mut child = Command::new(java)
        .current_dir(root)
        .args([
            "-Xmx512m",
            "-XX:TieredStopAtLevel=1",
            "-Dfile.encoding=UTF-8",
        ])
        .arg(format!("-Dkotlin.home={}", home.display()))
        .arg("-cp")
        .arg(home.join("lib/kotlin-compiler.jar"))
        .arg("StrandK2.java")
        .arg(caret.to_string())
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer.try_clone()?))
        .stderr(OwnedFd::from(writer))
        .spawn()?;
    // This helper is one JVM. No shell, Gradle daemon, compiler plugin or
    // bytecode execution is needed. Always reap it before dropping the snapshots.
    let start = Instant::now();
    let mut bytes = Vec::new();
    let status = (|| -> io::Result<_> {
        let mut block = [0; 8192];
        loop {
            check(cancel)?;
            if start.elapsed() > Duration::from_secs(45) {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Kotlin compiler timed out",
                ));
            }
            match reader.read(&mut block) {
                Ok(n) if n > 0 => {
                    if bytes.len() + n > OUTPUT_BYTES {
                        return Err(err("Kotlin compiler output limit exceeded"));
                    }
                    bytes.extend_from_slice(&block[..n]);
                }
                Err(ref e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(15))
                }
                Ok(_) => {
                    if let Some(status) = child.try_wait()? {
                        return Ok(status);
                    } else {
                        thread::sleep(Duration::from_millis(10))
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    })();
    let status = match status {
        Ok(s) => s,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let output = String::from_utf8_lossy(&bytes);
    if !status.success() {
        let reason = output
            .lines()
            .find(|l| l.contains("Exception") || l.contains("error:"))
            .unwrap_or("Compiler frontend unavailable");
        return Err(err(&format!(
            "Check Kotlin 2.3.20 and JDK 17+ · {}",
            reason.chars().take(180).collect::<String>()
        )));
    }
    Ok(output.into_owned())
}

fn parse(output: &str, snapshots: &[Snapshot]) -> io::Result<Analysis> {
    let mut result = Analysis {
        sources: snapshots.len(),
        ..Default::default()
    };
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
            ["truncated"] => result.truncated = true,
            ["done"] => {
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
