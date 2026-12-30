#![forbid(unsafe_code)]
use pt_document::Event;
use pulldown_cmark::{Options, Parser};
use std::{borrow::Cow, ops::Range};
mod emphasis;
mod index;
pub use index::{Heading, Index, Note, code_text, segments};
mod markup;
mod math;
pub use markup::{html_document, inline_html, prepare as prepare_inline};
pub use math::cell_source;
pub fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH
}

fn transform<'a>(s: Cow<'a, str>, f: impl FnOnce(&str) -> Cow<'_, str>) -> Cow<'a, str> {
    match f(&s) {
        Cow::Owned(next) => Cow::Owned(next),
        Cow::Borrowed(_) => s,
    }
}

pub fn prepare(s: &str) -> Cow<'_, str> {
    let options = options();
    let prose = options - Options::ENABLE_TABLES;
    let s = markup::prepare(s, options);
    let s = transform(s, |s| math::protect_dollars(s, prose));
    let s = transform(s, |s| math::brackets(s, prose));
    transform(s, |s| math::protect_pipes(s, options))
}

pub struct Source<'a> {
    raw: &'a str,
    normalized: Cow<'a, str>,
}

impl<'a> Source<'a> {
    pub fn new(raw: &'a str) -> Self {
        Self {
            raw,
            normalized: emphasis::prepare(raw, options()),
        }
    }

    pub fn events(&self) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
        Parser::new_ext(&self.normalized, options())
            .into_offset_iter()
            .map(|(event, range)| {
                if matches!(self.normalized, Cow::Owned(_))
                    && let Event::Text(ref text) = event
                    && text.as_ref() == &self.normalized[range.clone()]
                    && self.normalized[range.clone()] != self.raw[range.clone()]
                {
                    return (Event::Text(self.raw[range.clone()].into()), range);
                }
                let event = match event {
                    Event::InlineMath(s) => Event::InlineMath(cell_source(&s).into()),
                    Event::DisplayMath(s) => Event::DisplayMath(cell_source(&s).into()),
                    event => event,
                };
                (event, range)
            })
    }
}
