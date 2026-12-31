//! Single Gradle task runner for trusted checkouts. Run on a worker.
//! Stream events directly to the consumer and keep no history here.
mod diagnostic;
mod preview;
pub use diagnostic::{Diagnostic, Severity};
pub use preview::PreviewSession;

use crate::{Project, err};
use std::{
    env,
    io::{self, Read},
    os::unix::{fs::PermissionsExt, io::OwnedFd, net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

#[derive(Debug)]
pub enum BuildEvent {
    Line(String),
    Diagnostic(Diagnostic),
}

#[derive(Debug)]
pub struct BuildResult {
    pub success: bool,
    pub cancelled: bool,
    pub code: Option<i32>,
}

const CANCELLED: BuildResult = BuildResult {
    success: false,
    cancelled: true,
    code: None,
};

fn valid_task(task: &str) -> bool {
    task.len() <= 512
        && task
            .strip_prefix(':')
            .unwrap_or(task)
            .split(':')
            .all(|part| {
                !part.is_empty()
                    && !part.starts_with(['-', '.'])
                    && part
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            })
}

fn check_root(root: &Path) -> io::Result<()> {
    const SETTINGS: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];
    let regular = |file: &str| match root.join(file).symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(err(&format!("Expected a regular {file}"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    let mut own_settings = false;
    for file in SETTINGS {
        own_settings |= regular(file)?;
    }
    let mut own_build = false;
    for file in ["build.gradle", "build.gradle.kts"] {
        own_build |= regular(file)?;
    }
    if own_settings {
        return Ok(());
    }
    if !own_build {
        return Err(err(
            "No Gradle project in this folder. Refresh the project.",
        ));
    }
    // Gradle can walk up from a lone build script into an unrelated build.
    for ancestor in root.ancestors().skip(1) {
        for name in SETTINGS {
            if ancestor.join(name).try_exists()? {
                return Err(err(
                    "Open the root Gradle project containing settings.gradle(.kts)",
                ));
            }
        }
    }
    Ok(())
}

fn executable(file: &Path) -> bool {
    file.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn command(root: &Path) -> io::Result<Command> {
    // Finder normally starts apps without the user's shell startup files.
    let sdkman = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(".sdkman/candidates"));
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    if let Some(dir) = &sdkman {
        dirs.push(dir.join("gradle/current/bin"));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    let wrapper = root.join("gradlew");
    let program = match wrapper.symlink_metadata() {
        Ok(m) if m.is_file() && executable(&wrapper) => wrapper,
        Ok(_) => return Err(err("Expected gradlew to be a regular executable file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => dirs
            .iter()
            .map(|p| p.join("gradle"))
            .find(|p| executable(p))
            .ok_or_else(|| err("Install Gradle or add an executable gradlew to the project"))?,
        Err(e) => return Err(e),
    };
    let mut cmd = Command::new(program);
    if env::var_os("JAVA_HOME").is_none()
        && let Some(jdk) = sdkman
            .map(|p| p.join("java/current"))
            .into_iter()
            .chain(["/opt/homebrew", "/usr/local"].map(|prefix| {
                Path::new(prefix).join("opt/openjdk/libexec/openjdk.jdk/Contents/Home")
            }))
            .find(|p| executable(&p.join("bin/java")))
    {
        dirs.insert(0, jdk.join("bin"));
        cmd.env("JAVA_HOME", jdk);
    }
    cmd.env("PATH", env::join_paths(dirs).map_err(io::Error::other)?);
    cmd.current_dir(root)
        .args(["--console=plain", "--no-daemon", "--project-dir"])
        .arg(root);
    Ok(cmd)
}

impl Project {
    /// Run a task against saved files. The callback runs synchronously on this
    /// thread. Return promptly so cancellation stays responsive.
    pub fn run_gradle(
        &self,
        task: &str,
        cancel: &AtomicBool,
        emit: impl FnMut(BuildEvent),
    ) -> io::Result<BuildResult> {
        if !valid_task(task) {
            return Err(err(
                "Choose a single Gradle task such as :app:assembleDebug",
            ));
        }
        self.run_gradle_args(&[task.as_ref()], cancel, emit)
    }

    // Only internal callers may pass Gradle flags. User task names go through valid_task.
    pub(crate) fn run_gradle_args(
        &self,
        args: &[&std::ffi::OsStr],
        cancel: &AtomicBool,
        mut emit: impl FnMut(BuildEvent),
    ) -> io::Result<BuildResult> {
        if cancel.load(Ordering::Relaxed) {
            return Ok(CANCELLED);
        }
        check_root(&self.0)?;
        // Merge both streams into a single bounded kernel buffer. A detached
        // writer inheriting the descriptor must never keep a worker alive.
        let (mut read, write) = UnixStream::pair()?;
        read.set_nonblocking(true)?;
        let mut child = command(&self.0)?
            .args(args)
            .stdin(Stdio::null())
            .stdout(OwnedFd::from(write.try_clone()?))
            .stderr(OwnedFd::from(write))
            .process_group(0)
            .spawn()
            .map_err(|e| err(&format!("Could not start Gradle ({e})")))?;
        let mut output = Output::default();
        let mut bytes = [0u8; 8192];
        let mut status = None;
        let mut drained = 0;
        loop {
            if status.is_none() {
                if cancel.load(Ordering::Relaxed) {
                    stop(&mut child)?;
                    output.flush(self, &mut emit);
                    return Ok(CANCELLED);
                }
                status = child.try_wait()?;
            }
            match read.read(&mut bytes) {
                Ok(n) if n > 0 => {
                    output.push(&bytes[..n], self, &mut emit);
                    if status.is_some() {
                        drained += n;
                        if drained >= 1024 * 1024 {
                            break;
                        }
                    }
                    continue;
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    if status.is_none() {
                        stop(&mut child)?;
                    }
                    return Err(e);
                }
            }
            if status.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        output.flush(self, &mut emit);
        let exit = status.expect("drained after exit");
        Ok(BuildResult {
            success: exit.success(),
            cancelled: false,
            code: exit.code(),
        })
    }
}

fn stop(child: &mut Child) -> io::Result<()> {
    // Give Gradle time to notify its single-use daemon. Keep the group
    // leader unreaped until escalation so its PID cannot be recycled.
    let group = child.id() as libc::pid_t;
    // SAFETY: process_group(0) created a new group with this child's PID.
    unsafe { libc::killpg(group, libc::SIGTERM) };
    thread::sleep(Duration::from_millis(750));
    // SAFETY: the owner still holds the unreaped child.
    unsafe { libc::killpg(group, libc::SIGKILL) };
    child.wait().map(drop)
}

const LINE_LIMIT: usize = 8 * 1024;
#[derive(Default)]
struct Output {
    line: Vec<u8>,
    overflow: bool,
}

impl Output {
    fn push(&mut self, bytes: &[u8], project: &Project, emit: &mut impl FnMut(BuildEvent)) {
        for &byte in bytes {
            if matches!(byte, b'\r' | b'\n') {
                self.flush(project, emit);
            } else if self.line.len() == LINE_LIMIT {
                self.overflow = true;
            } else {
                self.line.push(byte);
            }
        }
    }
    fn flush(&mut self, project: &Project, emit: &mut impl FnMut(BuildEvent)) {
        if self.line.is_empty() {
            return;
        }
        let mut line = String::from_utf8_lossy(&self.line).into_owned();
        self.line.clear();
        line.retain(|c| !c.is_control() || c == '\t');
        if self.overflow {
            self.overflow = false;
            line.push('…');
        }
        if let Some(diagnostic) = diagnostic::parse(project, &line) {
            emit(BuildEvent::Diagnostic(diagnostic));
        }
        emit(BuildEvent::Line(line));
    }
}

#[cfg(test)]
mod tests;
