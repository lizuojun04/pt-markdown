use super::{Lines, gap, theme, wrap, wrap_indented};
use pt_document::Value;
use ratatui::prelude::*;
use unicode_width::UnicodeWidthStr;

pub(crate) fn tree(values: &[Value], width: usize) -> Lines {
    let mut view = Tree {
        out: vec![],
        width,
        prefix: String::new(),
    };
    for (i, value) in values.iter().enumerate() {
        if values.len() > 1 {
            gap(&mut view.out);
            view.out.extend(wrap(
                Line::from(format!("Document {}", i + 1).fg(theme::H2).bold()),
                width,
            ));
        }
        view.node(value, None, None);
    }
    view.out
}

pub(crate) fn member(value: &Value, i: usize, last: bool, width: usize) -> Lines {
    let mut view = Tree {
        out: vec![],
        width,
        prefix: String::new(),
    };
    match value {
        Value::Array(a) => view.node(
            &a[i],
            Some(format!("[{i}]").fg(theme::SUBTEXT0)),
            Some(last),
        ),
        Value::Object(map) => view.entry(map, i, last),
        _ => unreachable!(),
    }
    view.out
}

struct Tree {
    out: Lines,
    width: usize,
    prefix: String,
}

impl Tree {
    fn entry(&mut self, map: &[(String, Value)], i: usize, last: bool) {
        let (key, child) = &map[i];
        let label = if key.is_empty() || key.chars().any(char::is_control) {
            serde_json::to_string(key).unwrap()
        } else {
            key.clone()
        };
        self.node(child, Some(label.fg(theme::H2)), Some(last));
    }
    fn node(&mut self, mut v: &Value, key: Option<Span<'static>>, last: Option<bool>) {
        let mut row = Line::default();
        let depth = self.prefix.len();
        if let Some(last) = last {
            row.push_span(
                format!("{}{}", self.prefix, if last { "└─ " } else { "├─ " })
                    .fg(theme::TABLE_RULE),
            );
            self.prefix.push_str(if last { "   " } else { "│  " });
        }
        if let Some(key) = key {
            row.push_span(key);
            row.push_span("  ");
        }
        while let Value::Anchor(id, inner) = v {
            row.push_span(format!("&{id} ").fg(theme::H4));
            v = inner;
        }
        let scalar = match v {
            Value::Object(map) => format!("{{ {} }}", map.len()).fg(theme::SUBTEXT0),
            Value::Array(items) => format!("[ {} ]", items.len()).fg(theme::SUBTEXT0),
            Value::Text(s) => serde_json::to_string(s).unwrap().fg(theme::MINT),
            Value::Number(n) => n.to_owned().fg(theme::PEACH),
            Value::Date(d) => d.to_owned().fg(theme::TEAL),
            Value::Bool(b) => b.to_string().fg(theme::H4),
            Value::Null => "null".fg(theme::SUBTEXT0).italic(),
            Value::Alias(id) => format!("*{id}").fg(theme::H4),
            Value::Anchor(..) => unreachable!(),
        };
        row.push_span(scalar);
        let indent = self.prefix.width().min(self.width / 2);
        self.out.extend(wrap_indented(row, self.width, indent));
        match v {
            Value::Object(map) => {
                for i in 0..map.len() {
                    self.entry(map, i, i + 1 == map.len())
                }
            }
            Value::Array(items) => {
                for (i, child) in items.iter().enumerate() {
                    self.node(
                        child,
                        Some(format!("[{i}]").fg(theme::SUBTEXT0)),
                        Some(i + 1 == items.len()),
                    );
                }
            }
            _ => {}
        }
        self.prefix.truncate(depth);
    }
}

// Syntect's default set lacks TOML. Lex incomplete input without building a tree.
pub(super) fn toml_code(source: &str) -> Lines {
    use toml_parser::{Source, lexer::TokenKind::*};
    let mut rows = Vec::new();
    let mut row = Line::default();
    let mut value = false;
    let mut start = 0;
    for token in Source::new(source).lex() {
        let end = token.span().end();
        let color = match token.kind() {
            Comment => theme::SUBTEXT0,
            LiteralString | BasicString | MlLiteralString | MlBasicString => theme::MINT,
            Equals => {
                value = true;
                theme::TEAL
            }
            Newline => {
                value = false;
                Color::Reset
            }
            Atom if value => theme::PEACH,
            Atom => theme::H2,
            _ => Color::Reset,
        };
        for part in source[start..end].split_inclusive('\n') {
            let s = part.trim_end_matches('\n');
            if !s.is_empty() {
                row.push_span(s.to_owned().fg(color))
            }
            if part.ends_with('\n') {
                rows.push(std::mem::take(&mut row))
            }
        }
        start = end;
    }
    if !row.spans.is_empty() {
        rows.push(row)
    }
    rows
}
