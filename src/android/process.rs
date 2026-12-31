use crate::err;
use std::{
    io::{self, Read},
    os::unix::{io::OwnedFd, net::UnixStream, process::CommandExt},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub(super) fn check_cancel(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Android operation cancelled",
        ));
    }
    Ok(())
}

// All children here own a fresh process group. Never signal a PID after
// try_wait reaped it. Concurrent handle users serialize through one mutex.
pub(super) fn terminate(child: &mut Child, grace: Duration) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    let group = child.id() as libc::pid_t;
    // SAFETY: the group leader remains owned and unreaped.
    unsafe { libc::killpg(group, libc::SIGTERM) };
    let until = Instant::now() + grace;
    while Instant::now() < until {
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    // SAFETY: try_wait has not returned an exit status yet.
    unsafe { libc::killpg(group, libc::SIGKILL) };
    child.wait().map(drop)
}

const LIMIT: usize = 256 * 1024;

// Avoid Command::output's unbounded memory and wait for inherited pipes.
// ADB may start a local server which outlives this invocation.
pub(super) fn capture(cmd: &mut Command, cancel: &AtomicBool, seconds: u64) -> io::Result<String> {
    check_cancel(cancel)?;
    let (mut reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer.try_clone()?))
        .stderr(OwnedFd::from(writer))
        .spawn()?;
    let result = (|| {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        let mut data = Vec::new();
        let mut status = None;
        let mut bytes = [0; 4096];
        loop {
            check_cancel(cancel)?;
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Android SDK command timed out",
                ));
            }
            if status.is_none() {
                status = child.try_wait()?;
            }
            match reader.read(&mut bytes) {
                Ok(n) if n > 0 => {
                    if data.len() + n > LIMIT {
                        return Err(err("Android SDK command exceeded output limit"));
                    }
                    data.extend_from_slice(&bytes[..n]);
                    continue;
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            if let Some(exit) = status {
                let text = String::from_utf8_lossy(&data);
                if !exit.success() {
                    let detail = text
                        .lines()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or("Android SDK command failed");
                    return Err(err(&detail
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(240)
                        .collect::<String>()));
                }
                return Ok(text.into_owned());
            }
            thread::sleep(Duration::from_millis(20));
        }
    })();
    if result.is_err() {
        terminate(&mut child, Duration::from_millis(100))?;
    }
    result
}
