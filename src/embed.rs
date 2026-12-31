//! Embedded documents have a shared, width-independent parse and independent viewports.
use crate::{
    Document, Format, Lines, Renderer, Table, TablePosition,
    format::{Data, Parsed},
    layout, theme,
};
use pt_document::{Adapter, Content};
use ratatui::prelude::*;
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Source,
    Table,
    Html,
}

#[derive(Clone)]
pub struct Embed {
    pub lines: Range<usize>,
    inner: Arc<Body>,
}

enum Input {
    Text(Arc<str>),
    Fence {
        document: Arc<str>,
        span: Range<usize>,
        text: OnceLock<Arc<str>>,
    },
}
impl Input {
    fn text(&self) -> &Arc<str> {
        match self {
            Self::Text(s) => s,
            Self::Fence {
                document,
                span,
                text,
            } => text.get_or_init(|| pt_markdown::code_text(&document[span.clone()]).into()),
        }
    }
}

struct Body {
    source: Input,
    language: String,
    format: Option<Format>,
    display: Presentation,
    data: OnceLock<Arc<Data>>,
}

impl PartialEq for Embed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
            || (self.language() == other.language()
                && self.presentation() == other.presentation()
                && self.format() == other.format()
                && self.source() == other.source())
    }
}
impl Eq for Embed {}

impl Embed {
    fn new(
        source: Input,
        lang: &str,
        format: Option<Format>,
        display: Presentation,
        lines: Range<usize>,
    ) -> Self {
        Self {
            lines,
            inner: Arc::new(Body {
                source,
                language: lang.into(),
                format,
                display,
                data: OnceLock::new(),
            }),
        }
    }

    /// Index a complete, unregistered top-level fence in a Markdown block
    /// range. The payload remains a slice until the caller opens or copies it.
    pub fn fence(document: Arc<str>, span: Range<usize>) -> Option<Self> {
        let raw = document.get(span.clone())?;
        if !crate::visual::closed(raw) {
            return None;
        }
        let language = raw
            .trim_start()
            .lines()
            .next()?
            .trim_start_matches(['~', '`'])
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        let format = Format::from_fence(&language);
        let display = if matches!(format, Some(Format::Csv | Format::Tsv)) {
            Presentation::Table
        } else {
            Presentation::Source
        };
        Some(Self::new(
            Input::Fence {
                document,
                span,
                text: OnceLock::new(),
            },
            &language,
            format,
            display,
            0..1,
        ))
    }

    pub fn standalone(format: Format, source: Arc<str>) -> Self {
        Self::new(
            Input::Text(source),
            &format.name().to_lowercase(),
            Some(format),
            Presentation::Source,
            0..1,
        )
    }

    pub fn source(&self) -> &str {
        self.inner.source.text()
    }
    pub fn shared_source(&self) -> Arc<str> {
        self.inner.source.text().clone()
    }
    pub fn language(&self) -> &str {
        &self.inner.language
    }
    pub fn format(&self) -> Option<Format> {
        self.inner.format
    }
    pub fn presentation(&self) -> Presentation {
        self.inner.display
    }
    pub fn parsed(&self) -> bool {
        self.inner.data.get().is_some()
    }
    pub(crate) fn data(&self) -> &Arc<Data> {
        self.inner.data.get_or_init(|| {
            let fmt = self.format().unwrap();
            let src = self.source().trim_start_matches('\u{feff}');
            Data::new(fmt.parse(src), src)
        })
    }

    /// Open a rich preview without reading files or downloading nested images.
    /// Plain code has only the highlighted source view.
    pub fn open(
        &self,
        renderer: &Renderer,
        width: u16,
        base: impl Into<String>,
    ) -> Option<Document> {
        let format = self.format()?;
        let parsed = Parsed::from_data(format, self.data().clone());
        Some(Document::new(
            renderer.clone(),
            crate::document::Source::Shared(self.shared_source()),
            width,
            base.into(),
            Some(Box::new(parsed)),
        ))
    }

    pub fn source_lines(&self) -> Lines {
        layout::code(&layout::clean(self.source()), self.language())
    }

    pub(crate) fn compact(&self, width: usize) -> Lines {
        let data = self.data();
        let Ok(Content::Sheet(sheet)) = &data.content else {
            return self.source_lines();
        };
        let plan = Table::new(
            sheet.as_ref(),
            data.columns.clone(),
            width.min(u16::MAX as usize) as u16,
            Default::default(),
        );
        let mut view = plan.window(
            sheet.as_ref(),
            self.source().trim_start_matches('\u{feff}'),
            TablePosition::default(),
            16,
        );
        if view.rows.end < plan.rows() || view.columns.end < plan.columns().len() || view.more_lines
        {
            let label = format!(
                "{}/{} rows · {}/{} cols",
                view.rows.end,
                plan.rows(),
                view.columns.end,
                plan.columns().len()
            );
            view.lines
                .push(Line::from(crate::clip(label, width as u16)).fg(theme::SUBTEXT0));
        }
        view.lines
    }
}

#[derive(Default)]
pub(crate) struct Cache {
    pub items: Vec<Embed>,
    cursor: usize,
    pub marks: Vec<(Mark, usize)>,
    pub anchors: std::collections::HashMap<String, usize>,
    pub headings: Vec<usize>,
    pub blocks: Vec<crate::RenderedBlock>,
    pub links: crate::navigation::Links,
}
pub(crate) enum Mark {
    Start(usize),
    End(usize),
    Anchor(String),
    Heading(Option<String>, String),
    Block(Range<usize>),
}

impl Cache {
    pub fn begin(&mut self) {
        self.cursor = 0;
        self.marks.clear();
        self.anchors.clear();
        self.headings.clear();
        self.blocks.clear();
    }
    pub fn push(
        &mut self,
        row: usize,
        source: Arc<str>,
        lang: &str,
        format: Option<Format>,
        display: Presentation,
    ) -> usize {
        let index = self.cursor;
        self.cursor += 1;
        if let Some(item) = self.items.get(index)
            && item.language() == lang
            && item.format() == format
            && item.presentation() == display
            && item.source() == source.as_ref()
        {
            self.items[index].lines = row..row;
        } else {
            let item = Embed::new(Input::Text(source), lang, format, display, row..row);
            if index == self.items.len() {
                self.items.push(item)
            } else {
                self.items[index] = item
            }
        }
        self.marks.push((Mark::Start(index), row));
        index
    }
    pub fn end(&mut self, id: usize, row: usize) {
        self.marks.push((Mark::End(id), row))
    }
    pub fn anchor(&mut self, id: &str, row: usize) {
        self.marks.push((Mark::Anchor(id.into()), row))
    }
    pub fn shift(&mut self, from: usize, offset: usize) {
        for (_, r) in &mut self.marks[from..] {
            *r += offset;
        }
    }
    pub fn finish(&mut self, height: usize) {
        self.items.truncate(self.cursor);
        let mut slugs = crate::navigation::Slugs::default();
        for (mark, row) in self.marks.drain(..) {
            let row = row.min(height);
            match mark {
                Mark::Block(bytes) => self.blocks.push(crate::RenderedBlock {
                    bytes,
                    lines: row..row,
                }),
                Mark::Start(i) => self.items[i].lines.start = row,
                Mark::End(i) => self.items[i].lines.end = row,
                Mark::Heading(id, title) => {
                    self.headings.push(row);
                    self.anchors
                        .entry(id.unwrap_or_else(|| slugs.next(&title)))
                        .or_insert(row);
                }
                Mark::Anchor(id) => {
                    self.anchors.entry(id).or_insert(row);
                }
            }
        }
    }
}
