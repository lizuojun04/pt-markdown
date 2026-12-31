use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub bytes: Range<usize>,
    /// One-based line containing the start of the block.
    pub line: usize,
}

/// Sorted, nonempty source index. Text and parser ownership stay with the caller.
#[derive(Debug)]
pub struct Blocks(Vec<Block>);

impl std::ops::Deref for Blocks {
    type Target = [Block];
    fn deref(&self) -> &[Block] {
        &self.0
    }
}

impl Blocks {
    pub fn at_line(&self, line: usize) -> usize {
        let i = self.partition_point(|b| b.line < line);
        if self.get(i).is_some_and(|b| b.line == line) {
            i
        } else {
            i.saturating_sub(1)
        }
    }
    pub fn at_byte(&self, byte: usize) -> usize {
        self.partition_point(|b| b.bytes.start <= byte)
            .saturating_sub(1)
    }
    pub fn at_or_after(&self, byte: usize) -> usize {
        self.partition_point(|b| b.bytes.end <= byte)
            .min(self.len() - 1)
    }

    /// Source of a nonempty selection. Keep extra blank lines on the preceding
    /// block and omit one separator and the file's final line terminator.
    pub fn span(&self, text: &str, blocks: &Range<usize>) -> Range<usize> {
        let start = if blocks.start == 0 {
            0
        } else {
            self[blocks.start].bytes.start
        };
        let body = self[blocks.end - 1].bytes.end;
        let end = if let Some(next) = self.get(blocks.end) {
            let gap = &text[body..next.bytes.start];
            gap.strip_suffix('\n')
                .and_then(|s| s.rfind('\n'))
                .map_or(body, |i| body + gap[..i].trim_end_matches('\r').len())
        } else {
            text.strip_suffix('\n')
                .map_or(text.len(), |s| s.trim_end_matches('\r').len())
        };
        start..end
    }

    /// Exact, ordered non-overlapping ranges. Several units can start on the same line.
    pub fn ranges(text: &str, ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        let (mut at, mut line) = (0, 1);
        let blocks = ranges
            .into_iter()
            .map(|bytes| {
                line += text.as_bytes()[at..bytes.start]
                    .iter()
                    .filter(|&&c| c == b'\n')
                    .count();
                at = bytes.start;
                Block { bytes, line }
            })
            .collect();
        Self::nonempty(blocks)
    }

    /// Plain text has one block per physical line, including empty lines.
    pub fn lines(text: &str) -> Self {
        let mut offset = 0;
        let mut blocks = Vec::new();
        for line in text.split_inclusive('\n') {
            let end = offset + line.trim_end_matches(['\r', '\n']).len();
            blocks.push(Block {
                bytes: offset..end,
                line: blocks.len() + 1,
            });
            offset += line.len();
        }
        Self::nonempty(blocks)
    }

    /// Normalize ordered top-level UTF-8 byte ranges from an existing Markdown
    /// parse (e.g. pt_markdown::Index::blocks). Preserve indentation, references
    /// omitted by the parser and gaps inside display-math groups.
    pub fn markdown(text: &str, ranges: impl IntoIterator<Item = Range<usize>>) -> Self {
        let ranges = ranges.into_iter();
        let mut blocks = Vec::<Block>::with_capacity(ranges.size_hint().0);
        let (mut at, mut line, mut last_math) = (0, 1, false);
        let mut push = |bytes: Range<usize>| {
            line += text.as_bytes()[at..bytes.start]
                .iter()
                .filter(|&&b| b == b'\n')
                .count();
            at = bytes.start;
            let s = text[bytes.clone()].trim();
            let math = (s.starts_with("$$") && s.ends_with("$$"))
                || (s.starts_with("\\[") && s.ends_with("\\]"));
            if last_math && math {
                blocks.last_mut().unwrap().bytes.end = bytes.end;
            } else {
                blocks.push(Block { bytes, line });
            }
            last_math = math;
        };
        let gap = |r: Range<usize>| {
            let piece = &text[r.clone()];
            (!piece.trim().is_empty()).then(|| {
                r.end - piece.trim_start_matches(['\r', '\n']).len()
                    ..r.start + piece.trim_end_matches(['\r', '\n']).len()
            })
        };
        let mut end = 0;
        for r in ranges {
            if r.start < end {
                continue;
            }
            let start = text[end..r.start].rfind('\n').map_or(end, |p| end + p + 1);
            if let Some(bytes) = gap(end..start) {
                push(bytes)
            }
            let right = start + text[start..r.end].trim_end_matches(['\r', '\n']).len();
            end = text[right..]
                .find(['\n', '\r'])
                .map_or(text.len(), |n| right + n);
            push(start..end);
        }
        if let Some(bytes) = gap(end..text.len()) {
            push(bytes)
        }
        Self::nonempty(blocks)
    }

    fn nonempty(mut blocks: Vec<Block>) -> Self {
        if blocks.is_empty() {
            blocks.push(Block {
                bytes: 0..0,
                line: 1,
            })
        }
        Self(blocks)
    }
}
