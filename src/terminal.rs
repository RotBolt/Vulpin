use async_channel::{Receiver, Sender};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::Path,
    thread,
};
pub struct Shell {
    input: Sender<Vec<u8>>,
    child: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    pub vt: vt100::Parser,
    pub ended: bool,
}
impl Shell {
    pub fn start(root: &Path) -> Result<(Self, Receiver<Vec<u8>>), String> {
        let size = PtySize {
            rows: 11,
            cols: 96,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(|e| e.to_string())?;
        let mut cmd =
            CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
        cmd.cwd(root);
        cmd.env("TERM", "xterm");
        cmd.env("NO_COLOR", "1");
        let mut read = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut write = pair.master.take_writer().map_err(|e| e.to_string())?;
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        let killer = child.clone_killer();
        drop(pair.slave);
        let (out, rx) = async_channel::bounded(32);
        let (input, keys) = async_channel::bounded::<Vec<u8>>(256);
        thread::spawn(move || {
            let mut b = [0; 8192];
            while let Ok(n) = read.read(&mut b) {
                if n == 0 || out.send_blocking(b[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            while let Ok(b) = keys.recv_blocking() {
                if write.write_all(&b).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let _ = child.wait();
            drop(pair.master)
        });
        Ok((
            Self {
                input,
                child: killer,
                vt: vt100::Parser::new(size.rows, size.cols, 1000),
                ended: false,
            },
            rx,
        ))
    }
    pub fn send(&self, b: Vec<u8>) -> bool {
        self.input.try_send(b).is_ok()
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        if !self.ended {
            let _ = self.child.kill();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_roundtrip() {
        let root = std::env::current_dir().unwrap();
        let (mut s, r) = Shell::start(&root).unwrap();
        assert!(s.send(b"printf 'strand-%s' 42; pwd; exit\r".to_vec()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
        while std::time::Instant::now() < deadline {
            while let Ok(b) = r.try_recv() {
                s.vt.process(&b)
            }
            let seen = s.vt.screen().contents();
            if seen.contains("strand-42") && seen.contains(root.to_str().unwrap()) {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(15))
        }
        panic!("unexpected PTY output {:?}", s.vt.screen().contents());
    }
}
