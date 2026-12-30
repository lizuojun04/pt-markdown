use base64::{Engine, engine::general_purpose::STANDARD};
use crossterm::event::{KeyCode::Char, KeyEvent};
use pt_render::{Document, Mode, TableMode};
use ratatui::prelude::*;
use std::io::{self, Write};

const ACCENT: Color = Color::from_u32(0x74d6c1);
const MUTED: Color = Color::from_u32(0x87a2b8);

#[derive(Default)]
pub(super) struct Browser {
    grid: pt_render::preview::Grid,
    notice: &'static str,
}

impl Browser {
    pub fn draw(&mut self, doc: &Document, f: &mut Frame, body: Rect, bar: Rect, footer: Rect) {
        let table = doc.table().unwrap();
        let n = table.columns().len();
        let rows = table.rows();
        let (row, column) = self.grid.position();
        let cursor = format!(
            "{}/{} rows  {}/{} col",
            (row + 1).min(rows),
            rows,
            (column + 1).min(n),
            n
        );
        let range = self.grid.draw(doc, f, body);
        doc.renderer()
            .plugins()
            .apply_cells(&mut f.buffer_mut().content);
        if self.grid.detail() {
            f.render_widget(
                format!("Cell  {cursor}  ·  j/k scroll   y copy   Esc back").fg(ACCENT),
                footer,
            );
            f.render_widget(self.notice.fg(MUTED), bar);
            return;
        }

        let mode = match table.mode() {
            TableMode::Auto => "AUTO",
            TableMode::Wrap => "WRAP",
            TableMode::NoWrap => "NOWRAP",
        };
        let mut status = format!("{mode}  {cursor}");
        if table.scrollable() {
            status.push_str(&format!("  ↔ {}–{}/{} cols", range.start + 1, range.end, n));
            let w = bar.width as usize;
            let a = w * range.start / n;
            let b = (w * range.end).div_ceil(n);
            f.render_widget(
                Line::from(vec![
                    "─".repeat(a).fg(MUTED),
                    "━".repeat(b - a).fg(ACCENT),
                    "─".repeat(w - b).fg(MUTED),
                ]),
                bar,
            );
        }
        let help = if self.notice.is_empty() {
            "h/l cols   j/k rows   w mode   Enter cell   y copy   q quit"
        } else {
            self.notice
        };
        if status.len() + help.len() < footer.width as usize {
            f.render_widget(Line::from(help).right_aligned().fg(MUTED), footer);
        } else if !self.notice.is_empty() {
            status = self.notice.into();
        } else if status.len() + 31 < footer.width as usize {
            f.render_widget(
                Line::from("h/l cols   w mode   Enter cell")
                    .right_aligned()
                    .fg(MUTED),
                footer,
            );
        }
        f.render_widget(status.fg(ACCENT), footer);
    }

    pub fn key(&mut self, doc: &mut Document, key: KeyEvent) -> io::Result<bool> {
        self.notice = "";
        if key.code == Char('y') {
            if let Some(value) = self.grid.cell(doc) {
                let payload = STANDARD.encode(value.as_bytes());
                let mut out = io::stdout().lock();
                if doc.renderer().mode() == Mode::Tmux {
                    write!(out, "\x1bPtmux;\x1b\x1b]52;c;{payload}\x07\x1b\\")?;
                } else {
                    write!(out, "\x1b]52;c;{payload}\x07")?;
                }
                out.flush()?;
                self.notice = "Copy requested";
            } else {
                self.notice = "No field";
            }

            return Ok(true);
        }
        Ok(self.grid.key(doc, key))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{
        KeyCode::{Down, Enter, Esc},
        KeyModifiers,
    };
    use pt_render::{Format, Renderer};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn cursor_survives_page_changes_modes_detail_and_resizes() {
        let mut doc = Renderer::default().render_as(
            Format::Tsv,
            include_str!("../documents/telemetry.tsv"),
            86,
            "",
        );
        let mut b = Browser::default();
        let mut term = Terminal::new(TestBackend::new(200, 20)).unwrap();
        for (key, width) in [
            (Char('L'), 86),
            (Char('H'), 86),
            (Down, 86),
            (Char('$'), 86),
            (Enter, 86),
            (Esc, 86),
            (Char('w'), 12),
            (Char('w'), 40),
            (Char('w'), 200),
            (Char('G'), 86),
            (Char('g'), 86),
            (Char('g'), 86),
        ] {
            doc.resize(width);
            assert!(
                b.key(&mut doc, KeyEvent::new(key, KeyModifiers::NONE))
                    .unwrap()
            );
            term.draw(|f| {
                b.draw(
                    &doc,
                    f,
                    Rect::new(0, 0, width, 18),
                    Rect::new(0, 18, width, 1),
                    Rect::new(0, 19, width, 1),
                );
            })
            .unwrap();
            if !b.grid.detail() {
                assert!(
                    term.backend()
                        .buffer()
                        .content
                        .iter()
                        .any(|cell| cell.modifier.contains(Modifier::REVERSED)),
                    "{key:?} {width}"
                );
            }
            match key {
                Char('L') => assert!(b.grid.position().1 > 0),
                Char('H') => assert_eq!(b.grid.position().1, 0),
                Enter => assert!(b.grid.detail()),
                Char('w') => assert_eq!((b.grid.position().0, b.grid.position().1), (1, 10)),
                Char('G') => assert_eq!(b.grid.position().0, 4),
                _ => {}
            }
        }
        assert_eq!(b.grid.position().0, 0);
        assert!(
            !b.key(&mut doc, KeyEvent::new(Char('q'), KeyModifiers::NONE))
                .unwrap()
        );
    }
}
