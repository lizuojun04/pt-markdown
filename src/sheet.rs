//! Width planning and virtual viewports. The caller owns the reading position.
mod draw;
mod profile;
use crate::Lines;
pub use draw::TableWindow;
pub(crate) use profile::profile;
pub use profile::{Column, DataType};
use pt_document::Sheet;
use std::{
    ops::Range,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableMode {
    /// Use preferred widths, shrink to readable minima, then scroll.
    #[default]
    Auto,
    /// Keep all columns in the viewport, folding into bands if necessary.
    Wrap,
    /// Keep preferred widths and use an ellipsis for overflowing cells.
    NoWrap,
}

impl TableMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Wrap,
            Self::Wrap => Self::NoWrap,
            Self::NoWrap => Self::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableLayout {
    Natural,
    Fit,
    Scroll,
}

/// Zero-based. Row zero is the first data record, line is the visual offset
/// within a tall record, and column is the first unfrozen data column.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TablePosition {
    pub row: usize,
    pub column: usize,
    pub line: usize,
}

pub struct Table {
    columns: Arc<[Column]>,
    rows: usize,
    width: usize,
    gutter: usize,
    mode: TableMode,
    layout: TableLayout,
    offsets: Vec<usize>,
    band: usize,
    pub(crate) full: OnceLock<Lines>,
}

impl Table {
    pub(crate) fn new(
        sheet: &dyn Sheet,
        columns: Arc<[Column]>,
        width: u16,
        mode: TableMode,
    ) -> Self {
        let mut table = Self {
            columns,
            rows: sheet.records().saturating_sub(1),
            width: 0,
            gutter: 0,
            mode,
            layout: TableLayout::Natural,
            offsets: vec![],
            band: 1,
            full: OnceLock::new(),
        };
        table.plan(width, mode);
        table
    }
    /// Logical data rows, excluding the header.
    pub fn rows(&self) -> usize {
        self.rows
    }
    pub fn columns(&self) -> &[Column] {
        &self.columns
    }
    pub fn mode(&self) -> TableMode {
        self.mode
    }
    pub fn layout(&self) -> TableLayout {
        self.layout
    }
    pub fn gutter(&self) -> usize {
        self.gutter
    }
    /// Terminal cells excluding the separator. Use an index into [Self::columns].
    pub fn width(&self, column: usize) -> usize {
        self.offsets[column + 1] - self.offsets[column] - 3
    }
    pub fn bands(&self) -> usize {
        self.columns.len().div_ceil(self.band)
    }
    pub fn scrollable(&self) -> bool {
        self.layout == TableLayout::Scroll && self.columns.len() > 1
    }

    pub(crate) fn plan(&mut self, width: u16, mode: TableMode) {
        let width = usize::from(width.max(1));
        if self.width == width && self.mode == mode {
            return;
        }
        self.full.take();
        self.mode = mode;
        self.width = width;
        // Leave room for one wide grapheme even in a narrow split.
        self.gutter = self.rows.max(1).ilog10() as usize + 4;
        if self.gutter + 2 > width {
            self.gutter = 0;
        }
        let space = self.width - self.gutter;
        let n = self.columns.len();
        let separators = n.saturating_sub(1) * 3;
        let total =
            |f: fn(&Column) -> usize| self.columns.iter().map(f).sum::<usize>() + separators;
        let ideal = total(|c| c.ideal);
        let min = total(|c| c.minimum);
        self.layout = if ideal <= space {
            TableLayout::Natural
        } else if mode == TableMode::Wrap || (mode == TableMode::Auto && (n == 1 || min <= space)) {
            TableLayout::Fit
        } else {
            TableLayout::Scroll
        };
        self.band = n.max(1);
        self.offsets.clear();
        self.offsets.push(0);
        if self.layout == TableLayout::Fit && min > space {
            // If even one wide glyph per column won't fit, fold the grid
            // into consecutive bands with the same breaks in every row.
            self.band = ((space + 3) / 5).clamp(1, n);
        }
        for group in self.columns.chunks(self.band) {
            let budget = space.saturating_sub(3 * (group.len() - 1));
            let widths = if self.layout == TableLayout::Fit {
                fit(group, budget)
            } else {
                group.iter().map(|c| c.ideal.min(space)).collect()
            };
            for w in widths {
                self.offsets.push(self.offsets.last().unwrap() + w + 3);
            }
        }
    }

    pub fn last_start(&self) -> usize {
        if !self.scrollable() {
            return 0;
        }
        self.start_before(self.columns.len())
    }
    fn start_before(&self, end: usize) -> usize {
        let min = self.offsets[end].saturating_sub(self.width - self.gutter + 3);
        self.offsets[..end].partition_point(|&x| x < min)
    }
    /// Move only far enough to reveal the cursor. In forced wrapping mode
    /// the caller can also start at a later band of a very tall record.
    pub fn reveal(&self, first: usize, column: usize) -> usize {
        let col = column.min(self.columns.len().saturating_sub(1));
        if !self.scrollable() {
            return first.min(col) / self.band * self.band;
        }
        first.clamp(self.start_before(col + 1), col.min(self.last_start()))
    }

    pub fn visible_columns(&self, first: usize) -> Range<usize> {
        if !self.scrollable() {
            let start = first.min(self.columns.len().saturating_sub(1)) / self.band * self.band;
            return start..self.columns.len();
        }
        let first = first.min(self.last_start());
        let limit = self.offsets[first] + self.width - self.gutter + 3;
        first..self.offsets.partition_point(|&x| x <= limit) - 1
    }
    pub fn page_left(&self, first: usize) -> usize {
        self.start_before(first.min(self.last_start()))
    }
    pub fn page_right(&self, first: usize) -> usize {
        self.visible_columns(first).end.min(self.last_start())
    }
}

// Water-fill in terminal cells. Small columns hit their ideal first.
fn fit(cols: &[Column], budget: usize) -> Vec<usize> {
    let forced = cols.iter().map(|c| c.minimum).sum::<usize>() > budget;
    let floor = |c: &Column| {
        if forced {
            c.ideal.min(2).min(budget)
        } else {
            c.minimum
        }
    };
    let mut widths = cols.iter().map(floor).collect::<Vec<_>>();
    let mut left = budget - widths.iter().sum::<usize>();
    while left != 0 {
        let count = widths
            .iter()
            .zip(cols)
            .filter(|(w, c)| **w < c.ideal)
            .count();
        if count == 0 {
            break;
        }
        let step = (left / count).max(1);
        for (w, c) in widths.iter_mut().zip(cols) {
            let extra = (c.ideal - *w).min(step).min(left);
            *w += extra;
            left -= extra;
        }
    }
    widths
}
