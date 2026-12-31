use crate::{Extent, Reader};
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
pub enum Node {
    Cursor,
    Selected,
}

impl Node {
    pub fn glyph(&self) -> &'static str {
        match self {
            Self::Cursor => "\u{f192}",
            Self::Selected => "\u{f10c}",
        }
    }
}

/// All coordinates are clipped to the body and relative to its first row.
#[derive(Debug, PartialEq, Eq)]
pub enum Decoration {
    None,
    Dim(Range<usize>),
    Rail {
        node: Option<(usize, Node)>,
        stem: Range<usize>,
    },
}

impl Reader {
    pub fn decoration(&self, block: usize, y: isize, extent: Extent, height: usize) -> Decoration {
        let Some(s) = self.selection else {
            return Decoration::None;
        };
        let start = y.max(0) as usize;
        if start >= height {
            return Decoration::None;
        }
        let clip = |rows| y.saturating_add_unsigned(rows).clamp(0, height as isize) as usize;
        let selected = self.selected();
        if !selected.contains(&block) {
            return Decoration::Dim(start..clip(extent.rows));
        }
        let active = block == s.cursor;
        let end = clip(extent.total());
        if end == 0 {
            return Decoration::None;
        }
        let node = if active {
            Some((start, Node::Cursor))
        } else if y >= 0 {
            Some((start, Node::Selected))
        } else {
            None
        };
        let from = start + usize::from(node.is_some());
        let to = if block + 1 < selected.end { end } else { from };
        Decoration::Rail {
            node,
            stem: from..to,
        }
    }

    /// Smallest contiguous set of blocks that can change when the active end
    /// moves. A mode change involving READ or a scrolled page needs a full paint.
    pub fn damage_since(&self, previous: &Self) -> Option<Range<usize>> {
        let (old, new) = (previous.selection?, self.selection?);
        if previous.top != self.top {
            return None;
        }
        if old.origin == new.origin {
            return Some(old.cursor.min(new.cursor)..old.cursor.max(new.cursor) + 1);
        }
        let (a, b) = (previous.selected(), self.selected());
        Some(a.start.min(b.start)..a.end.max(b.end))
    }
}
