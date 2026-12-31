//! Standalone document adapters. Parsing is independent of the terminal width.
pub use pt_document::*;
use std::{path::Path, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Format {
    Markdown,
    Html,
    Csv,
    Tsv,
    Json,
    Yaml,
    Toml,
    Mermaid,
    Svg,
}

impl Format {
    pub fn from_fence(language: &str) -> Option<Self> {
        match language.to_ascii_lowercase().as_str() {
            "html" | "htm" => Some(Self::Html),
            "csv" => Some(Self::Csv),
            "tsv" => Some(Self::Tsv),
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            "toml" => Some(Self::Toml),
            _ => None,
        }
    }
    /// The caller decides how to handle unknown extensions.
    pub fn from_path(path: impl AsRef<Path>) -> Option<Self> {
        Some(
            match path
                .as_ref()
                .extension()?
                .to_str()?
                .to_ascii_lowercase()
                .as_str()
            {
                "md" | "markdown" | "mdown" | "mkd" => Self::Markdown,
                "html" | "htm" => Self::Html,
                "csv" => Self::Csv,
                "tsv" => Self::Tsv,
                "json" => Self::Json,
                "yaml" | "yml" => Self::Yaml,
                "toml" => Self::Toml,
                "mmd" | "mermaid" => Self::Mermaid,
                "svg" => Self::Svg,
                _ => return None,
            },
        )
    }
}

impl Adapter for Format {
    fn name(&self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Html => "HTML",
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Mermaid => "Mermaid",
            Self::Svg => "SVG",
        }
    }
    fn parse(&self, source: &str) -> Result<Content, String> {
        Ok(match self {
            Self::Markdown => Content::Markdown,
            Self::Html => Content::Sections(pt_html::parse(source)?),
            Self::Csv => Content::Sheet(pt_data::delimited(source, b',')?),
            Self::Tsv => Content::Sheet(pt_data::delimited(source, b'\t')?),
            Self::Json => Content::Tree(vec![pt_data::json(source)?]),
            Self::Yaml => Content::Tree(pt_data::yaml(source)?),
            Self::Toml => Content::Tree(vec![pt_data::toml(source)?]),
            Self::Mermaid => Content::Mermaid,
            Self::Svg => Content::Svg,
        })
    }
}
pub(crate) struct Data {
    pub content: Result<Content, String>,
    pub columns: Arc<[crate::sheet::Column]>,
}
impl Data {
    pub(crate) fn new(content: Result<Content, String>, source: &str) -> Arc<Self> {
        let columns = if let Ok(Content::Sheet(sheet)) = &content {
            crate::sheet::profile(sheet.as_ref(), source).into()
        } else {
            Arc::default()
        };
        Arc::new(Self { content, columns })
    }
}
pub(crate) struct Parsed {
    pub table: Option<crate::Table>,
    pub adapter: Box<dyn Adapter>,
    pub data: Arc<Data>,
}
impl Parsed {
    pub fn new(adapter: impl Adapter + 'static, source: &str) -> Self {
        let source = source.trim_start_matches('\u{feff}');
        let data = Data::new(adapter.parse(source), source);
        Self::from_data(adapter, data)
    }
    pub fn from_data(adapter: impl Adapter + 'static, data: Arc<Data>) -> Self {
        Self {
            table: None,
            adapter: Box::new(adapter),
            data,
        }
    }
}
