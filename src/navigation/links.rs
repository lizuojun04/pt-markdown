use ratatui::prelude::*;
use std::{ops::Range, sync::Arc};

/// One rendered segment. A wrapped link retains its identity on every row.
#[derive(Clone, Debug)]
pub struct Link {
    pub row: usize,
    pub column: usize,
    pub id: usize,
    pub target: Arc<str>,
}

#[derive(Default)]
pub(crate) struct Links {
    pending: Vec<(usize, Arc<str>, Style)>,
    segments: Vec<Link>,
}

impl Links {
    pub fn in_rows(&self, rows: Range<usize>) -> &[Link] {
        let start = self.segments.partition_point(|s| s.row < rows.start);
        let tail = &self.segments[start..];
        &tail[..tail.partition_point(|s| s.row < rows.end)]
    }

    pub fn tag(&mut self, spans: &mut [Span<'_>], url: &str) {
        let id = self.pending.len();
        let target: Arc<str> = url.into();
        for span in spans {
            if crate::visual::placeholder(span) || span.content.is_empty() {
                continue;
            }
            // Ratatui spans have no metadata slot. Carry a private style handle
            // through wrapping, table layout and media expansion, then restore it
            // before any line is cached or painted.
            let [a, b, c, d] = (self.pending.len() as u32).to_be_bytes();
            self.pending.push((id, target.clone(), span.style));
            span.style = Style::new()
                .fg(Color::Rgb(b, c, d))
                .bg(Color::Indexed(a))
                .rapid_blink();
        }
    }
    pub fn finish(&mut self, lines: &mut [Line<'_>]) {
        self.segments.clear();
        if self.pending.is_empty() {
            return;
        }
        for (row, line) in lines.iter_mut().enumerate() {
            let Some(last) = line
                .spans
                .iter()
                .rposition(|span| span.style.add_modifier.contains(Modifier::RAPID_BLINK))
            else {
                continue;
            };
            let mut column = 0;
            for span in &mut line.spans[..=last] {
                if span.style.add_modifier.contains(Modifier::RAPID_BLINK)
                    && let (Some(Color::Rgb(b, c, d)), Some(Color::Indexed(a))) =
                        (span.style.fg, span.style.bg)
                {
                    let (id, url, style) = &self.pending[u32::from_be_bytes([a, b, c, d]) as usize];
                    span.style = *style;
                    if !span.content.trim().is_empty()
                        && !self
                            .segments
                            .last()
                            .is_some_and(|s| s.row == row && s.id == *id)
                    {
                        self.segments.push(Link {
                            row,
                            column,
                            id: *id,
                            target: url.clone(),
                        })
                    }
                }
                column += span.width();
            }
        }
        self.pending.clear();
    }
}
