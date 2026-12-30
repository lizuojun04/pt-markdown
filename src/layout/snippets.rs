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
    frame_body(body, lang, width, renderer, "")
}
fn frame_body(
    body: Lines,
    lang: &str,
    width: usize,
    renderer: &crate::Renderer,
    hint: &str,
) -> Lines {
    let label = if lang.is_empty() { "text" } else { lang };
    let key = label.to_ascii_lowercase();
    let (title, color) = if let Some((glyph, color)) = renderer.plugins.code_icon(&key) {
        (format!("{glyph} {label}"), color)
    } else {
        let (glyph, color) = MARKS.get(key.as_str()).unwrap_or(&MARKS["text"]);
        (format!("{glyph} {label}"), *color)
    };
    let content = body.iter().map(Line::width).max().unwrap_or(0);
    let natural = (content + 4).max(title.width() + 6 + hint.width());
    framed_block(
        body,
        &title,
        hint,
        width.min(natural),
        theme::OVERLAY1,
        color,
    )
}

pub struct Snippet {
    pub lines: Range<usize>,
    pub source: Arc<str>,
}

#[derive(Default)]
pub(crate) struct CodeCache {
    pub snippets: Vec<Snippet>,
    pub embed: crate::embed::Cache,
    entries: Vec<Entry>,
    pub(super) unprefixed: bool,
}

#[derive(Default)]
struct Entry {
    raw: Arc<str>,
    lang: String,
    highlighted: Lines,
    cursor: Option<Box<syntect::easy::HighlightLines<'static>>>,
    range: Range<usize>,
    frame: Lines,
    streaming: bool,
}

impl Entry {
    fn update(&mut self, source: String, lang: &str, streaming: bool) {
        if self.streaming != streaming {
            self.frame.clear();
            self.streaming = streaming;
        }
        if self.lang == lang && self.raw.as_ref() == source {
            if !streaming {
                self.cursor = None;
            }
            return;
        }
        self.frame.clear();
        if lang.eq_ignore_ascii_case("toml") {
            self.cursor = None;
            self.highlighted = code(&clean(&source), lang);
            self.lang = lang.into();
            self.raw = source.into();
            return;
        }
        let mut start = 0;
        let mut cursor = if self.lang == lang
            && source.starts_with(self.raw.as_ref())
            && let Some(cursor) = self.cursor.take()
        {
            start = self.raw.rfind('\n').map_or(0, |n| n + 1);
            if start < self.raw.len() {
                self.highlighted.pop();
            }
            *cursor
        } else {
            self.highlighted.clear();
            super::highlighter(lang)
        };
        // Only complete lines may advance the persistent syntax state.
        let tail = &source[start..];
        let end = if streaming {
            tail.rfind('\n').map_or(0, |n| n + 1)
        } else {
            tail.len()
        };
        self.highlighted
            .extend(super::highlight(&clean(&tail[..end]), lang, &mut cursor));
        if streaming {
            if end < tail.len() {
                let (colors, parse) = cursor.state();
                cursor = syntect::easy::HighlightLines::from_state(
                    &super::THEME,
                    colors.clone(),
                    parse.clone(),
                );
                let mut partial =
                    syntect::easy::HighlightLines::from_state(&super::THEME, colors, parse);
                self.highlighted
                    .extend(super::highlight(&clean(&tail[end..]), lang, &mut partial));
            }
            self.cursor = Some(Box::new(cursor));
        } else {
            self.cursor = None;
        }
        self.raw = source.into();
        self.lang = lang.into();
    }
}

impl CodeCache {
    // Move complete top-level frames out of the previous layout. Nested frames
    // carry parent prefixes, so only their syntax highlighting is reusable.
    pub fn discard_frames(&mut self) {
        for entry in &mut self.entries {
            entry.range = 0..0;
        }
    }
    pub fn reclaim(&mut self, lines: &mut Lines) {
        for entry in &mut self.entries {
            let range = std::mem::take(&mut entry.range);
            entry.frame = lines[range].iter_mut().map(std::mem::take).collect();
        }
    }
    pub fn finish(&mut self, lines: &mut Lines) {
        self.entries.truncate(self.snippets.len());
        if self.entries.is_empty() {
            return;
        }
        let mut pending = self.snippets.iter_mut().zip(&mut self.entries);
        for (index, line) in lines.iter_mut().enumerate() {
            if line.style.add_modifier.contains(Modifier::HIDDEN) {
                line.style.add_modifier.remove(Modifier::HIDDEN);
                let (snippet, entry) = pending.next().unwrap();
                snippet.lines.start = index;
                snippet.lines.end += index;
                if !entry.range.is_empty() {
                    entry.range = snippet.lines.clone();
                }
            }
        }
    }
}

pub(super) fn frame(
    source: String,
    lang: &str,
    width: usize,
    cache: &mut CodeCache,
    renderer: &crate::Renderer,
    streaming: bool,
) -> Lines {
    let i = cache.snippets.len();
    if i == cache.entries.len() {
        cache.entries.push(Entry::default());
    }
    let entry = &mut cache.entries[i];
    entry.update(source, lang, streaming);
    let mut lines = std::mem::take(&mut entry.frame);
    if !cache.unprefixed || lines.is_empty() {
        lines = frame_body(
            entry.highlighted.clone(),
            lang,
            width,
            renderer,
            &hint(renderer, lang, streaming),
        );
    }
    if width < 7 {
        lines = lines
            .into_iter()
            .flat_map(|line| wrap(line, width))
            .collect();
    }
    if let Some(first) = lines.first_mut() {
        first.style.add_modifier.insert(Modifier::HIDDEN);
        entry.range = if cache.unprefixed {
            0..lines.len()
        } else {
            0..0
        };
        cache.snippets.push(Snippet {
            lines: 0..lines.len(),
            source: entry.raw.clone(),
        });
    }
    lines
}

fn hint(renderer: &crate::Renderer, lang: &str, streaming: bool) -> String {
    if !streaming && !renderer.key.is_empty() && crate::Format::from_fence(lang).is_some() {
        format!(" · {} preview", renderer.key)
    } else {
        String::new()
    }
}

pub(super) fn table(
    id: usize,
    cache: &mut CodeCache,
    width: usize,
    renderer: &crate::Renderer,
) -> Lines {
    let embed = &cache.embed.items[id];
    let inner = if width >= 7 { width - 4 } else { width };
    let body = embed.compact(inner);
    let lang = embed.language();
    let mut lines = frame_body(body, lang, width, renderer, &hint(renderer, lang, false));
    let i = cache.snippets.len();
    if let Some(first) = lines.first_mut() {
        first.style.add_modifier.insert(Modifier::HIDDEN);
        if i == cache.entries.len() {
            cache.entries.push(Entry::default());
        } else {
            cache.entries[i] = Entry::default();
        }
        cache.snippets.push(Snippet {
            source: embed.shared_source(),
            lines: 0..lines.len(),
        });
    }
    lines
}
