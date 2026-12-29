use crate::{
    Diagram, Lines, MediaId, Placement, Renderer, Request, Snippet, Status, Update, markdown,
};
use ratatui::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

/// A line relative to the end of a media band or a table divider. Capture
/// before applying measurements and resolve after reflow of the same source.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    row: usize,
    point: Option<(Pin, isize)>,
}

#[derive(Clone, Copy, Debug)]
enum Pin {
    Band(usize),
    Rule(usize),
}

/// A retained layout. Scrolling only paints the requested viewport.
pub struct Document {
    renderer: Renderer,
    source: String,
    base: String,
    width: u16,
    lines: Lines,
    media: Vec<Diagram>,
    index: Option<Box<MediaIndex>>,
    rules: Vec<usize>,
    code: markdown::CodeCache,
}

impl Document {
    pub(crate) fn new(renderer: Renderer, source: String, width: u16, base: String) -> Self {
        let mut doc = Self {
            renderer,
            source,
            width,
            base,
            lines: vec![],
            media: vec![],
            index: None,
            rules: vec![],
            code: markdown::CodeCache::default(),
        };
        doc.layout();
        doc
    }

    fn layout(&mut self) {
        let text = self.source.trim_start_matches('\u{feff}');
        let clean;
        let text = if text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            clean = markdown::clean_markdown(text);
            &clean
        } else {
            text
        };
        self.code.reclaim(&mut self.lines);
        self.lines = markdown::markdown_body(
            text,
            self.width.max(1) as usize,
            &self.base,
            Some(&mut self.media),
            &self.renderer,
            &mut self.code,
        );
        if self.media.is_empty() {
            self.index = None;
        } else {
            self.index.get_or_insert_default().rebuild(&self.media);
        }
        self.rules.clear();
        self.rules.extend(markdown::table_rules(&self.lines));
    }

    /// Compact retained lines when loading history. Do not run per token.
    pub fn shrink_to_fit(&mut self) {
        self.lines.shrink_to_fit();
        for line in &mut self.lines {
            line.spans.shrink_to_fit();
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    /// Recover the owned source when moving a document to a new resource scope.
    pub fn into_source(self) -> String {
        self.source
    }
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }
    pub fn base(&self) -> &str {
        &self.base
    }
    pub fn width(&self) -> u16 {
        self.width
    }
    pub fn height(&self) -> usize {
        self.lines.len()
    }
    /// Semantic colors are resolved by [Self::paint] or [crate::Plugins::apply].
    pub fn lines(&self) -> &Lines {
        &self.lines
    }
    pub fn snippets(&self) -> &[Snippet] {
        &self.code.snippets
    }
    pub fn media(&self) -> &[Diagram] {
        &self.media
    }

    /// Replace a revision in the same resource scope. Changing workspaces must
    /// create a new document even when the relative URLs look the same.
    pub fn replace(&mut self, source: impl Into<String>) {
        let source = source.into();
        if self.source == source {
            return;
        }
        self.source = source;
        self.layout();
    }
    pub fn append(&mut self, text: &str) {
        self.append_batch([text]);
    }

    /// Coalesce all deltas available for one display frame. Markdown references
    /// can change earlier paragraphs, so parsing is performed once per batch.
    pub fn append_batch<'a>(&mut self, deltas: impl IntoIterator<Item = &'a str>) {
        let start = self.source.len();
        self.source.extend(deltas);
        if start != self.source.len() {
            self.layout();
        }
    }

    /// Reconfigure a live view. A mode change invalidates incompatible work,
    /// whereas changing theme or key labels retains completed media.
    pub fn configure(&mut self, renderer: Renderer, width: u16) {
        if renderer.mode != self.renderer.mode {
            self.media.clear();
        } else if renderer.cell != self.renderer.cell {
            self.media.retain_mut(|d| {
                d.metrics = renderer.cell;
                !matches!(d.kind(), crate::Kind::Inline | crate::Kind::Display)
            });
        } else if width == self.width
            && renderer.key == self.renderer.key
            && std::sync::Arc::ptr_eq(&renderer.plugins, &self.renderer.plugins)
        {
            return;
        }
        self.code.discard_frames();
        self.width = width;
        self.renderer = renderer;
        self.layout();
    }
    pub fn resize(&mut self, width: u16) {
        if self.width != width {
            self.width = width;
            self.code.discard_frames();
            self.layout();
        }
    }

    /// Resolve an in-flight request without scanning the document.
    pub fn request(&self, id: MediaId) -> Option<Request> {
        self.index
            .as_ref()?
            .occurrences(id)
            .next()
            .map(|i| self.media[i].request())
    }

    /// Visible occurrences in row order, including multiple placements of one asset.
    pub fn visible(&self, rows: Range<usize>) -> impl Iterator<Item = &Diagram> + '_ {
        self.index
            .iter()
            .flat_map(move |index| index.intersect(rows.clone()))
            .map(|i| &self.media[i])
    }

    /// Pending requests intersecting a prefetch window. Applications control
    /// in-flight deduplication, concurrency, caching and cancellation by ID.
    pub fn pending(&self, rows: Range<usize>) -> impl Iterator<Item = Request> + '_ {
        let mut seen = HashSet::new();
        self.visible(rows)
            .filter(move |d| d.status() == Status::Pending && seen.insert(d.id()))
            .map(Diagram::request)
    }
    /// Apply a batch in order and reflow once. Stale generations and duplicate
    /// completions are ignored. Returns whether the view changed.
    pub fn apply(&mut self, updates: impl IntoIterator<Item = Update>) -> bool {
        let Some(index) = &self.index else {
            return false;
        };
        let mut changed = false;
        for update in updates {
            for i in index.occurrences(update.id()) {
                changed |= self.media[i].apply(&update);
            }
        }
        if changed {
            self.layout();
        }
        changed
    }
    /// Drop cached offscreen artwork while retaining geometry and generation.
    /// The caller can restore a hit with apply or request it on next visibility.
    pub fn release(&mut self, id: MediaId) {
        let Some(index) = &self.index else { return };
        for i in index.occurrences(id) {
            self.media[i].release();
        }
    }

    /// Invalidate all placements of a resource, including its in-flight work.
    pub fn invalidate(&mut self, id: MediaId) -> bool {
        self.invalidate_many([id])
    }
    pub fn invalidate_many(&mut self, ids: impl IntoIterator<Item = MediaId>) -> bool {
        let Some(index) = &self.index else {
            return false;
        };
        let mut changed = false;
        for id in ids {
            let mut replacement = None;
            for i in index.occurrences(id) {
                if self.media[i].id() == id {
                    self.media[i].reset(*replacement.get_or_insert_with(MediaId::new));
                    changed = true;
                }
            }
        }
        if changed {
            self.layout();
        }
        changed
    }

    pub fn anchor(&self, row: usize) -> Anchor {
        let band = self.index.as_ref().and_then(|index| {
            let bands = &index.bands;
            let pos = bands.partition_point(|&(start, _, _)| start < row);
            let (_, end, item) = bands[pos.checked_sub(1)?];
            Some((Pin::Band(item), end))
        });
        let rule = self
            .rules
            .partition_point(|&y| y <= row)
            .checked_sub(1)
            .map(|i| (Pin::Rule(i), self.rules[i]));
        let point = band
            .into_iter()
            .chain(rule)
            .max_by_key(|(_, y)| *y)
            .map(|(pin, y)| (pin, row as isize - y as isize));
        Anchor { row, point }
    }
    pub fn locate(&self, anchor: Anchor) -> usize {
        anchor
            .point
            .and_then(|(pin, offset)| {
                Some(match pin {
                    Pin::Rule(i) => self.rules.get(i)?.saturating_add_signed(offset),
                    Pin::Band(i) => {
                        let band = self.media.get(i)?.band();
                        band.end.saturating_add_signed(offset).max(band.start)
                    }
                })
            })
            .unwrap_or(anchor.row)
            .min(self.height().saturating_sub(1))
    }

    /// Paint only visible rows. Pass all placements of the frame together to
    /// [crate::graphics::Graphics::sync] after Ratatui has flushed its text.
    pub fn paint(
        &self,
        frame: &mut Frame,
        area: Rect,
        top: usize,
        placements: &mut Vec<Placement>,
    ) {
        let area = area.intersection(frame.area());
        if area.is_empty() {
            return;
        }
        let Some(rows) = self.lines.get(top..) else {
            return;
        };
        for (i, line) in rows.iter().take(area.height as usize).enumerate() {
            frame.render_widget(line, Rect::new(area.x, area.y + i as u16, area.width, 1));
        }
        for d in self.visible(top..top + area.height as usize) {
            d.paint(frame, area, -(top as isize), placements);
        }
        if self.renderer.mode == crate::Mode::Mono {
            crate::graphics::monochrome(frame.buffer_mut(), area);
        } else {
            self.renderer.plugins.apply(frame.buffer_mut(), area);
        }
    }
}

#[derive(Default)]
struct MediaIndex {
    heads: HashMap<MediaId, usize>,
    next: Vec<Option<usize>>,
    rows: Vec<Row>,
    bands: Vec<(usize, usize, usize)>,
}

struct Row {
    range: Range<usize>,
    max_end: usize,
    index: usize,
}

impl MediaIndex {
    fn rebuild(&mut self, media: &[Diagram]) {
        self.heads.clear();
        self.next.clear();
        self.rows.clear();
        self.bands.clear();
        for (index, d) in media.iter().enumerate() {
            self.next.push(self.heads.insert(d.id(), index));
            if let Some(range) = d.lines_in_row() {
                self.rows.push(Row {
                    range,
                    max_end: 0,
                    index,
                });
            }
            let band = d.band();
            if !band.is_empty() {
                self.bands.push((band.start, band.end, index));
            }
        }
        // Cells on one table row can have different vertical offsets and heights.
        self.rows.sort_by_key(|r| r.range.start);
        let mut end = 0;
        for r in &mut self.rows {
            end = end.max(r.range.end);
            r.max_end = end;
        }
        self.bands.sort_unstable();
    }

    fn occurrences(&self, id: MediaId) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.heads.get(&id).copied(), |&i| self.next[i])
    }

    fn intersect(&self, rows: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let first = self.rows.partition_point(|r| r.max_end <= rows.start);
        self.rows[first..]
            .iter()
            .take_while(move |r| r.range.start < rows.end)
            .filter(move |r| r.range.end > rows.start && rows.start < rows.end)
            .map(|r| r.index)
    }
}
