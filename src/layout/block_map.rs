use crate::Lines;
use std::ops::Range;

/// Markdown normalization changes byte lengths but preserves physical lines.
/// Advance through the original and normalized sources once, in lockstep.
pub(super) struct SourceLines<'a> {
    original: &'a str,
    normalized: &'a str,
    base: usize,
    at: usize,
    raw: usize,
    depth: usize,
}

impl<'a> SourceLines<'a> {
    pub fn new(original: &'a str, normalized: &'a str, base: usize) -> Self {
        Self {
            original,
            normalized,
            base,
            at: 0,
            raw: 0,
            depth: 0,
        }
    }

    pub fn block(
        &mut self,
        event: &pt_document::Event,
        range: Range<usize>,
    ) -> Option<Range<usize>> {
        use pt_document::Event;
        let top = self.depth == 0;
        match event {
            Event::Start(_) => self.depth += 1,
            Event::End(_) => self.depth -= 1,
            _ => (),
        }
        if !top || range.start < self.at {
            return None;
        }
        let start = self.normalized[self.at..range.start]
            .rfind('\n')
            .map_or(self.at, |i| self.at + i + 1);
        let end = self.normalized[..range.end].trim_end_matches('\n').len();
        if std::ptr::eq(self.original, self.normalized) {
            self.at = end;
            return Some(self.base + start..self.base + end);
        }
        let raw_start = self.advance(start);
        let offset = self.advance(end);
        let raw_end = self.original[offset..]
            .find('\n')
            .map_or(self.original.len(), |i| offset + i);
        let len = self.original[raw_start..raw_end]
            .trim_end_matches('\r')
            .len();
        Some(self.base + raw_start..self.base + raw_start + len)
    }

    fn advance(&mut self, next: usize) -> usize {
        for _ in self.normalized[self.at..next].match_indices('\n') {
            self.raw += self.original[self.raw..].find('\n').unwrap() + 1;
        }
        self.at = next;
        self.raw
    }
}

/// Top-level Markdown source bytes and the rows occupied after wrapping and
/// media placement. Both ranges are half-open and exclude separator lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedBlock {
    pub bytes: Range<usize>,
    pub lines: Range<usize>,
}

pub(crate) fn finish(blocks: &mut Vec<RenderedBlock>, lines: &Lines, source: &str) {
    // Adjacent equations can collapse into one frame after measurement.
    // Keep its selection and copy boundaries stable even before it resolves.
    let math = |block: &RenderedBlock| {
        let raw = source[block.bytes.clone()].trim();
        (raw.starts_with("$$") && raw.ends_with("$$"))
            || (raw.starts_with(r"\[") && raw.ends_with(r"\]"))
    };
    blocks.dedup_by(|next, previous| {
        if math(next)
            && math(previous)
            && source[previous.bytes.end..next.bytes.start]
                .trim()
                .is_empty()
        {
            previous.bytes.end = next.bytes.end;
            true
        } else {
            false
        }
    });
    let mut end = lines.len();
    for block in blocks.iter_mut().rev() {
        let start = block.lines.start;
        block.lines.end = end;
        end = start;
        while !block.lines.is_empty() && lines[block.lines.start].spans.is_empty() {
            block.lines.start += 1;
        }
        while !block.lines.is_empty() && lines[block.lines.end - 1].spans.is_empty() {
            block.lines.end -= 1;
        }
    }
    blocks.retain(|b| !b.lines.is_empty() && !b.bytes.is_empty());
}
