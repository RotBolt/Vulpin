use async_channel::{Receiver, Sender};
use gpui_kit::{
    App, FontStyle, FontWeight, HighlightStyle, Hsla, SharedString, StyledText, UnderlineStyle, px,
    rgb,
};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    ops::Range,
    path::Path,
    thread,
};
pub struct Shell {
    input: Sender<Vec<u8>>,
    sizes: Sender<PtySize>,
    child: Box<dyn portable_pty::ChildKiller + Send + Sync>,
    pub vt: vt100::Parser,
    pub ended: bool,
    pub font: SharedString,
    display: Option<((Hsla, Hsla, bool), Vec<TerminalLine>)>,
}

struct TerminalLine {
    text: SharedString,
    styles: Vec<(Range<usize>, HighlightStyle)>,
}

pub fn font_family(cx: &App) -> SharedString {
    let installed = cx.text_system().all_font_names();
    for name in [
        "FiraCode Nerd Font Mono",
        "JetBrainsMono Nerd Font Mono",
        "Hack Nerd Font Mono",
    ] {
        if installed.iter().any(|family| family == name) {
            return name.into();
        }
    }
    installed
        .into_iter()
        .find(|family| family.ends_with(" Nerd Font Mono"))
        .map_or_else(|| super::panels::MONO.into(), Into::into)
}

fn ansi(color: vt100::Color, light: bool) -> Option<Hsla> {
    const DARK: [u32; 16] = [
        0x21242b, 0xee777b, 0x99d998, 0xe7bf79, 0x81b2f0, 0xcb9edf, 0x74cbd9, 0xdcdfe7, 0x8994a7,
        0xffa1a3, 0xb2efb1, 0xffda90, 0xa5c9ff, 0xe7b8ff, 0xa0e8ee, 0xf9fbff,
    ];
    const LIGHT: [u32; 16] = [
        0x1f2834, 0x9e3039, 0x286738, 0x825402, 0x245c96, 0x73438b, 0x216975, 0xdfe4ee, 0x576475,
        0xb43943, 0x357945, 0x936007, 0x306ca8, 0x854da0, 0x257985, 0xffffff,
    ];
    let value = match color {
        vt100::Color::Default => return None,
        vt100::Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        vt100::Color::Idx(n @ 0..=15) => {
            if light {
                LIGHT[n as usize]
            } else {
                DARK[n as usize]
            }
        }
        vt100::Color::Idx(n @ 16..=231) => {
            let level = [0, 95, 135, 175, 215, 255];
            let n = (n - 16) as usize;
            u32::from_be_bytes([0, level[n / 36], level[n / 6 % 6], level[n % 6]])
        }
        vt100::Color::Idx(n) => {
            let gray = 8 + (n - 232) * 10;
            u32::from_be_bytes([0, gray, gray, gray])
        }
    };
    Some(rgb(value).into())
}

fn screen_lines(
    screen: &vt100::Screen,
    ink: Hsla,
    paper: Hsla,
    light: bool,
    ended: bool,
) -> Vec<TerminalLine> {
    let (rows, cols) = screen.size();
    let cursor = (!ended && screen.scrollback() == 0 && !screen.hide_cursor())
        .then(|| screen.cursor_position());
    (0..rows)
        .map(|row| {
            let mut text = String::new();
            let mut styles = Vec::<(Range<usize>, HighlightStyle)>::new();
            let mut end = 0;
            for col in 0..cols {
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let invert = cell.inverse() ^ (cursor == Some((row, col)));
                let mut foreground = ansi(cell.fgcolor(), light);
                let mut background = ansi(cell.bgcolor(), light);
                if invert {
                    (foreground, background) = (
                        Some(background.unwrap_or(paper)),
                        Some(foreground.unwrap_or(ink)),
                    );
                }
                let start = text.len();
                text.push_str(if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                });
                if cell.has_contents() || background.is_some() || cell.underline() {
                    end = text.len();
                }
                let style = HighlightStyle {
                    color: foreground,
                    background_color: background,
                    font_weight: cell.bold().then_some(FontWeight::BOLD),
                    font_style: cell.italic().then_some(FontStyle::Italic),
                    underline: cell.underline().then_some(UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                    fade_out: cell.dim().then_some(0.35),
                    ..Default::default()
                };
                if style != HighlightStyle::default() && end > start {
                    if let Some((range, previous)) = styles.last_mut()
                        && range.end == start
                        && *previous == style
                    {
                        range.end = end;
                    } else {
                        styles.push((start..end, style));
                    }
                }
            }
            text.truncate(end);
            TerminalLine {
                text: text.into(),
                styles,
            }
        })
        .collect()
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
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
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
                font: super::panels::MONO.into(),
                display: None,
            },
            rx,
        ))
    }
    pub fn send(&self, b: Vec<u8>) -> bool {
        self.input.try_send(b).is_ok()
    }
    pub fn process(&mut self, bytes: &[u8]) {
        self.vt.process(bytes);
        self.display = None;
    }
    pub fn end(&mut self) {
        self.ended = true;
        self.display = None;
    }
    pub fn scrollback(&mut self, offset: usize) {
        if self.vt.screen().scrollback() != offset {
            self.vt.screen_mut().set_scrollback(offset);
            self.display = None;
        }
    }
    pub fn render_lines(
        &mut self,
        ink: Hsla,
        paper: Hsla,
        light: bool,
    ) -> impl Iterator<Item = StyledText> + '_ {
        let palette = (ink, paper, light);
        if self.display.as_ref().is_none_or(|(old, _)| *old != palette) {
            self.display = Some((
                palette,
                screen_lines(self.vt.screen(), ink, paper, light, self.ended),
            ));
        }
        self.display.as_ref().unwrap().1.iter().map(|line| {
            StyledText::new(line.text.clone()).with_highlights(line.styles.iter().cloned())
        })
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
            self.display = None;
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
    fn styled_screen_uses_ansi_colors_and_utf8_ranges() {
        let mut vt = vt100::Parser::new(2, 20, 0);
        vt.process("\x1b[31;1mé界\x1b[38;2;34;180;122m✓\x1b[0m plain".as_bytes());
        let ink = rgb(0xeeeeee).into();
        let paper = rgb(0x222222).into();
        let drawn = screen_lines(vt.screen(), ink, paper, false, true);
        assert_eq!(drawn[0].text.as_str(), "é界✓ plain");
        assert_eq!(drawn[0].styles[0].0, 0.."é界".len());
        assert_eq!(
            drawn[0].styles[0].1.color,
            ansi(vt100::Color::Idx(1), false)
        );
        assert_eq!(drawn[0].styles[0].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(drawn[0].styles[1].1.color, Some(rgb(0x22b47a).into()));
        assert_eq!(
            ansi(vt100::Color::Idx(196), false),
            Some(rgb(0xff0000).into())
        );
        let with_cursor = screen_lines(vt.screen(), ink, paper, true, false);
        assert_eq!(
            with_cursor[0].styles.last().unwrap().1.background_color,
            Some(ink)
        );
    }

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
