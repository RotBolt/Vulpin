//! One read-only patch, two projections. Split rows reference the unified
//! lines so both layouts use exactly the same data and intraline ranges.
use super::*;
use gpui_kit::component::scroll::Scrollbar;
use std::{collections::VecDeque, ops::Range, rc::Rc};

const GREEN: u32 = 0x99e3b2;
const RED: u32 = 0xffb2a1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Header(usize),
    Added,
    Removed,
    Context,
    Metadata,
}

struct Line {
    kind: Kind,
    numbers: [Option<u64>; 2],
    text: String,
    mark: Range<usize>,
    missing_newline: bool,
}

#[derive(Default)]
struct Patch {
    lines: Vec<Line>,
    split: Vec<[Option<usize>; 2]>,
    // Positions in unified and side-by-side layouts.
    starts: Vec<[usize; 2]>,
    added: usize,
    removed: usize,
    columns: usize,
}

fn positions(header: &str) -> Option<[u64; 2]> {
    let mut fields = header.strip_prefix("@@ -")?.split_ascii_whitespace();
    let old = fields.next()?.split(',').next()?.parse().ok()?;
    let new = fields
        .next()?
        .strip_prefix('+')?
        .split(',')
        .next()?
        .parse()
        .ok()?;
    (fields.next()? == "@@").then_some([old, new])
}

// Mark the changed middle of each paired line. Compare scalar values before
// deriving byte boundaries, including when one side is a pure insertion.
fn middle(old: &str, new: &str) -> [Range<usize>; 2] {
    let prefix = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    let suffix = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    [prefix..old.len() - suffix, prefix..new.len() - suffix]
}

impl Patch {
    fn parse(patch: &str) -> Self {
        let mut result = Self::default();
        let mut numbers = [0, 0];
        let mut pending = VecDeque::<usize>::new();
        let hunks = patch.lines().any(|l| positions(l).is_some());
        for raw in patch.split_terminator('\n') {
            let mut line_numbers = [None, None];
            let (kind, text) = if let Some(start) = positions(raw) {
                numbers = start;
                let hunk = result.starts.len();
                result.starts.push([result.lines.len(), result.split.len()]);
                (Kind::Header(hunk), raw)
            } else if result.starts.is_empty() {
                // The enclosing view already identifies the file.
                if hunks
                    && ["diff --git ", "index ", "--- ", "+++ "]
                        .iter()
                        .any(|s| raw.starts_with(s))
                {
                    continue;
                }
                (Kind::Metadata, raw)
            } else if raw.starts_with("\\ ") {
                if let Some(line) = result.lines.last_mut() {
                    line.missing_newline = true;
                    result.columns = result.columns.max(line.text.len() + 28);
                }
                continue;
            } else {
                let (kind, text) = match raw.as_bytes().first() {
                    Some(b'+') => (Kind::Added, &raw[1..]),
                    Some(b'-') => (Kind::Removed, &raw[1..]),
                    Some(b' ') => (Kind::Context, &raw[1..]),
                    _ => (Kind::Metadata, raw),
                };
                for side in 0..2 {
                    if kind == Kind::Context || kind == [Kind::Removed, Kind::Added][side] {
                        line_numbers[side] = Some(numbers[side]);
                        numbers[side] = numbers[side].saturating_add(1);
                    }
                }
                (kind, text)
            };
            let i = result.lines.len();
            // Keep tabs and CRLF changes distinguishable from spaces and LF.
            let text = text.replace('\t', "→   ").replace('\r', "␍");
            // Reserve space for wide glyphs in horizontally scrolling rows.
            let width = text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            result.columns = result.columns.max(width);
            let mut mark = 0..0;
            match kind {
                Kind::Removed => {
                    result.removed += 1;
                    pending.push_back(result.split.len());
                    result.split.push([Some(i), None]);
                }
                Kind::Added => {
                    result.added += 1;
                    if let Some(row) = pending.pop_front() {
                        let old = result.split[row][0].expect("pending deletion");
                        [result.lines[old].mark, mark] = middle(&result.lines[old].text, &text);
                        result.split[row][1] = Some(i);
                    } else {
                        result.split.push([None, Some(i)]);
                    }
                }
                _ => {
                    pending.clear();
                    result.split.push([Some(i); 2]);
                }
            }
            result.lines.push(Line {
                kind,
                numbers: line_numbers,
                text,
                mark,
                missing_newline: false,
            });
        }
        result
    }

    fn row(&self, index: usize, side: Option<usize>, current: usize, width: Pixels) -> Div {
        let mut row = div()
            .flex()
            .items_center()
            .min_w(width)
            .h(px(23.))
            .whitespace_nowrap()
            .font_family(panels::MONO)
            .text_size(px(13.))
            .line_height(px(23.));
        let index = side.map_or(Some(index), |s| self.split[index][s]);
        let Some(index) = index else {
            return row.bg(ui_color(0x202228));
        };
        let line = &self.lines[index];
        let (fg, bg, sign, accent) = match line.kind {
            Kind::Header(hunk) => {
                let active = hunk == current;
                return row
                    .bg(ui_color(if active { 0x293c58 } else { 0x222e40 }))
                    .border_l_2()
                    .border_color(ui_color(if active { BLUE } else { 0x222e40 }))
                    .px_3()
                    .text_color(ui_color(BLUE))
                    .child(line.text.clone());
            }
            Kind::Metadata => {
                return row
                    .px_3()
                    .bg(ui_color(PANEL))
                    .text_color(ui_color(DIM))
                    .child(line.text.clone());
            }
            Kind::Added => (GREEN, 0x20382e, "+", 0x316644),
            Kind::Removed => (RED, 0x402a2d, "−", 0x783b44),
            Kind::Context => (INK, BG, " ", BG),
        };
        row = row.bg(ui_color(bg)).text_color(ui_color(fg));
        for (col, number) in line.numbers.iter().enumerate() {
            if side.is_none_or(|s| s == col) {
                row = row.child(
                    div()
                        .w(px(56.))
                        .flex_shrink_0()
                        .pr_2()
                        .text_right()
                        .text_size(px(12.))
                        .text_color(ui_color(DIM))
                        .child(number.map(|n| n.to_string()).unwrap_or_default()),
                );
            }
        }
        row = row.child(div().w(px(24.)).text_center().flex_shrink_0().child(sign));
        if line.mark.is_empty() {
            row = row.child(line.text.clone());
        } else {
            row = row
                .child(line.text[..line.mark.start].to_owned())
                .child(
                    div()
                        .bg(ui_color(accent))
                        .text_color(ui_color(0xffffff))
                        .child(line.text[line.mark.clone()].to_owned()),
                )
                .child(line.text[line.mark.end..].to_owned());
        }
        row.when(line.missing_newline, |d| {
            d.child(
                div()
                    .ml_3()
                    .text_color(ui_color(DIM))
                    .child("No newline at end of file"),
            )
        })
    }
}

pub(super) struct Diff {
    patch: Rc<Patch>,
    side_by_side: bool,
    current: usize,
    scroll: UniformListScrollHandle,
}

impl Diff {
    pub(super) fn new(patch: &str) -> Self {
        Self {
            patch: Rc::new(Patch::parse(patch)),
            side_by_side: false,
            current: 0,
            scroll: UniformListScrollHandle::new(),
        }
    }

    fn jump(&mut self, index: usize) {
        if let Some(starts) = self.patch.starts.get(index) {
            self.current = index;
            self.scroll
                .scroll_to_item_strict(starts[usize::from(self.side_by_side)], ScrollStrategy::Top);
        }
    }

    fn column(&self, side: Option<usize>, available: Pixels, cx: &Context<Studio>) -> Div {
        let patch = self.patch.clone();
        let count = if side.is_some() {
            patch.split.len()
        } else {
            patch.lines.len()
        };
        let current = self.current;
        let fonts = cx.text_system();
        let font_id = fonts.resolve_font(&font(panels::MONO));
        let cell = fonts
            .advance(font_id, px(13.), '0')
            .map_or(px(8.), |s| s.width);
        let width =
            available.max(cell * patch.columns + px(if side.is_some() { 100. } else { 156. }));
        let id = match side {
            None => "diff-unified",
            Some(0) => "diff-before",
            _ => "diff-after",
        };
        // Equal row heights and widths let both columns share a scroll offset.
        let list = uniform_list(id, count, move |range: Range<usize>, _, _| {
            range
                .map(|index| patch.row(index, side, current, width))
                .collect()
        })
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .flex_1()
            .min_w_0()
            .relative()
            .overflow_hidden()
            .when(side == Some(1), |d| {
                d.border_l_1().border_color(ui_color(EDGE))
            })
            .child(list)
            .when(side != Some(0), |d| {
                d.child(Scrollbar::new(&self.scroll).viewport_from_layout())
            })
    }

    pub(super) fn render(&self, width: Pixels, cx: &Context<Studio>) -> Div {
        let mut tools = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(ui_color(EDGE));
        for (label, split) in [("Unified", false), ("Side by side", true)] {
            tools = tools.child(
                div()
                    .id(label)
                    .test_support()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(self.side_by_side == split, |d| {
                        d.bg(ui_color(0x324561)).text_color(ui_color(0xc6dbff))
                    })
                    .when(self.side_by_side != split, |d| {
                        d.text_color(ui_color(DIM)).hover(|d| d.bg(ui_color(EDGE)))
                    })
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(view) = s.current_diff_mut() {
                            view.side_by_side = split;
                            view.scroll = UniformListScrollHandle::new();
                            view.jump(view.current);
                            cx.notify();
                        }
                    })),
            );
        }
        tools = tools
            .child(
                div()
                    .ml_2()
                    .text_color(ui_color(GREEN))
                    .child(format!("+{}", self.patch.added)),
            )
            .child(
                div()
                    .text_color(ui_color(RED))
                    .child(format!("−{}", self.patch.removed)),
            )
            .child(div().flex_1());
        let n = self.patch.starts.len();
        if n > 0 {
            for (label, step) in [("Previous hunk", n - 1), ("Next hunk", 1)] {
                tools = tools.child(action(label).on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(view) = s.current_diff_mut() {
                        view.jump((view.current + step) % n);
                        cx.notify();
                    }
                })));
                if label == "Previous hunk" {
                    tools = tools.child(
                        div()
                            .text_color(ui_color(DIM))
                            .child(format!("{} / {n}", self.current + 1)),
                    );
                }
            }
        }
        let mut rows = div().flex().flex_1().min_h_0().min_w_0();
        if self.patch.lines.is_empty() {
            rows = rows
                .p_4()
                .text_color(ui_color(DIM))
                .child("No changes in this comparison");
        } else if self.side_by_side {
            rows = rows
                .child(self.column(Some(0), width * 0.5, cx))
                .child(self.column(Some(1), width * 0.5, cx));
        } else {
            rows = rows.child(self.column(None, width, cx));
        }
        let mut body = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(tools);
        if self.side_by_side {
            body =
                body.child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .bg(ui_color(PANEL))
                        .text_color(ui_color(DIM))
                        .border_b_1()
                        .border_color(ui_color(EDGE))
                        .children(["Before", "After"].into_iter().map(|label| {
                            div().flex_1().px_3().py_1().text_size(px(12.)).child(label)
                        })),
                );
        }
        body.child(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::{Patch, middle};

    #[test]
    fn aligns_unequal_runs_and_restarts_numbers_across_hunks() {
        let patch = Patch::parse(
            "diff --git a/f b/f\nindex abc..def\n--- a/f\n+++ b/f\n@@ -8,4 +8,3 @@ fun x\n first\n-old\n-gone\n+new\n last\n@@ -30 +29,2 @@\n---\n+++\n+extra\n",
        );
        assert_eq!(patch.starts, [[0, 0], [6, 5]]);
        assert_eq!((patch.added, patch.removed), (3, 3));
        assert_eq!(patch.split[2], [Some(2), Some(4)]);
        assert_eq!(patch.split[3], [Some(3), None]);
        assert_eq!(patch.lines[5].numbers, [Some(11), Some(10)]);
        assert_eq!(patch.lines[7].numbers, [Some(30), None]);
        assert_eq!(patch.lines[8].numbers, [None, Some(29)]);
        assert_eq!(patch.split[7], [None, Some(9)]);
    }

    #[test]
    fn marks_unicode_changes_without_splitting_scalars() {
        let old = "λ = '😃'";
        let new = "λ = '😀'";
        let [a, b] = middle(old, new);
        assert_eq!(&old[a], "😃");
        assert_eq!(&new[b], "😀");
        assert_eq!(middle("été", "été!"), [5..5, 5..6]);
        assert_eq!(middle("foo", "foo"), [3..3, 3..3]);
    }

    #[test]
    fn metadata_and_missing_newlines_are_visible_and_never_increment_numbers() {
        let meta = Patch::parse("old mode 100644\nnew mode 100755\n");
        assert!(meta.starts.is_empty());
        assert_eq!(meta.lines[1].text, "new mode 100755");
        let patch = Patch::parse("@@ -1 +1 @@\n-\tfoo\n\\ No newline at end of file\n+    foo\r\n");
        assert_eq!(patch.split[1], [Some(1), Some(2)]);
        assert!(patch.lines[1].missing_newline);
        assert!(!patch.lines[2].missing_newline);
        assert_eq!(patch.lines[2].numbers, [None, Some(1)]);
        assert_eq!(patch.lines[2].text, "    foo␍");
        assert!(!patch.lines[1].mark.is_empty());
        let added = Patch::parse("@@ -0,0 +1 @@\n+initial\n");
        assert_eq!(added.lines[1].numbers, [None, Some(1)]);
        assert_eq!(added.split[1], [None, Some(1)]);
    }
}
