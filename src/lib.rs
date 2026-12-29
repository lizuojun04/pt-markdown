//! Terminal Markdown for Ratatui. The application owns I/O, input and scheduling.
//! [Renderer] creates [Document] layouts. Move [Request]s to workers, then
//! apply their [Update]s together on the rendering thread.
//!
//! ```
//! use pt_markdown::{Kind, Mode, Renderer, Status};
//! let renderer = Renderer::new(Mode::Blocks);
//! let mut page = renderer.render("# Notes\n\n", 60, "/workspace");
//! page.append_batch(["At ", "$x=2$", " we stop."]);
//! let jobs: Vec<_> = page.pending(0..24).collect();
//! assert_eq!(jobs[0].kind(), Kind::Inline);
//! let position = page.anchor(2);
//! page.apply(jobs.iter().map(|job| job.render(&[])));
//! assert_eq!(page.media()[0].status(), Status::Ready);
//! let top = page.locate(position);
//! assert!(top < page.height());
//! ```
//!
//! [Document::paint] targets a Ratatui rectangle. Synchronize all image
//! placements on a terminal together with [graphics::Graphics::sync].
//! See the preview example for a complete event loop.
#![forbid(unsafe_code)]

pub mod clipboard;
mod document;
pub mod graphics;
pub mod markdown;
pub mod plugins;
pub mod preview;
pub mod theme;
mod visual;

pub use document::{Anchor, Document};
pub use graphics::{CellSize, Mode, Placement};
pub use markdown::{Lines, Snippet};
pub use plugins::Plugins;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
pub use visual::{Diagram, Kind, MediaId, Motion, Request, Status, Update, motion};

/// Cheap cloneable, independent configuration. No environment probes on layout.
#[derive(Clone)]
pub struct Renderer {
    mode: Mode,
    cell: CellSize,
    plugins: Arc<Plugins>,
    key: Arc<str>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new(Mode::Blocks)
    }
}

impl Renderer {
    /// Defaults to 8 × 16 pixel cells and the Terminal theme.
    pub fn new(mode: Mode) -> Self {
        static BUILTINS: std::sync::LazyLock<Arc<Plugins>> =
            std::sync::LazyLock::new(|| Arc::new(Plugins::default()));
        Self {
            mode,
            cell: CellSize::default(),
            plugins: BUILTINS.clone(),
            key: "".into(),
        }
    }

    pub fn with_mode(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_cell_size(mut self, cell: CellSize) -> Self {
        self.cell = cell;
        self
    }

    pub fn with_plugins(mut self, plugins: Plugins) -> Self {
        self.plugins = Arc::new(plugins);
        self
    }

    /// Display-only label, such as "m" or "F1 m". No key handling is installed.
    pub fn with_preview_key(mut self, key: &str) -> Self {
        self.key = markdown::clean(key).replace('\n', " ").into();
        self
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn cell_size(&self) -> CellSize {
        self.cell
    }
    pub fn plugins(&self) -> &Plugins {
        &self.plugins
    }

    /// One-shot, text-only rendering for non-interactive menus and descriptions.
    /// Uses the same plugins but never creates image requests or placements.
    pub fn render_text(&self, source: &str, width: usize, base: &str) -> Lines {
        markdown::markdown_body(
            &markdown::clean_markdown(source),
            width.max(1),
            base,
            None,
            self,
            &mut markdown::CodeCache::default(),
        )
    }

    pub fn code_block(&self, source: &str, language: &str, width: usize) -> Lines {
        markdown::code_block(source, language, width.max(1), self)
    }

    /// Layout one standalone Markdown source, e.g. a message or a block.
    /// The base directory is used for display. No path or URL is opened.
    pub fn render(
        &self,
        source: impl Into<String>,
        width: u16,
        base: impl Into<String>,
    ) -> Document {
        Document::new(self.clone(), source.into(), width, base.into())
    }
}

fn clip(text: String, width: u16) -> String {
    let w = usize::from(width);
    if text.width() <= w {
        return text;
    }
    if w == 0 {
        return String::new();
    }
    let mut left = w - 1;
    let fit = |g: &&str| {
        if let Some(n) = left.checked_sub(g.width()) {
            left = n;
            true
        } else {
            false
        }
    };
    format!(
        "{}…",
        text.graphemes(true).take_while(fit).collect::<String>()
    )
}
