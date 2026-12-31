//! Optional terminal controls for a virtual table. The host owns chrome and clipboard.
use crate::{Document, TablePosition, layout};
use crossterm::event::{
    KeyCode::{Char, Down, Enter, Esc, Left, PageDown, PageUp, Right, Up},
    KeyEvent, KeyModifiers,
};
use ratatui::prelude::*;

#[derive(Default)]
pub struct Grid {
    row: usize,
    column: usize,
    top: usize,
    first: usize,
    page: usize,
    detail: Option<usize>,
    detail_width: u16,
    lines: crate::Lines,
    pending_g: bool,
}

impl Grid {
    pub fn start_at(&mut self, row: usize, column: usize) {
        self.row = row;
        self.top = row;
        self.first = column;
        self.column = column;
    }
    pub fn position(&self) -> (usize, usize) {
        (self.row, self.column)
    }
    pub fn detail(&self) -> bool {
        self.detail.is_some()
    }
    pub fn cell<'a>(&self, doc: &'a Document) -> Option<std::borrow::Cow<'a, str>> {
        doc.table_cell(self.row, self.column)
    }
    /// Returns the visible columns. The host applies its theme to the frame.
    pub fn draw(&mut self, doc: &Document, f: &mut Frame, body: Rect) -> std::ops::Range<usize> {
        let Some(table) = doc.table() else {
            return 0..0;
        };
        let rows = table.rows();
        self.row = self.row.min(rows.saturating_sub(1));
        self.column = self.column.min(table.columns().len().saturating_sub(1));
        if let Some(offset) = self.detail.as_mut() {
            if self.detail_width != body.width {
                let value = doc.table_cell(self.row, self.column).unwrap_or_default();
                self.lines = layout::clean(&value)
                    .split('\n')
                    .flat_map(|s| layout::wrap(Line::from(s.to_owned()), body.width as usize))
                    .collect();
                self.detail_width = body.width;
            }
            let lines = &self.lines;
            *offset = (*offset).min(lines.len().saturating_sub(body.height as usize));
            for (i, line) in lines
                .iter()
                .skip(*offset)
                .take(body.height as usize)
                .enumerate()
            {
                f.render_widget(line, Rect::new(body.x, body.y + i as u16, body.width, 1));
            }
            return self.column..self.column + 1;
        }
        self.first = table.reveal(self.first, self.column);
        self.top = self.top.min(self.row);

        let window = |row, column| {
            doc.table_window(
                TablePosition {
                    row,
                    column,
                    line: 0,
                },
                body.height as usize,
            )
            .unwrap()
        };
        let mut view = window(self.top, self.first);
        if rows > 0 && view.cell_area(self.row, self.column).is_none() {
            self.top = self.row;
            if table.bands() > 1 {
                self.first = table.reveal(self.column, self.column);
            }
            view = window(self.top, self.first);
        }
        f.render_widget(&view, body);
        self.page = view.rows.len().max(1);
        if let Some(mut area) = view.cell_area(self.row, self.column) {
            area.x += body.x;
            area.y += body.y;
            f.buffer_mut().set_style(area, Style::default().reversed());
        }

        view.columns
    }
    /// False means the host can close the preview.
    pub fn key(&mut self, doc: &mut Document, key: KeyEvent) -> bool {
        let Some(t) = doc.table() else { return false };
        let last = t.columns().len().saturating_sub(1);
        let bottom = t.rows().saturating_sub(1);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half = self.page.div_ceil(2).max(1);

        let gg = self.pending_g && key.code == Char('g');
        self.pending_g = !gg && key.code == Char('g');
        match key.code {
            Esc | Char('q') if self.detail.is_none() => return false,
            Esc | Char('q') | Enter => {
                self.detail_width = 0;
                self.lines.clear();
                self.detail =
                    if self.detail.is_none() && doc.table_cell(self.row, self.column).is_some() {
                        Some(0)
                    } else {
                        None
                    };
            }
            code if self.detail.is_some() => {
                let offset = self.detail.as_mut().unwrap();
                match code {
                    Char('j') | Down => *offset += 1,
                    Char('k') | Up => *offset = offset.saturating_sub(1),
                    Char('G') => *offset = usize::MAX,
                    Char('g') if gg => *offset = 0,
                    _ => {}
                }
            }
            Char('j') | Down => self.row = (self.row + 1).min(bottom),
            Char('k') | Up => self.row = self.row.saturating_sub(1),
            Char('h') | Left => self.column = self.column.saturating_sub(1),
            Char('l') | Right => self.column = (self.column + 1).min(last),
            Char('H' | 'L') if t.scrollable() => {
                self.first = if key.code == Char('H') {
                    t.page_left(self.first)
                } else {
                    t.page_right(self.first)
                };
                self.column = self.first;
            }
            Char('0') => self.column = 0,
            Char('$') => self.column = last,
            Char('g') if gg => self.row = 0,
            Char('G') => self.row = bottom,
            PageDown => self.row = (self.row + self.page).min(bottom),
            PageUp => self.row = self.row.saturating_sub(self.page),
            Char('d') if ctrl => self.row = (self.row + half).min(bottom),
            Char('u') if ctrl => self.row = self.row.saturating_sub(half),
            Char('w') => doc.set_table_mode(t.mode().next()),
            _ => {}
        }
        self.top = self
            .top
            .min(self.row)
            .max((self.row + 1).saturating_sub(self.page.max(1)));
        true
    }
}
