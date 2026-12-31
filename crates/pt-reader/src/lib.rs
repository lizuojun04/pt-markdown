//! Block navigation independent of document ownership, rendering and key bindings.
//! Keep a Reader per pane. Supply current heights on demand with [Reader::viewport].
mod rail;
mod source;
mod viewport;

pub use rail::{Decoration, Node};
pub use source::{Block, Blocks};
use std::ops::Range;
pub use viewport::{Extent, Viewport};

/// A block and the row offset within it, including any trailing gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Anchor {
    pub block: usize,
    pub row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    cursor: usize,
    origin: Option<usize>,
    follow: bool,
}

/// Constant-size state. A selection is independent of the top visible row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reader {
    pub top: Anchor,
    selection: Option<Selection>,
}

impl Reader {
    pub fn cursor(&self) -> Option<usize> {
        self.selection.map(|s| s.cursor)
    }

    pub fn origin(&self) -> Option<usize> {
        self.selection.and_then(|s| s.origin)
    }

    pub fn current(&self) -> usize {
        self.cursor().unwrap_or(self.top.block)
    }

    pub fn selected(&self) -> Range<usize> {
        let Some(s) = self.selection else { return 0..0 };
        let a = s.origin.unwrap_or(s.cursor);
        a.min(s.cursor)..a.max(s.cursor) + 1
    }

    pub fn read(&mut self) {
        self.selection = None;
    }

    pub fn focus(&mut self, block: usize) {
        self.selection = Some(Selection {
            cursor: block,
            origin: None,
            follow: false,
        });
    }

    /// Use the last painted coordinates, never a second layout. A gap belongs
    /// to the block above it. Negative coordinates represent clipped blocks.
    pub fn select_middle(&mut self, visible: &[(usize, isize)], painted_rows: usize) {
        let middle = (painted_rows / 2) as isize;
        let end = visible.partition_point(|&(_, y)| y <= middle);
        self.focus(visible[..end].last().map_or(self.top.block, |&(i, _)| i));
    }

    pub fn start_visual(&mut self) {
        if let Some(s) = &mut self.selection {
            s.origin = Some(s.cursor);
        }
    }

    pub fn collapse(&mut self) {
        if let Some(s) = &mut self.selection {
            s.origin = None;
        }
    }

    pub fn select_to(&mut self, block: usize) {
        if let Some(s) = &mut self.selection {
            if s.cursor != block && self.top.block == block {
                self.top.row = 0;
            }
            s.follow |= block < s.cursor;
            s.cursor = block;
        } else {
            self.focus(block);
        }
    }

    /// Move over any number of blocks without measuring the intervening text.
    pub fn step(&mut self, delta: isize, count: usize) {
        self.select_to(self.current().saturating_add_signed(delta).min(count - 1));
    }

    pub fn jump(&mut self, block: usize) {
        self.top = Anchor { block, row: 0 };
        if let Some(s) = &mut self.selection {
            s.cursor = block;
            s.follow = true;
        }
    }

    /// Relocate both ends and the viewport when history is prepended or a
    /// document is replaced. The caller owns the mapping to new block IDs.
    pub fn remap(&mut self, map: impl Fn(usize) -> usize) {
        self.top.block = map(self.top.block);
        if let Some(s) = &mut self.selection {
            s.cursor = map(s.cursor);
            s.origin = s.origin.map(map);
        }
    }

    /// The document contains at least one block (an empty document has one
    /// empty block). Heights are requested lazily and may change between frames.
    pub fn viewport<F: FnMut(usize) -> Extent>(
        &mut self,
        count: usize,
        height: usize,
        measure: F,
    ) -> Viewport<'_, F> {
        Viewport::new(self, count, height, measure)
    }
}
