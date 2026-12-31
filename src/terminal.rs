use async_channel::{Receiver, Sender};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::Path,
    thread,
};
pub struct Shell {
    input: Sender<Vec<u8>>,
    sizes: Sender<PtySize>,
    child: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    pub vt: vt100::Parser,
    pub ended: bool,
}

// vt100 0.16.2 truncates a double-width glyph at the right edge without
// clearing its first cell, then panics when the shell redraws over that cell.
// Keep enough columns for the full glyph in both terminal screens. Switch
// grids in a separate parser so a partial escape sequence stays intact.
fn safe_width(screen: &mut vt100::Screen, rows: u16, mut cols: u16) -> u16 {
    let (old_rows, old_cols) = screen.size();
    if cols >= old_cols {
        return cols;
    }
    let mut probe = vt100::Parser::new(2, 2, 0);
    std::mem::swap(screen, probe.screen_mut());
    let offset = probe.screen().scrollback();
    probe.screen_mut().set_scrollback(0);
    loop {
        let before = cols;
        for _ in 0..2 {
            while cols < old_cols
                && (0..rows.min(old_rows)).any(|row| {
                    probe
                        .screen()
                        .cell(row, cols - 1)
                        .is_some_and(|cell| cell.is_wide())
                })
            {
                cols += 1;
            }
            if probe.screen().alternate_screen() {
                probe.process(b"\x1b[?47l");
            } else {
                probe.process(b"\x1b[?47h");
            }
        }
        if before == cols {
            break;
        }
    }
    probe.screen_mut().set_scrollback(offset);
    std::mem::swap(screen, probe.screen_mut());
    cols
}

impl Shell {
    pub fn start(root: &Path) -> Result<(Self, Receiver<Vec<u8>>), String> {
        Self::spawn(
            root,
            CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into())),
        )
    }
    fn spawn(root: &Path, mut cmd: CommandBuilder) -> Result<(Self, Receiver<Vec<u8>>), String> {
        let size = PtySize {
            rows: 11,
            cols: 96,
            pixel_width: 0,
            pixel_height: 0,
        };
        let pair = native_pty_system()
            .openpty(size)
            .map_err(|e| e.to_string())?;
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
        let (sizes, pending_size) = async_channel::bounded(1);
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
                if let Ok(size) = pending_size.try_recv()
                    && let Err(error) = pair.master.resize(size)
                {
                    eprintln!("vulpin: terminal resize failed: {error}");
                }
                if write.write_all(&b).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let _ = child.wait();
        });
        Ok((
            Self {
                input,
                sizes,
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
    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.ended {
            return;
        }
        // Allow for wrapping and double-width glyphs even while collapsing.
        let rows = rows.clamp(2, 256);
        let cols = safe_width(self.vt.screen_mut(), rows, cols.clamp(2, 512));
        if self.vt.screen().size() == (rows, cols) {
            return;
        }
        let size = PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        };
        // Keep only the latest size while dragging. Wake an idle writer with
        // an empty write. If input is queued, it will already check the size.
        if self.sizes.force_send(size).is_ok() {
            if self.input.is_empty() {
                let _ = self.input.try_send(Vec::new());
            }
            self.vt.screen_mut().set_size(rows, cols);
        }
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
    fn shrinking_across_a_wide_glyph_allows_redrawing_that_row() {
        let mut vt = vt100::Parser::new(4, 10, 0);
        vt.process("123界\x1b[?47h1234界\x1b[".as_bytes());
        let cols = safe_width(vt.screen_mut(), 4, 4);
        vt.screen_mut().set_size(4, cols);
        assert_eq!(cols, 6);
        assert!(vt.screen().alternate_screen());
        vt.process(b"Hredraw");
        assert_eq!(vt.screen().contents(), "redraw");
        vt.process(b"\x1b[?47l\rnext");
        assert_eq!(vt.screen().contents().trim_end(), "next");
    }

    #[cfg(unix)]
    #[test]
    fn resize_updates_kernel_and_screen_without_losing_input() {
        let root = std::env::temp_dir().join(format!("strand-resize-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let (mut shell, output) = Shell::spawn(&root, CommandBuilder::new("/bin/sh")).unwrap();
        for (rows, cols) in [(23, 111), (8, 63)] {
            assert!(shell.send(b"printf 'size-%s: ' ".to_vec()));
            for width in 60..125 {
                shell.resize(16, width);
            }
            shell.resize(rows, cols);
            assert_eq!(shell.vt.screen().size(), (rows, cols));
            assert!(shell.send(b"now; stty size\r".to_vec()));
            let expected = format!("size-now: {rows} {cols}");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while std::time::Instant::now() < deadline {
                while let Ok(chunk) = output.try_recv() {
                    shell.vt.process(&chunk);
                }
                if shell.vt.screen().contents().contains(&expected) {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(shell.vt.screen().contents().contains(&expected));
        }
        drop(shell);
        std::fs::remove_dir(root).unwrap();
    }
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
