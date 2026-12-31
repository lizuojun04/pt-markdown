//! Source units for standalone readers. Ranges address the original UTF-8
//! buffer, including any BOM, and never span an enclosing HTML container.
use crate::{Content, Embed, Format, Lines, Table, layout, navigation::Catalog};
use pt_document::Value;
use std::{collections::HashMap, ops::Range, sync::Arc};

pub struct Reading {
    pub ranges: Vec<Range<usize>>,
    pub anchors: Catalog,
    pub summaries: HashMap<usize, String>,
    pub preview: Embed,
    members: bool,
}

impl Reading {
    /// Markdown keeps its own index, except when it contains an entire web page.
    pub fn new(mut format: Format, text: Arc<str>) -> Option<Self> {
        let source = text.trim_start_matches('\u{feff}');
        let bom = text.len() - source.len();
        if format == Format::Markdown {
            if !pt_markdown::html_document(source) {
                return None;
            }
            format = Format::Html;
        }
        let preview = Embed::standalone(format, text.clone());
        let mut anchors = Catalog::default();
        let mut summaries = HashMap::new();
        let mut members = false;
        let mut ranges = match format {
            Format::Html => {
                let index = pt_html::index(&text);
                anchors = Catalog::from_html(&text, index.landmarks);
                summaries = index.summaries;
                index.blocks
            }
            Format::Svg | Format::Mermaid => vec![],
            _ => match &preview.data().content {
                Ok(Content::Sheet(data)) => (0..data.records())
                    .map(|i| {
                        let start = data.record_start(i).unwrap();
                        let end = data.record_start(i + 1).unwrap_or(source.len());
                        start..start + source[start..end].trim_end_matches(['\n', '\r']).len()
                    })
                    .collect(),
                Ok(Content::Tree(roots)) if roots.len() == 1 => {
                    let count = match &roots[0] {
                        Value::Array(a) => a.len(),
                        Value::Object(m) => m.len(),
                        _ => 0,
                    };
                    let ranges = match format {
                        Format::Json if count > 0 => json_members(source),
                        Format::Yaml if count > 0 => pt_data::yaml_members(source),
                        Format::Toml => toml_sections(source),
                        _ => vec![],
                    };
                    if format == Format::Toml {
                        ranges
                    } else if ranges.len() == count && count > 0 {
                        members = true;
                        ranges
                    } else {
                        vec![]
                    }
                }
                _ => vec![],
            },
        };
        if format != Format::Html && bom != 0 {
            for r in &mut ranges {
                r.start += bom;
                r.end += bom;
            }
        }
        if ranges.is_empty() {
            ranges.push(bom..bom + source.trim_end_matches(['\r', '\n']).len());
        }
        Some(Self {
            ranges,
            anchors,
            summaries,
            preview,
            members,
        })
    }
    pub fn format(&self) -> Format {
        self.preview.format().unwrap()
    }
    pub fn table(&self, width: u16, mode: crate::TableMode) -> Option<Table> {
        let data = self.preview.data();
        let Ok(Content::Sheet(sheet)) = &data.content else {
            return None;
        };
        Some(Table::new(
            sheet.as_ref(),
            data.columns.clone(),
            width,
            mode,
        ))
    }
    /// Paint just one logical record. Reuse a width plan across visible rows.
    pub fn record(&self, table: &Table, row: usize, column: usize) -> Lines {
        let Ok(Content::Sheet(sheet)) = &self.preview.data().content else {
            return vec![];
        };
        if sheet.records() == 0 {
            return vec![];
        }
        table.record(
            sheet.as_ref(),
            self.preview.source().trim_start_matches('\u{feff}'),
            row,
            column,
        )
    }
    /// Subtrees stay attached to the top-level entry a user copies or edits.
    pub fn tree(&self, i: usize, width: usize) -> Option<Lines> {
        let Ok(Content::Tree(roots)) = &self.preview.data().content else {
            return None;
        };
        if self.members {
            return Some(layout::data::member(
                &roots[0],
                i,
                i + 1 == self.ranges.len(),
                width,
            ));
        }
        if self.format() == Format::Toml && self.ranges.len() > 1 {
            let node = pt_data::toml(&self.preview.source()[self.ranges[i].clone()]).ok()?;
            return Some(layout::data::member(
                &node,
                0,
                i + 1 == self.ranges.len(),
                width,
            ));
        }
        Some(layout::data::tree(roots, width))
    }
}

fn json_members(s: &str) -> Vec<Range<usize>> {
    // The JSON parser has already validated the input, including escapes.
    let start = s.len() - s.trim_start().len() + 1;
    let mut last = start;
    let mut depth = 0usize;
    let mut string = false;
    let mut escape = false;
    let mut entries = vec![];
    for (i, c) in s.bytes().enumerate().skip(start) {
        if escape {
            escape = false;
            continue;
        }
        if c == b'"' {
            string = !string;
            continue;
        }
        if string {
            escape = c == b'\\';
            continue;
        }
        match c {
            b'{' | b'[' => depth += 1,
            b',' | b'}' | b']' if depth == 0 => {
                let raw = &s[last..i];
                entries.push(i - raw.trim_start().len()..last + raw.trim_end().len());
                last = i + 1;
            }
            b'}' | b']' => depth -= 1,
            _ => (),
        }
    }
    entries
}

fn toml_sections(s: &str) -> Vec<Range<usize>> {
    use toml_parser::{Source, lexer::TokenKind::*};
    let mut ranges = Vec::<Range<usize>>::new();
    let (mut depth, mut section, mut first) = (0usize, false, true);
    for token in Source::new(s).lex() {
        let span = token.span();
        match token.kind() {
            Newline if depth == 0 => {
                first = true;
                continue;
            }
            Comment | Whitespace | Eof => continue,
            _ => (),
        }
        if first && (!section || token.kind() == LeftSquareBracket) {
            section = token.kind() == LeftSquareBracket;
            ranges.push(span.start()..span.end());
        }
        first = false;
        if let Some(r) = ranges.last_mut() {
            r.end = span.end()
        }
        match token.kind() {
            LeftSquareBracket | LeftCurlyBracket => depth += 1,
            RightSquareBracket | RightCurlyBracket => depth -= 1,
            _ => (),
        }
    }
    ranges
}
