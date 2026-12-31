use crate::{
    Diagram, Lines, MediaId, Placement, Renderer, Request, Snippet, Status, Update, layout,
};
use crate::{
    Table, TableMode, TablePosition, TableWindow,
    format::{Content, Parsed, Sheet},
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

// Streaming revisions need amortized appends. Opening an embedded table must
// share the bytes its offsets refer to until the preview itself is edited.
pub(crate) enum Source {
    Owned(String),
    Shared(std::sync::Arc<str>),
}

impl std::ops::Deref for Source {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Source::Owned(s) => s,
            Source::Shared(s) => s,
        }
    }
}
/// A retained layout. Scrolling only paints the requested viewport.
pub struct Document {
    renderer: Renderer,
    source: Source,
    base: String,
    width: u16,
    lines: Lines,
    media: Vec<Diagram>,
    index: Option<Box<MediaIndex>>,
    rules: Vec<usize>,
    code: layout::CodeCache,
    parsed: Option<Box<Parsed>>,
}

impl Document {
    pub(crate) fn new(
        renderer: Renderer,
        source: Source,
        width: u16,
        base: String,
        parsed: Option<Box<Parsed>>,
    ) -> Self {
        let mut doc = Self {
            renderer,
            parsed,
            source,
            width,
            base,
            lines: vec![],
            media: vec![],
            index: None,
            rules: vec![],
            code: layout::CodeCache::default(),
        };
        doc.index_table();
        doc.layout();
        doc
    }

    pub fn format_name(&self) -> &'static str {
        self.parsed
            .as_ref()
            .map_or("Markdown", |p| p.adapter.name())
    }

    /// Source parsing errors also appear above the original text in the viewport.
    pub fn diagnostic(&self) -> Option<&str> {
        self.parsed
            .as_ref()?
            .data
            .content
            .as_ref()
            .err()
            .map(String::as_str)
    }

    pub fn links(&self, rows: std::ops::Range<usize>) -> &[crate::navigation::Link] {
        self.code.embed.links.in_rows(rows)
    }
    pub fn heading_row(&self, index: usize) -> Option<usize> {
        self.code.embed.headings.get(index).copied()
    }

    /// Resolve a fragment to the current row of its enclosing block after reflow.
    pub fn fragment(&self, name: &str) -> Option<usize> {
        let name = name.strip_prefix('#').unwrap_or(name);
        if name.is_empty() {
            return Some(0);
        }
        let name = percent_encoding::percent_decode_str(name)
            .decode_utf8()
            .ok()?;
        self.anchor_row(&name)
            .map(|row| row.min(self.height().saturating_sub(1)))
    }
    pub fn anchor_row(&self, name: &str) -> Option<usize> {
        self.code.embed.anchors.get(name).copied()
    }

    fn reparse(&mut self) {
        if let Some(p) = self.parsed.as_mut() {
            let source = self.source.trim_start_matches('\u{feff}');
            p.data = crate::format::Data::new(p.adapter.parse(source), source);
        }
        self.index_table();
        self.layout();
    }

    fn index_table(&mut self) {
        if let Some(p) = self.parsed.as_deref_mut() {
            let mode = p.table.as_ref().map(Table::mode).unwrap_or_default();
            p.table = match &p.data.content {
                Ok(Content::Sheet(data)) => Some(Table::new(
                    data.as_ref(),
                    p.data.columns.clone(),
                    self.width,
                    mode,
                )),
                _ => None,
            }
        }
    }

    fn layout(&mut self) {
        let text = self.source.trim_start_matches('\u{feff}');
        if let Some(table) = self.parsed.as_deref_mut().and_then(|p| p.table.as_mut()) {
            table.plan(self.width, table.mode());
        }
        self.code.reclaim(&mut self.lines);
        self.lines = layout::body(
            self.parsed.as_deref_mut(),
            text,
            self.width.max(1) as usize,
            &self.base,
            Some(&mut self.media),
            &self.renderer,
            &mut self.code,
        );
        let bom = self.source.len() - text.len();
        if bom > 0 {
            for b in &mut self.code.embed.blocks {
                b.bytes.start += bom;
                b.bytes.end += bom;
            }
        }
        if self.media.is_empty() {
            self.index = None;
        } else {
            self.index.get_or_insert_default().rebuild(&self.media);
        }
        self.rules.clear();
        self.rules.extend(layout::table_rules(&self.lines));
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
        match self.source {
            Source::Owned(s) => s,
            Source::Shared(s) => s.to_string(),
        }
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
    /// Logical record count including the header for virtual tables, visual lines otherwise.
    pub fn height(&self) -> usize {
        self.table().map_or(self.lines.len(), |t| {
            t.rows() + usize::from(!t.columns().is_empty())
        })
    }
    pub fn table(&self) -> Option<&Table> {
        self.parsed.as_ref()?.table.as_ref()
    }
    fn sheet(&self) -> Option<(&Table, &dyn Sheet, &str)> {
        let p = self.parsed.as_deref()?;
        let Ok(Content::Sheet(data)) = &p.data.content else {
            return None;
        };
        Some((
            p.table.as_ref()?,
            data.as_ref(),
            self.source.trim_start_matches('\u{feff}'),
        ))
    }
    pub fn set_table_mode(&mut self, mode: TableMode) {
        if let Some(table) = self.parsed.as_deref_mut().and_then(|p| p.table.as_mut()) {
            table.plan(self.width, mode);
        }
    }
    /// Unwrapped and unescaped source field. Data rows and columns are zero-based.
    pub fn table_cell(&self, row: usize, column: usize) -> Option<std::borrow::Cow<'_, str>> {
        let (_, data, source) = self.sheet()?;
        data.cells(source, row.checked_add(1)?, column..column.checked_add(1)?)
            .pop()
    }
    pub fn table_window(&self, position: TablePosition, height: usize) -> Option<TableWindow> {
        let (table, data, source) = self.sheet()?;
        Some(table.window(data, source, position, height))
    }
    /// Explicit full-height text export. For large tables prefer [Self::paint_at]
    /// or [Self::table_window], which only lay out the requested rectangle.
    pub fn lines(&self) -> &Lines {
        if let Some((table, data, source)) = self.sheet() {
            return table.full.get_or_init(|| {
                table
                    .window(data, source, TablePosition::default(), usize::MAX)
                    .lines
            });
        }
        &self.lines
    }
    /// Markdown code and HTML previews in source order. Graphics stay in media().
    pub fn embeds(&self) -> &[crate::Embed] {
        &self.code.embed.items
    }
    /// Source and rendered row ranges for [Renderer::with_block_map].
    pub fn blocks(&self) -> &[crate::RenderedBlock] {
        &self.code.embed.blocks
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
        if *self.source == source {
            return;
        }
        self.source = Source::Owned(source);
        self.reparse();
    }
    pub fn append(&mut self, text: &str) {
        self.append_batch([text]);
    }

    /// Coalesce all deltas available for one display frame. Markdown references
    /// can change earlier paragraphs, so parsing is performed once per batch.
    pub fn append_batch<'a>(&mut self, deltas: impl IntoIterator<Item = &'a str>) {
        let start = self.source.len();
        if let Source::Shared(s) = &self.source {
            self.source = Source::Owned(s.to_string());
        }
        if let Source::Owned(s) = &mut self.source {
            s.extend(deltas)
        }
        if start != self.source.len() {
            self.reparse();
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
            && renderer.record_blocks == self.renderer.record_blocks
            && renderer.key == self.renderer.key
            && renderer.backlinks == self.renderer.backlinks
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
        self.paint_at(
            frame,
            area,
            TablePosition {
                row: top,
                ..Default::default()
            },
            placements,
        );
    }

    /// Tables pin the header and row numbers. The returned viewport can locate
    /// a cursor without a second layout. Other documents use the row as a line offset.
    pub fn paint_at(
        &self,
        frame: &mut Frame,
        area: Rect,
        position: TablePosition,
        placements: &mut Vec<Placement>,
    ) -> Option<TableWindow> {
        let area = area.intersection(frame.area());
        if area.is_empty() {
            return None;
        }
        let window = self.table_window(position, area.height as usize);
        if let Some(view) = &window {
            frame.render_widget(view, area);
        } else if let Some(rows) = self.lines.get(position.row..) {
            for (i, line) in rows.iter().take(area.height as usize).enumerate() {
                frame.render_widget(line, Rect::new(area.x, area.y + i as u16, area.width, 1));
            }
        }
        let top = position.row;
        for d in self.visible(top..top.saturating_add(area.height as usize)) {
            d.paint(frame, area, -(top as isize), placements);
        }
        if self.renderer.mode == crate::Mode::Mono {
            crate::graphics::monochrome(frame.buffer_mut(), area);
        } else {
            self.renderer.plugins.apply(frame.buffer_mut(), area);
        }
        window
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
