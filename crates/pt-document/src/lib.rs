//! Common document structure shared by parsers and terminal layout.
#![forbid(unsafe_code)]
pub use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Tag, TagEnd};

/// A balanced run of layout events. Fragment names address the start of the run.
#[derive(Default, Debug)]
pub struct Section {
    pub anchors: Vec<String>,
    pub events: Vec<Event<'static>>,
}

/// An index into the unchanged, BOM-free adapter input. Row zero is the header.
/// A missing trailing field in a ragged record is distinct from an empty field.
pub trait Sheet: Send + Sync {
    fn records(&self) -> usize;
    fn columns(&self) -> usize;
    /// Start of a logical record, including its original quoting.
    fn record_start(&self, _record: usize) -> Option<usize> {
        None
    }
    fn cells<'a>(
        &'a self,
        source: &'a str,
        record: usize,
        columns: std::ops::Range<usize>,
    ) -> Vec<std::borrow::Cow<'a, str>>;
}

#[derive(Debug, PartialEq)]
pub enum Value {
    Object(Vec<(String, Value)>),
    Array(Vec<Value>),
    Text(String),
    Number(String),
    Bool(bool),
    Null,
    Date(String),
    Anchor(String, Box<Value>),
    Alias(String),
}

/// A parser can emit rich sections, a sheet or a tree without owning the terminal.
/// Markdown keeps its streaming path. Standalone graphics use the original source.
pub enum Content {
    Markdown,
    Sections(Vec<Section>),
    Sheet(Box<dyn Sheet>),
    Tree(Vec<Value>),
    Mermaid,
    Svg,
}

pub trait Adapter: Send + Sync {
    fn name(&self) -> &'static str;
    fn parse(&self, source: &str) -> Result<Content, String>;
}
