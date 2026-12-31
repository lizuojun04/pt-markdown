use crate::{Anchor, Reader};

/// Rendered content (at least one row) and the separator following it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub rows: usize,
    pub gap: usize,
}

impl Extent {
    pub fn total(self) -> usize {
        self.rows + self.gap
    }
}

/// A short-lived view over the host's layout cache. No index of cumulative
/// heights is needed when images resolve or a pane changes width.
pub struct Viewport<'a, F> {
    reader: &'a mut Reader,
    count: usize,
    height: usize,
    measure: F,
}

impl<'a, F: FnMut(usize) -> Extent> Viewport<'a, F> {
    pub(super) fn new(reader: &'a mut Reader, count: usize, height: usize, measure: F) -> Self {
        Self {
            reader,
            count,
            height,
            measure,
        }
    }

    pub fn top(&self) -> Anchor {
        self.reader.top
    }

    /// Scroll the viewport, leaving the selection alone.
    pub fn pan(&mut self, delta: isize) {
        let Anchor { mut block, row } = self.top();
        let mut offset = (row as isize).saturating_add(delta);
        while offset < 0 && block > 0 {
            block -= 1;
            offset += (self.measure)(block).total() as isize;
        }
        while offset > 0 {
            let len = (self.measure)(block).total() as isize;
            if offset < len {
                break;
            }
            if block + 1 == self.count {
                offset = len - 1;
                break;
            }
            block += 1;
            offset -= len;
        }
        self.reader.top = Anchor {
            block,
            row: offset.max(0) as usize,
        };
    }

    pub fn end(&mut self) {
        let last = self.count - 1;
        self.reader.jump(last);
        self.reader.top.row = (self.measure)(last).total() - 1;
        self.pan(1 - self.height as isize);
    }

    /// Enter at the first visible content row, skipping a leading separator.
    pub fn select_first(&mut self) {
        let Anchor { block, row } = self.top();
        let gap = row > 0 && block + 1 < self.count && row >= (self.measure)(block).rows;
        self.reader.focus(block + usize::from(gap));
    }

    /// Page by rendered rows, keeping the active end at its screen position.
    pub fn scroll(&mut self, delta: isize) {
        let Some(cursor) = self.reader.cursor() else {
            self.pan(delta);
            return;
        };
        let y = self.row_of(cursor).max(0);
        if cursor != self.top().block {
            self.reader.top = Anchor {
                block: cursor,
                row: 0,
            };
        }
        self.pan(delta);
        let Anchor { block, row } = self.top();
        let size = (self.measure)(block);
        if row >= size.rows {
            if delta > 0 && block + 1 < self.count {
                self.reader.top = Anchor {
                    block: block + 1,
                    row: 0,
                };
            } else {
                self.reader.top.row = size.rows - 1;
            }
        }
        // A half-page within a fully visible block must still advance.
        if delta > 0
            && self.top().block == cursor
            && cursor + 1 < self.count
            && size.rows <= self.height
        {
            self.reader.top = Anchor {
                block: cursor + 1,
                row: 0,
            };
        }
        let target = self.top();
        self.reader.jump(target.block);
        let len = if target.block == block {
            size.rows
        } else {
            (self.measure)(target.block).rows
        };
        let y = if len > self.height {
            -(target.row as isize)
        } else {
            y
        };
        self.place(target.block, len, y);
    }

    pub fn center(&mut self) {
        let block = self.reader.current();
        let len = (self.measure)(block).rows;
        let y = self.height.saturating_sub(len) / 2;
        self.place(block, len, y as isize);
        if let Some(s) = &mut self.reader.selection {
            s.follow = true
        }
    }

    pub fn land(&mut self, target: Anchor, context: bool) {
        self.reader.top = target;
        if self.reader.selection.is_some() {
            self.reader.focus(target.block);
        }
        if context {
            let margin = self.height / 5;
            let remaining = self.height - margin + target.row;
            let missing = self.missing(target.block, remaining);
            self.pan(-((margin + missing) as isize));
        }
    }

    /// Saturate below the fold; a jump across a long history never needs
    /// layouts between the old and new screens.
    pub fn row_of(&mut self, block: usize) -> isize {
        let top = self.top();
        if block < top.block {
            return -1;
        }
        let limit = self.height as isize;
        let mut y = -(top.row as isize);
        if block - top.block > self.height {
            return limit;
        }
        for i in top.block..block {
            if y >= limit {
                break;
            }
            y += (self.measure)(i).total() as isize;
        }
        y
    }

    /// Clamp the viewport to the new document without following the cursor.
    pub fn clamp_top(&mut self) {
        self.reader.remap(|i| i.min(self.count - 1));
        self.clamp_row()
    }

    fn clamp_row(&mut self) {
        let top = self.top();
        let cursor = self.reader.cursor();
        if top.row > 0 {
            let extent = (self.measure)(top.block);
            let limit = if cursor == Some(top.block) {
                extent.rows
            } else {
                extent.total()
            };
            self.reader.top.row = top.row.min(limit - 1);
        }
    }

    /// Reconcile a frame after navigation, reflow or document replacement.
    pub fn fit(&mut self) {
        self.reader.remap(|i| i.min(self.count - 1));
        let Some(i) = self.reader.cursor() else {
            return self.clamp_row();
        };
        // A distant selection replaces the entire viewport. In particular,
        // do not reflow a previously clipped block just to discard it.
        let first = self.top().block;
        if i >= first && i - first <= self.height {
            self.clamp_row();
        }
        let y = self.row_of(i);
        let len = (self.measure)(i).rows;
        if let Some(goal) = self.reader.scroll_target(y, len, self.height) {
            self.place(i, len, goal);
        }
    }

    fn missing(&mut self, first: usize, mut needed: usize) -> usize {
        for i in first..self.count {
            if needed == 0 {
                break;
            }
            needed = needed.saturating_sub((self.measure)(i).total());
        }
        needed
    }

    fn place(&mut self, block: usize, len: usize, y: isize) {
        // Negative y pages inside a tall block. At EOF fill from above.
        let room = self.height as isize - len as isize;
        let y = y.min(room.max(0));
        let needed = (room - y).max(0) as usize;
        let missing = if needed == 0 {
            0
        } else {
            let gap = (self.measure)(block).gap;
            self.missing(block + 1, needed.saturating_sub(gap))
        };
        self.reader.top = Anchor { block, row: 0 };
        self.pan(-y - missing as isize);
    }
}

impl Reader {
    /// Reuse an already measured cursor position on a stable frame. Returns
    /// the requested screen row only if a new viewport layout is needed.
    pub fn scroll_target(&mut self, y: isize, rows: usize, height: usize) -> Option<isize> {
        let s = self.selection.as_mut()?;
        let middle = (height / 2) as isize;
        if s.cursor == self.top.block && (!s.follow || self.top.row > 0 && rows > height) {
            return None;
        }
        if !s.follow && s.cursor >= self.top.block && y <= middle && y + rows as isize > middle {
            return None;
        }
        // Leave a fifth of the pane on each side, reduced for tall blocks.
        let room = height.saturating_sub(rows);
        let margin = (height / 5).min(room / 2) as isize;
        if !s.follow && (0..margin).contains(&y) {
            return None;
        }
        s.follow = true;
        let goal = y.clamp(margin, room as isize - margin);
        (goal != y && !(goal > y && self.top == Anchor::default())).then_some(goal)
    }
}
