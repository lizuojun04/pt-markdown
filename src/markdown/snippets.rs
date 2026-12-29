use super::{Lines, clean, code, framed_block, theme, wrap};
use ratatui::prelude::*;
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, LazyLock},
};
use unicode_width::UnicodeWidthStr;

type Mark = (&'static str, Color);
static MARKS: LazyLock<HashMap<&str, Mark>> = LazyLock::new(|| {
    let mut marks = HashMap::new();
    for line in include_str!("../../assets/code-icons.txt").lines() {
        let mut fields = line.split_ascii_whitespace();
        let glyph = fields.next().unwrap();
        let rgb = u32::from_str_radix(fields.next().unwrap(), 16).unwrap();
        for alias in fields {
            marks.insert(alias, (glyph, Color::from_u32(rgb)));
        }
    }
    marks
});

pub(crate) fn code_block(src: &str, lang: &str, width: usize, renderer: &crate::Renderer) -> Lines {
    framed_code(code(&clean(src), lang), lang, width, renderer)
}

fn framed_code(body: Lines, lang: &str, width: usize, renderer: &crate::Renderer) -> Lines {
    let label = if lang.is_empty() { "text" } else { lang };
    let key = label.to_ascii_lowercase();
    let (title, color) = if let Some((glyph, color)) = renderer.plugins.code_icon(&key) {
        (format!("{glyph} {label}"), color)
    } else {
        let (glyph, color) = MARKS.get(key.as_str()).unwrap_or(&MARKS["text"]);
        (format!("{glyph} {label}"), *color)
    };
    let content = body.iter().map(Line::width).max().unwrap_or(0);
    let natural = (content + 4).max(title.width() + 6);
    framed_block(body, &title, "", width.min(natural), theme::OVERLAY1, color)
}

pub struct Snippet {
    pub lines: Range<usize>,
    pub source: Arc<str>,
}

/// Cache only the highlighter output of the current revision. Wrapping,
/// palettes and fence icons may change independently on the next layout.
#[derive(Default)]
pub(crate) struct CodeCache {
    pub snippets: Vec<Snippet>,
    highlighted: Vec<(Arc<str>, String, Lines)>,
}
impl CodeCache {
    pub fn finish(&mut self) {
        self.highlighted.truncate(self.snippets.len());
    }

    fn body(&mut self, source: String, lang: &str) -> (Arc<str>, Lines) {
        let i = self.snippets.len();
        if let Some((raw, syntax, rows)) = self.highlighted.get(i)
            && lang == syntax
            && raw.as_ref() == source
        {
            return (raw.clone(), rows.clone());
        }
        let raw: Arc<str> = source.into();
        let rows = code(&clean(&raw), lang);
        let entry = (raw.clone(), lang.to_owned(), rows.clone());
        if i == self.highlighted.len() {
            self.highlighted.push(entry);
        } else {
            self.highlighted[i] = entry;
        }
        (raw, rows)
    }
}

// Mark the actual frame, not its border characters. Lists can insert blank
// rows and diagrams can change height before the final coordinates are known.
pub(super) fn frame(
    source: String,
    lang: &str,
    width: usize,
    cache: &mut CodeCache,
    renderer: &crate::Renderer,
) -> Lines {
    let (source, body) = cache.body(source, lang);
    let mut lines = framed_code(body, lang, width, renderer);
    if width < 7 {
        lines = lines
            .into_iter()
            .flat_map(|line| wrap(line, width))
            .collect();
    }
    if let Some(first) = lines.first_mut() {
        first.style.add_modifier.insert(Modifier::HIDDEN);
        cache.snippets.push(Snippet {
            lines: 0..lines.len(),
            source,
        });
    }
    lines
}

pub(super) fn locate(lines: &mut Lines, snippets: &mut [Snippet]) {
    let mut pending = snippets.iter_mut();
    for (index, line) in lines.iter_mut().enumerate() {
        if line.style.add_modifier.contains(Modifier::HIDDEN) {
            line.style.add_modifier.remove(Modifier::HIDDEN);
            let snippet = pending.next().unwrap();
            snippet.lines.start = index;
            snippet.lines.end += index;
        }
    }
}
