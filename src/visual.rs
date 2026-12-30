mod math;
mod mermaid;
mod picture;
pub(crate) use picture::decoded;
mod player;
pub use player::{Motion, motion};
mod resource;
use crate::{CellSize, Renderer};
pub use resource::{MediaId, Request, Status, Update};
use std::collections::HashMap;
mod size;
mod svg;
mod table;
mod unicode;
use size::Size;

use crate::{
    graphics::{Crop, Mode, Texture},
    layout::{self, Lines},
    theme,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use ratatui::prelude::*;
use std::sync::Arc;
use unicode_width::UnicodeWidthStr;

// Only virtual spans are hidden. They reserve cells until wrapping and table
// layout have established their final coordinates.
pub fn placeholder(span: &Span) -> bool {
    span.style.add_modifier.contains(Modifier::HIDDEN)
}
#[derive(Copy, Clone, Eq, Hash, PartialEq, Debug)]
pub enum Kind {
    Mermaid,
    Table,
    Picture,
    Svg,
    Inline,
    Display,
}
enum Output {
    Png(Vec<u8>, u32, u32),
    Text(Lines),
    Source,
}
impl Kind {
    pub(crate) fn is_picture(self) -> bool {
        matches!(self, Self::Svg | Self::Picture)
    }
    fn render(
        self,
        src: &str,
        graphics: bool,
        table: bool,
        metrics: CellSize,
        measured: &dyn Fn(u32, u32),
    ) -> Output {
        match self {
            Self::Picture => unreachable!(),
            Self::Svg => {
                picture::render(src.as_bytes(), graphics, measured).unwrap_or(Output::Source)
            }
            Self::Mermaid => mermaid::render(src, graphics, measured),
            Self::Table => Output::Text(layout::tsv(src, usize::MAX)),
            _ => math::render(
                src,
                self == Self::Display,
                graphics,
                table,
                metrics,
                measured,
            ),
        }
    }
}

pub fn closed(raw: &str) -> bool {
    // pulldown-cmark synthesizes End(CodeBlock) even for an incomplete stream.
    let Some((first, last)) = raw.trim_end().rsplit_once('\n') else {
        return false;
    };
    let fence = first
        .trim_start()
        .bytes()
        .take_while(|c| matches!(c, b'`' | b'~'))
        .count();
    let last = last.trim_start_matches([' ', '>', '\t']);
    fence >= 3 && last.len() >= fence && last.bytes().all(|b| b == first.trim_start().as_bytes()[0])
}

#[derive(Clone)]
enum Art {
    Image(Texture, u32, u32),
    Text(Arc<Lines>),
    Failed(&'static str),
    Source,
}
/// One media occurrence. Duplicate sources can share a request, never a position.
#[derive(Clone)]
pub struct Diagram {
    id: MediaId,
    mode: Mode,
    pub(crate) metrics: CellSize,
    kind: Kind,
    block_source: Option<Arc<str>>,
    src: Arc<str>,
    art: Option<Art>,
    size: Option<Size>,
    duration: u64,
    fingerprint: Option<u64>,

    cell: Option<table::Cell>,
    top: usize,
    left: usize,
    width: usize,
    height: usize,
}
impl Diagram {
    fn new(src: Arc<str>, kind: Kind, renderer: &Renderer) -> Self {
        Self {
            id: MediaId::new(),
            mode: renderer.mode,
            metrics: renderer.cell,
            kind,
            block_source: None,
            src,
            art: None,
            size: kind.is_picture().then(|| Size::estimate(renderer.mode)),
            duration: 0,
            fingerprint: None,

            cell: None,
            top: 0,
            left: 0,
            width: 0,
            height: 0,
        }
    }

    /// Painted columns relative to the document, without frame borders.
    pub fn columns_in_row(&self) -> std::ops::Range<usize> {
        self.left..self.left + self.width
    }

    /// Includes visible failure labels so previews can still address them.
    pub fn lines_in_row(&self) -> Option<std::ops::Range<usize>> {
        (self.height > 0).then_some(self.top..self.top + self.height)
    }

    pub fn snippet(&self) -> Option<layout::Snippet> {
        let source = self.block_source.as_ref()?;
        (self.height > 0).then(|| layout::Snippet {
            lines: self.top..self.top + self.height,
            source: source.clone(),
        })
    }

    pub fn source(&self) -> &str {
        self.block_source.as_deref().unwrap_or(&self.src)
    }

    fn lines(&mut self, width: usize, renderer: &Renderer, interactive: bool) -> Lines {
        if let Some(Art::Failed(message)) = &self.art {
            return layout::wrap(Line::from((*message).fg(theme::CORAL)), width);
        }
        if self.kind == Kind::Table {
            return layout::tsv(&self.src, width);
        }
        if self.kind == Kind::Display {
            return self.formula_text(width, renderer);
        }
        let available = width.saturating_sub(4);
        let picture = self.kind.is_picture();
        let (name, title) = if self.kind == Kind::Svg {
            (" svg", theme::IMAGE_TITLE)
        } else if picture {
            let name = match player::motion(&self.src) {
                Some(player::Motion::Gif) => " GIF",
                Some(player::Motion::Video) => " video",
                None => " image",
            };
            (name, theme::IMAGE_TITLE)
        } else {
            ("mermaid", theme::AQUA)
        };
        let mut hint = String::new();
        if self.kind == Kind::Picture && player::motion(&self.src) == Some(player::Motion::Video) {
            let stamp = if self.duration > 0 {
                player::time(self.duration)
            } else {
                "--:--".into()
            };
            if width >= name.width() + stamp.len() + 9 {
                hint = format!(" · {stamp}");
            }
        }
        let key = &renderer.key;
        if interactive
            && !key.is_empty()
            && width >= 30
            && name.width() + hint.width() + key.width() + 17 <= width
        {
            hint.push_str(&format!(" · {key} preview"));
        }
        let (lines, cols) = if width >= 7
            && let Some((w, h)) = self.pixels()
        {
            let (cols, rows) = if picture {
                let cols = available.min(size::picture_cols(w, h, self.metrics));
                (cols, size::picture_rows(cols, w, h, self.metrics))
            } else {
                let (cw, ch) = self.metrics.pixels();
                let cols = available.min(w.div_ceil(24) as usize);
                (
                    cols,
                    (cols as f32 * cw * h as f32 / (w as f32 * ch))
                        .ceil()
                        .max(1.) as usize,
                )
            };
            (self.reserved(cols, rows), cols)
        } else if let Some((cols, rows)) = self.character_size(available.max(1)) {
            (self.character_picture(cols, rows), cols)
        } else {
            match &self.art {
                Some(Art::Text(lines)) => {
                    let cols = lines.iter().map(Line::width).max().unwrap_or(0);
                    if cols > available {
                        if !picture && (!interactive || width < 30) {
                            return layout::code_block(self.source(), "mermaid", width, renderer);
                        }
                        // Clip each row at the same column; wrapping would break the edges.
                        let rows = lines
                            .iter()
                            .cloned()
                            .map(|line| {
                                if line.width() <= available {
                                    return line;
                                }
                                let mut first =
                                    layout::wrap(line, available.saturating_sub(1).max(1))
                                        .remove(0);
                                first.push_span("…".fg(theme::AQUA));
                                first
                            })
                            .collect();
                        return layout::framed_block(
                            rows,
                            name,
                            &if key.is_empty() {
                                String::new()
                            } else {
                                format!(" · {key} pan")
                            },
                            width,
                            theme::OVERLAY1,
                            title,
                        );
                    }
                    (lines.as_ref().clone(), cols)
                }
                None if picture => return vec![Line::from("…".fg(theme::SUBTEXT0))],
                _ if picture => return vec![Line::from("[Image]".fg(theme::PICTURE))],
                _ => return layout::code_block(self.source(), "mermaid", width, renderer),
            }
        };
        if width < 7 {
            return lines;
        }
        let frame = (cols + 4).max(name.width() + hint.width() + 6).min(width);
        self.left += (frame - cols) / 2;
        self.width = cols;
        layout::framed_block(lines, name, &hint, frame, theme::OVERLAY1, title)
    }
}

pub struct Layout<'a> {
    cache: Option<&'a mut Vec<Diagram>>,
    pub(crate) width: usize,
    pub(crate) renderer: &'a Renderer,
    old: HashMap<(Kind, bool, Arc<str>), Reuse>,
    items: Vec<Diagram>,
}
enum Reuse {
    Previous(usize),
    Current(usize),
}
impl<'a> Layout<'a> {
    pub fn new(cache: Option<&'a mut Vec<Diagram>>, renderer: &'a Renderer, width: usize) -> Self {
        let mut old = HashMap::new();
        if let Some(prev) = cache.as_deref() {
            for (index, d) in prev.iter().enumerate() {
                let key = (
                    d.kind,
                    d.cell.is_some() && d.kind != Kind::Picture,
                    d.src.clone(),
                );
                old.insert(key, Reuse::Previous(index));
            }
        }
        let capacity = old.len();
        Self {
            cache,
            renderer,
            width,
            old,
            items: Vec::with_capacity(capacity),
        }
    }
    pub fn interactive(&self) -> bool {
        self.cache.is_some()
    }
    pub fn add(&mut self, src: String, kind: Kind) -> Span<'static> {
        self.insert(src, kind, false)
    }
    pub fn add_fence(
        &mut self,
        source: String,
        output: Option<String>,
        kind: Kind,
    ) -> Span<'static> {
        let (body, original) = match output {
            Some(body) => (body, Some(Arc::from(source))),
            None => (source, None),
        };
        let mark = self.add(body, kind);
        let item = self.items.last_mut().unwrap();
        item.block_source = Some(original.unwrap_or_else(|| item.src.clone()));
        mark
    }
    fn insert(&mut self, src: String, kind: Kind, table: bool) -> Span<'static> {
        let src: Arc<str> = src.into();
        let key = (kind, table && kind != Kind::Picture, src.clone());
        let mut d = match self.old.insert(key, Reuse::Current(self.items.len())) {
            Some(Reuse::Previous(index)) => self.cache.as_ref().unwrap()[index].clone(),
            Some(Reuse::Current(index)) => self.items[index].clone(),
            None => Diagram::new(src, kind, self.renderer),
        };
        // Reuse thumbnail fits by occurrence. A copy in prose may share the
        // original with a table cell but has no fitted thumbnail of its own.
        d.cell = if table {
            self.cache
                .as_deref()
                .and_then(|old| old.get(self.items.len()))
                .filter(|previous| previous.id == d.id)
                .and_then(|previous| previous.cell.clone())
        } else {
            None
        };
        if self.cache.is_none() && kind != Kind::Table {
            d.art = Some(
                match kind.render(&d.src, false, table, self.renderer.cell, &|_, _| {}) {
                    Output::Text(lines) => Art::Text(lines.into()),
                    _ => Art::Source,
                },
            );
        }
        d.width = 0;
        d.height = 0;
        d.block_source = None;
        let index = self.items.len();
        let mark = if table {
            d.cell.get_or_insert_default();
            Span::raw(format!(
                "{index:<cols$}",
                cols = d.cell_cols().min(self.width)
            ))
            .hidden()
        } else {
            match (&kind, &d.art) {
                (Kind::Inline, Some(Art::Source)) => d.src.to_string().fg(theme::TEAL),
                (Kind::Inline, _) => Span::raw(format!(
                    "{index:<cols$}",
                    cols = d.inline_cols().min(self.width)
                ))
                .hidden(),
                _ => Span::raw(index.to_string()).hidden(),
            }
        };
        self.items.push(d);
        mark
    }
    pub fn finish(
        mut self,
        lines: Lines,
        width: usize,
        targets: &mut [(crate::embed::Mark, usize)],
    ) -> Lines {
        if self.items.is_empty() {
            if let Some(cache) = self.cache {
                cache.clear();
            }
            return lines;
        }
        let mut out = Lines::with_capacity(lines.len());
        let count = lines.len();
        let mut targets = targets.iter_mut().peekable();
        let mut lines = lines.into_iter();
        while let Some(mut line) = lines.next() {
            let row = count - lines.len() - 1;
            while let Some((_, target)) = targets.next_if(|(_, r)| *r <= row) {
                *target = out.len();
            }
            let mut x = 0;
            let mut block = None;
            let mut cells = vec![];
            for (k, span) in line.spans.iter_mut().enumerate() {
                if placeholder(span) {
                    let id = span.content.trim().parse::<usize>().unwrap();
                    let d = &mut self.items[id];
                    d.top = out.len();
                    d.left = x;
                    if let Some(cell) = &mut d.cell {
                        cells.push((k, std::mem::take(&mut cell.head.spans)));
                        x += span.width();
                        continue;
                    }
                    if d.kind != Kind::Inline {
                        block = Some(id);
                        break;
                    }
                    d.height = 1;
                    *span = d.inline_span(span.width());
                }
                x += span.width();
            }
            for (k, spans) in cells.into_iter().rev() {
                line.spans.splice(k..=k, spans);
            }
            if let Some(id) = block {
                line.spans.pop();
                let available = width.saturating_sub(x).max(1);
                let body =
                    math::frame(&mut self.items, id, &line, &mut lines, available, out.len())
                        .unwrap_or_else(|| {
                            let d = &mut self.items[id];
                            let body = d.lines(available, self.renderer, self.cache.is_some());
                            d.height = body.len();
                            body
                        });
                for mut row in body {
                    row.spans.splice(0..0, line.spans.clone());
                    out.push(row);
                }
            } else {
                out.push(line);
            }
        }
        for (_, target) in targets {
            *target = out.len();
        }
        if let Some(items) = self.cache {
            *items = self.items;
        }
        out
    }
}

impl Diagram {
    pub fn paint(
        &self,
        f: &mut Frame,
        rect: Rect,
        top: isize,
        placements: &mut Vec<crate::graphics::Placement>,
    ) {
        let d = self;
        let y = top + d.top as isize;
        let Some(Art::Image(texture, w, h)) = &d.art else {
            return;
        };
        if d.width == 0 || d.left + d.width > usize::from(rect.width) {
            return;
        }
        let (texture, w, h) = d
            .cell
            .as_ref()
            .and_then(|c| c.fitted.as_ref())
            .map_or((texture, w, h), |(t, w, h)| (t, w, h));
        let border = usize::from(
            d.cell.is_none() && matches!(d.kind, Kind::Picture | Kind::Svg | Kind::Mermaid),
        );
        let height = d.height.saturating_sub(2 * border);
        let y = y + border as isize;
        let skip = (-y).max(0) as usize;
        let visible = height
            .saturating_sub(skip)
            .min((rect.height as usize).saturating_sub(y.max(0) as usize));
        if visible == 0 {
            return;
        }
        let area = Rect::new(
            rect.x + d.left as u16,
            rect.y + y.max(0) as u16,
            d.width as u16,
            visible as u16,
        );
        let crop = (height != visible).then(|| {
            let sy = skip * (*h as usize) / height;
            Crop {
                x: 0,
                y: sy as u32,
                width: *w,
                height: (((skip + visible) * (*h as usize) / height - sy).max(1)) as u32,
                actual: false,
            }
        });
        texture.place(f, area, crop, placements);
    }
}
