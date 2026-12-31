use super::{DataType, Table, TableMode, TablePosition};
use crate::{Lines, theme};
use pt_document::Sheet;
use ratatui::prelude::*;
use std::{borrow::Cow, ops::Range};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The column range is the horizontal viewport. In a folded grid some bands
/// can be below the bottom edge. Use [Self::cell_area] to locate visible cells.
#[derive(Default)]
pub struct TableWindow {
    pub lines: Lines,
    pub columns: Range<usize>,
    /// Data records including any partially visible ones, excluding the header.
    pub rows: Range<usize>,
    /// Visual lines occupied by the header and its separator.
    pub header_height: usize,
    /// The last record continues below the viewport.
    pub more_lines: bool,
    bands: Vec<Band>,
    gutter: usize,
}

struct Band {
    row: usize,
    columns: Range<usize>,
    lines: Range<usize>,
}

impl TableWindow {
    /// Visible portion of a data cell relative to the viewport, for a cursor or hit testing.
    pub fn cell_area(&self, row: usize, column: usize) -> Option<Rect> {
        let band = self
            .bands
            .iter()
            .find(|b| b.row == row && b.columns.contains(&column))?;
        let spans = &self.lines.get(band.lines.start)?.spans;
        let index = 2 * (column - band.columns.start + usize::from(self.gutter > 0));
        let x = spans.get(..index)?.iter().map(Span::width).sum::<usize>();
        Some(Rect::new(
            x as u16,
            band.lines.start as u16,
            spans.get(index)?.width() as u16,
            band.lines.len() as u16,
        ))
    }
}

struct Grid<'a> {
    plan: &'a Table,
    data: &'a dyn Sheet,
    source: &'a str,
    columns: Range<usize>,
}

impl Table {
    pub(crate) fn record(
        &self,
        data: &dyn Sheet,
        source: &str,
        record: usize,
        column: usize,
    ) -> Lines {
        let grid = Grid {
            plan: self,
            data,
            source,
            columns: self.visible_columns(column),
        };
        let mut view = TableWindow::default();
        grid.record(&mut view, record, 0, usize::MAX);
        if record < self.rows {
            view.lines.push(grid.rule())
        }
        view.lines
    }

    pub(crate) fn window(
        &self,
        data: &dyn Sheet,
        source: &str,
        pos: TablePosition,
        height: usize,
    ) -> TableWindow {
        let columns = self.visible_columns(pos.column);
        let grid = Grid {
            plan: self,
            data,
            source,
            columns: columns.clone(),
        };
        let row = pos.row.min(self.rows.saturating_sub(1));
        let mut view = TableWindow {
            columns,
            gutter: self.gutter,
            rows: row..row,
            ..TableWindow::default()
        };
        if height == 0 || self.columns.is_empty() {
            return view;
        }
        let header_limit = if self.rows == 0 {
            height
        } else {
            (height / 2).max(1)
        };
        let rule = grid.rule();
        grid.record(&mut view, 0, 0, header_limit);
        if view.lines.len() + 1 < height && self.rows > 0 {
            view.lines.push(rule.clone());
        }
        view.header_height = view.lines.len();
        for i in row..self.rows {
            if view.lines.len() >= height {
                break;
            }
            if i > row {
                if view.lines.len() + 1 >= height {
                    break;
                }
                view.lines.push(rule.clone());
            }
            view.more_lines = grid.record(
                &mut view,
                i + 1,
                if i == row { pos.line } else { 0 },
                height,
            );
            view.rows.end = i + 1;
        }
        view
    }
}

impl Grid<'_> {
    fn rule(&self) -> Line<'static> {
        let mut rule = String::new();
        if self.plan.gutter > 0 {
            rule.push_str(&"─".repeat(self.plan.gutter - 3));
            rule.push_str("─┼─");
        }
        for col in self.columns.clone().take(self.plan.band) {
            if col > self.columns.start {
                rule.push_str("─┼─");
            }
            rule.push_str(&"─".repeat(self.plan.width(col)));
        }
        Line::from(rule).fg(theme::TABLE_RULE)
    }

    fn prefix(&self, record: usize, first: bool) -> Line<'static> {
        let mut line = Line::default();
        if self.plan.gutter == 0 {
            return line;
        }
        let w = self.plan.gutter - 3;
        let label = if !first {
            String::new()
        } else if record == 0 {
            match (
                self.columns.start != 0,
                self.columns.end < self.plan.columns.len(),
            ) {
                (true, true) => "↔",
                (false, true) => "→",
                (true, false) => "←",
                _ => "#",
            }
            .to_owned()
        } else {
            record.to_string()
        };
        line.push_span(format!("{label:>w$}").fg(theme::SUBTEXT0));
        line.push_span(" │ ".fg(theme::TABLE_RULE));
        line
    }

    fn record(&self, view: &mut TableWindow, record: usize, mut skip: usize, limit: usize) -> bool {
        let out = &mut view.lines;
        let initial = out.len();
        let mut start = self.columns.start;
        while start < self.columns.end {
            if out.len() >= limit {
                return true;
            }
            let left = limit - out.len();
            let end = (start + self.plan.band).min(self.columns.end);
            let values = self.data.cells(self.source, record, start..end);
            let wrap = self.plan.mode != TableMode::NoWrap;
            let mut height = 1;
            let cells = (start..end)
                .map(|col| {
                    let raw = values.get(col - start).map_or("", |s| s.as_ref());
                    let width = self.plan.width(col);
                    if raw.len() <= width && raw.as_bytes().iter().all(|b| matches!(b, 32..=126)) {
                        return None;
                    }
                    let chunks = split(
                        raw,
                        self.plan.width(col),
                        wrap,
                        left.saturating_add(skip).saturating_add(1),
                    );
                    height = height.max(chunks.len());
                    Some(chunks)
                })
                .collect::<Vec<_>>();
            if end == self.columns.end && out.len() == initial {
                skip = skip.min(height - 1);
            }
            if record > 0 && skip < height {
                view.bands.push(Band {
                    row: record - 1,
                    columns: start..end,
                    lines: out.len()..out.len() + (height - skip).min(left),
                });
            }
            for y in skip..height {
                if out.len() == limit {
                    return true;
                }
                let mut line = self.prefix(record, out.len() == initial);
                line.spans.reserve(cells.len() * 2);
                for (j, chunks) in cells.iter().enumerate() {
                    if j > 0 {
                        line.push_span(" │ ".fg(theme::TABLE_RULE));
                    }
                    let col = start + j;
                    let numeric = self.plan.columns[col].kind == DataType::Number;
                    let color = if record == 0 {
                        theme::H2
                    } else if numeric {
                        theme::TEAL
                    } else {
                        theme::TEXT
                    };
                    let text = match chunks {
                        Some(parts) => parts.get(y).map(String::as_str).unwrap_or_default(),
                        None if y == 0 => values.get(j).map(Cow::as_ref).unwrap_or_default(),
                        None => "",
                    };
                    let pad = self.plan.width(col).saturating_sub(text.width());
                    let mut content = String::with_capacity(pad + text.len());
                    if numeric {
                        content.extend(std::iter::repeat_n(' ', pad));
                    }
                    content.push_str(text);
                    if !numeric {
                        content.extend(std::iter::repeat_n(' ', pad));
                    }
                    line.push_span(content.fg(color));
                }
                out.push(if record == 0 { line.bold() } else { line });
            }
            skip = skip.saturating_sub(height);
            start = end;
        }
        false
    }
}

// Stop at the first invisible line. A single quoted field may be megabytes long.
fn split(raw: &str, width: usize, wrap: bool, limit: usize) -> Vec<String> {
    let mut result = vec![];
    let mut line = String::new();
    let mut used = 0;
    let expanded = raw.graphemes(true).flat_map(|g| {
        if g == "\t" {
            std::iter::repeat_n(" ", 4)
        } else {
            std::iter::repeat_n(g, 1)
        }
    });
    for g in expanded {
        let newline = matches!(g, "\r\n" | "\n" | "\r");
        if !newline && g.chars().any(char::is_control) {
            continue;
        }
        let size = g.width();
        if newline || used + size > width {
            if !wrap {
                if used >= width
                    && let Some((i, _)) = line.grapheme_indices(true).next_back()
                {
                    line.truncate(i);
                }
                line.push('…');
                break;
            }
            if newline || used > 0 {
                result.push(std::mem::take(&mut line));
                if result.len() == limit {
                    return result;
                }
                used = 0;
            }
            if newline {
                continue;
            }
        }
        if size > width {
            line.push('…');
            used += 1;
        } else {
            line.push_str(g);
            used += size;
        }
    }
    result.push(line);
    result
}

// The table has already measured its cells. Skip a second Unicode layout pass
// for ASCII values and box drawing; keep Ratatui's grapheme handling otherwise.
impl Widget for &TableWindow {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        if area.is_empty() {
            return;
        }
        for (i, line) in self.lines.iter().take(area.height as usize).enumerate() {
            let y = area.y + i as u16;
            let start = buf.index_of(area.x, y);
            let row = &mut buf.content[start..start + area.width as usize];
            let mut x = 0;
            for span in &line.spans {
                if x >= row.len() {
                    break;
                }
                let style = line.style.patch(span.style);
                let s = span.content.as_ref();
                if s.is_ascii() {
                    let n = s.len().min(row.len() - x);
                    for (i, cell) in row[x..x + n].iter_mut().enumerate() {
                        cell.set_symbol(&s[i..i + 1]).set_style(style);
                    }
                    x += n;
                } else if s == " │ " || line.style.fg == Some(theme::TABLE_RULE) {
                    for (cell, (i, c)) in row[x..].iter_mut().zip(s.char_indices()) {
                        cell.set_symbol(&s[i..i + c.len_utf8()]).set_style(style);
                        x += 1;
                    }
                } else {
                    for g in s.graphemes(true) {
                        let n = g.width();
                        if n == 0 {
                            continue;
                        }
                        if x + n > row.len() {
                            x = row.len();
                            break;
                        }
                        row[x].set_symbol(g).set_style(style);
                        for cell in &mut row[x + 1..x + n] {
                            cell.reset();
                        }
                        x += n;
                    }
                }
            }
            if line.style != Style::default() {
                for cell in &mut row[x..] {
                    cell.set_style(line.style);
                }
            }
        }
    }
}
