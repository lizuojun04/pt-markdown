//! Unrendered, top-level source spans for block readers and editors.
use crate::{html_document, options};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::ops::Range;

pub struct Heading {
    pub level: usize,
    pub title: String,
    pub id: Option<String>,
    pub offset: usize,
}

pub struct Note {
    pub end: usize,
    pub name: String,
    pub offset: usize,
    pub definition: bool,
}

#[derive(Default)]
pub struct Index {
    pub blocks: Vec<Range<usize>>,
    pub headings: Vec<Heading>,
    pub html: Vec<Range<usize>>,
    pub notes: Vec<Note>,
    pub references: Vec<Range<usize>>,
}

impl Index {
    pub fn new(input: &str) -> Self {
        let mut index = Self::default();
        for span in segments(input) {
            let src = &input[span.clone()];
            if html_document(src) {
                index.html.push(span.clone());
                index.blocks.push(span);
                continue;
            }
            let base = span.start;
            let parser = Parser::new_ext(src, options());
            for (_, def) in parser.reference_definitions().iter() {
                index
                    .references
                    .push(base + def.span.start..base + def.span.end);
            }
            let mut depth = 0usize;
            let mut head = None;
            for (event, r) in parser.into_offset_iter() {
                if depth == 0 {
                    index.blocks.push(base + r.start..base + r.end)
                }
                match event {
                    Event::Start(tag) => {
                        match tag {
                            Tag::Heading { level, id, .. } => {
                                head = Some(Heading {
                                    level: level as usize,
                                    title: String::new(),
                                    id: id.map(|s| s.into_string()),
                                    offset: base + r.start,
                                })
                            }
                            Tag::HtmlBlock => index.html.push(base + r.start..base + r.end),
                            Tag::FootnoteDefinition(name) => {
                                if let Some(end) = src[r.start..r.end].find("]:") {
                                    index.notes.push(Note {
                                        name: name.into_string(),
                                        offset: base + r.start,
                                        end: base + r.start + end + 1,
                                        definition: true,
                                    })
                                }
                            }
                            _ => (),
                        }
                        depth += 1;
                    }
                    Event::End(tag) => {
                        depth -= 1;
                        if matches!(tag, TagEnd::Heading(_))
                            && let Some(h) = head.take()
                        {
                            index.headings.push(h)
                        }
                    }
                    Event::Text(t) | Event::Code(t) | Event::InlineMath(t) => {
                        if let Some(h) = &mut head {
                            h.title.push_str(&t)
                        }
                    }
                    Event::FootnoteReference(name) => index.notes.push(Note {
                        name: name.into_string(),
                        offset: base + r.start,
                        end: base + r.end,
                        definition: false,
                    }),
                    Event::InlineHtml(t) if !t.starts_with("</") && !t.starts_with("<!") => {
                        index.html.push(base + r.start..base + r.end)
                    }
                    _ => (),
                }
            }
        }
        index
    }
}

// Keep complete pages intact when there is Markdown before or after them.
// Only a top-level HTML event can start a page, so examples in fences stay code.
pub fn segments(input: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut start = 0;
    if input.contains("</")
        && input
            .as_bytes()
            .windows(7)
            .any(|s| s.eq_ignore_ascii_case(b"</html>"))
        && !html_document(input)
    {
        let mut depth = 0usize;
        for (event, r) in Parser::new_ext(input, options()).into_offset_iter() {
            match event {
                Event::Start(tag) => {
                    depth += 1;
                    if depth == 1 && matches!(tag, Tag::HtmlBlock) && r.start >= start {
                        let tail = &input[r.start..];
                        if (tail
                            .get(..5)
                            .is_some_and(|s| s.eq_ignore_ascii_case("<html"))
                            || tail
                                .get(..14)
                                .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype html")))
                            && let Some(end) = tail
                                .as_bytes()
                                .windows(7)
                                .position(|s| s.eq_ignore_ascii_case(b"</html>"))
                        {
                            let end = r.start + end + 7;
                            if end < input.len() && !input[end..].starts_with(char::is_whitespace) {
                                continue;
                            }
                            if start < r.start {
                                spans.push(start..r.start)
                            }
                            spans.push(r.start..end);
                            start = end;
                        }
                    }
                }
                Event::End(_) => depth -= 1,
                _ => (),
            }
        }
    }
    if start < input.len() || spans.is_empty() {
        spans.push(start..input.len())
    }
    spans
}

/// Decode the payload of one indexed code block using the same indentation
/// and newline rules as the inline renderer.
pub fn code_text(raw: &str) -> String {
    let mut text = String::new();
    for event in Parser::new_ext(raw, options()) {
        if let Event::Text(t) = event {
            text.push_str(&t)
        }
    }
    text
}
