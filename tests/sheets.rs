use pt_render::{
    Adapter, Content, Document, Format, Mode, Plugins, Renderer, TableLayout, TableMode,
    TablePosition, format::Sheet, sheet::DataType,
};
use ratatui::{Terminal, backend::TestBackend, prelude::*};
use std::{
    borrow::Cow,
    ops::Range,
    sync::{Arc, Mutex},
};

fn csv(s: &str, width: u16) -> Document {
    Renderer::default().render_as(Format::Csv, s, width, "")
}

fn text(lines: &[Line]) -> String {
    lines
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn layout_uses_actual_terminal_cells_including_the_gutter_at_both_boundaries() {
    let mut doc = csv("id,city,description\n1,上海,abcdefghijklmnopqrst", 80);
    let plan = doc.table().unwrap();
    assert_eq!(plan.gutter(), 4);
    assert_eq!(plan.width(1), 4);
    assert_eq!(plan.columns()[2].minimum, 12);
    // 4 gutter + 6 separators + 2 + 4 + (12..20)
    for (width, layout) in [
        (36, TableLayout::Natural),
        (35, TableLayout::Fit),
        (28, TableLayout::Fit),
        (27, TableLayout::Scroll),
        (36, TableLayout::Natural),
    ] {
        doc.resize(width);
        let plan = doc.table().unwrap();
        assert_eq!(plan.layout(), layout);
        assert_eq!(plan.width(0), 2);
        assert_eq!(plan.width(1), 4);
        if layout == TableLayout::Fit {
            assert_eq!(plan.width(2), width as usize - 16);
            assert!(doc.lines().len() >= 4);
        }
    }
    assert!(
        !csv("a,b,c,d,e,f\n1,2,3,4,5,6", 27)
            .table()
            .unwrap()
            .scrollable()
    );
}

#[test]
fn samples_are_typed_and_an_exceptional_field_cannot_expand_the_whole_table() {
    let mut input = String::from("n,b,d,t,path,name,comment\n");
    for i in 0..100 {
        let label = if i == 30 {
            "x".repeat(8000)
        } else {
            "初晨".into()
        };
        input.push_str(&format!(
            "{i},false,2026-01-02,2026-01-02T01:23:45,/tmp/a.png,{label},{}\n",
            "m".repeat(92)
        ));
    }
    let doc = csv(&input, 180);
    let cols = doc.table().unwrap().columns();
    use DataType::*;
    assert_eq!(
        cols.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [Number, Boolean, Date, Timestamp, Path, Text, LongText]
    );
    assert_eq!(cols[5].ideal, 4);
    assert_eq!(cols[6].ideal, 80);
    assert_eq!(doc.table_cell(30, 5).unwrap().len(), 8000);
}

#[test]
fn modes_never_change_the_underlying_values_or_leave_stale_exported_lines() {
    let mut doc = csv("name,value\nx,\"hello\nworld\"\ny,\nz", 12);
    assert_eq!(doc.height(), 4);
    assert!(doc.table().unwrap().scrollable());
    assert_eq!(doc.table_cell(1, 1).as_deref(), Some(""));
    assert_eq!(doc.table_cell(2, 1), None);
    assert!(doc.table_cell(usize::MAX, usize::MAX).is_none());
    assert!(!text(doc.lines()).contains("value"));
    doc.set_table_mode(doc.table().unwrap().mode().next());
    assert_eq!(doc.table().unwrap().layout(), TableLayout::Fit);
    assert!(!doc.table().unwrap().scrollable());
    doc.set_table_mode(doc.table().unwrap().mode().next());
    assert_eq!(doc.table().unwrap().mode(), TableMode::NoWrap);
    let pos = TablePosition {
        column: 1,
        ..Default::default()
    };
    let window = doc.table_window(pos, 10).unwrap();
    assert!(text(&window.lines).contains("hell…"));
    assert_eq!(doc.table_cell(0, 1).as_deref(), Some("hello\nworld"));
    doc.replace("key,price\nx,20\n");
    doc.append("y,40,more\n");
    assert_eq!(doc.table().unwrap().mode(), TableMode::NoWrap);
    assert_eq!(doc.table().unwrap().columns().len(), 3);
    assert_eq!(doc.table_cell(1, 2).as_deref(), Some("more"));
    doc.resize(80);
    doc.set_table_mode(doc.table().unwrap().mode().next());
    assert_eq!(doc.table().unwrap().mode(), TableMode::Auto);
    assert!(text(doc.lines()).contains("price"));
    assert!(!text(doc.lines()).contains("name"));
}

#[test]
fn horizontal_navigation_reaches_every_column_and_keeps_a_frozen_header() {
    let record = (0..104)
        .map(|i| format!("col{i}"))
        .collect::<Vec<_>>()
        .join("\t");
    let mut doc = Renderer::default().render_as(
        Format::Tsv,
        format!("{record}\n{record}\n{record}\n"),
        44,
        "",
    );
    for width in [44, 22, 2, 83, 1200] {
        doc.resize(width);
        let plan = doc.table().unwrap();
        let mut first = 0;
        for col in (0..104).chain((0..104).rev()) {
            first = plan.reveal(first, col);
            assert!(plan.visible_columns(first).contains(&col));
        }
        let mut pages = vec![0];
        loop {
            let now = *pages.last().unwrap();
            let visible = plan.visible_columns(now);
            let a = doc
                .table_window(
                    TablePosition {
                        row: 1,
                        column: now,
                        line: 0,
                    },
                    10,
                )
                .unwrap();
            let b = doc
                .table_window(
                    TablePosition {
                        row: 0,
                        column: now,
                        line: 0,
                    },
                    10,
                )
                .unwrap();
            assert_eq!(a.lines[..a.header_height], b.lines[..b.header_height]);
            assert_eq!(a.columns, visible);
            assert_eq!(a.rows, 1..2);
            assert!(a.lines.iter().all(|line| line.width() <= width as usize));
            if width >= 22 {
                assert!(a.lines[a.header_height].to_string().starts_with("2 │ "));
            }
            if visible.end == 104 {
                break;
            }
            let right = plan.page_right(now);
            assert!(right > now && right <= visible.end);
            pages.push(right);
        }
        let mut last = plan.last_start();
        while last != 0 {
            let prev = plan.page_left(last);
            assert!(prev < last && plan.visible_columns(prev).end >= last);
            last = prev;
        }
        assert_eq!(plan.visible_columns(usize::MAX).end, 104);
    }
}

#[test]
fn forced_wrap_folds_fields_into_bands_and_offsets_tall_records() {
    let mut doc = csv("a,b,c,d,e,f\n甲,乙,丙,丁,戊,己", 10);
    doc.set_table_mode(TableMode::Wrap);
    assert!(doc.table().unwrap().bands() > 1);
    let win = doc.table_window(TablePosition::default(), 64).unwrap();
    for (column, c) in "甲乙丙丁戊己".chars().enumerate() {
        let r = win.cell_area(0, column).unwrap();
        assert!(win.lines[r.y as usize].to_string().contains(c));
        assert_eq!(r.width, 2);
    }
    let end = doc
        .table_window(
            TablePosition {
                column: 5,
                ..Default::default()
            },
            4,
        )
        .unwrap();
    assert!(end.cell_area(0, 5).is_some());
    let doc = csv("label,note\nx,\"a\nb\nc\nd\ne\nf\ng\"", 24);
    let a = doc.table_window(TablePosition::default(), 5).unwrap();
    assert!(a.more_lines);
    assert_eq!(a.cell_area(0, 1).unwrap().height, 3);
    let b = doc
        .table_window(
            TablePosition {
                line: 4,
                ..Default::default()
            },
            5,
        )
        .unwrap();
    assert!(b.lines[2].to_string().ends_with("e   "));
    assert!(!b.more_lines);
    assert!(b.cell_area(0, 3).is_none());
    assert!(b.cell_area(1, 0).is_none());
}

#[test]
fn very_narrow_windows_empty_records_and_unicode_never_overdraw() {
    for s in [
        "",
        "\n\r\n",
        "a,b,c",
        "a,b,c\n,,",
        "🌄,B,C\n\"a\tb\",e\u{301},👨‍👩‍👧‍👧\n😺,中,👩‍💻\u{1b}[0m",
    ] {
        let mut doc = csv(s, 0);
        for mode in [TableMode::Auto, TableMode::Wrap, TableMode::NoWrap] {
            doc.set_table_mode(mode);
            for w in 0..36 {
                doc.resize(w);
                for h in [0, 1, 2, 3, 7, 12] {
                    for col in [0, 1, 2, usize::MAX] {
                        let view = doc
                            .table_window(
                                TablePosition {
                                    row: 5,
                                    column: col,
                                    line: 0,
                                },
                                h,
                            )
                            .unwrap();
                        assert!(view.lines.len() <= h);
                        for line in &view.lines {
                            assert!(
                                line.width() <= usize::from(w.max(1)),
                                "{mode:?}, {w}x{h}: {line}"
                            );
                            assert!(!line.to_string().contains(char::is_control));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn optimized_paint_matches_ratatui_at_nonzero_origin_and_clips_wide_graphemes() {
    let doc = csv("A,B,C\n👩‍💻,1,晨光\ne\u{301},22,🏕️", 50);
    let view = doc.table_window(TablePosition::default(), 10).unwrap();
    for width in [50, 12, 6, 5] {
        let area = Rect::new(5, 2, width, 10);
        let mut actual = Buffer::empty(Rect::new(0, 0, 60, 15));
        let mut expected = actual.clone();
        (&view).render(area, &mut actual);
        for (i, line) in view.lines.iter().enumerate() {
            line.render(
                Rect::new(area.x, area.y + i as u16, width, 1),
                &mut expected,
            );
        }
        assert_eq!(actual, expected, "{width}");
    }
}

type Reads = Arc<Mutex<Vec<(usize, Range<usize>)>>>;
struct Indexed(Reads);
impl Adapter for Indexed {
    fn name(&self) -> &'static str {
        "External"
    }
    fn parse(&self, _: &str) -> Result<Content, String> {
        Ok(Content::Sheet(Box::new(Indexed(self.0.clone()))))
    }
}
impl Sheet for Indexed {
    fn records(&self) -> usize {
        1_000_001
    }
    fn columns(&self) -> usize {
        128
    }
    fn cells<'a>(&'a self, _: &'a str, row: usize, cols: Range<usize>) -> Vec<Cow<'a, str>> {
        self.0.lock().unwrap().push((row, cols.clone()));
        cols.map(|_| Cow::Borrowed("value")).collect()
    }
}

#[test]
fn million_row_adapter_only_reads_sample_then_visible_rectangle() {
    let log = Reads::default();
    let mut page = Renderer::default().render_as(Indexed(log.clone()), "", 120, "");
    {
        let mut reads = log.lock().unwrap();
        assert_eq!(reads.len(), 257);
        assert_eq!(reads[0].0, 0);
        assert_eq!(reads.last().unwrap().0, 1_000_000);
        reads.clear();
    }
    for w in [90, 200, 60, 80] {
        page.resize(w);
        page.set_table_mode(TableMode::Wrap);
        page.set_table_mode(TableMode::Auto);
    }
    page.configure(
        Renderer::new(Mode::Mono).with_plugins(Plugins::theme("tide")),
        80,
    );
    assert!(log.lock().unwrap().is_empty());
    let mut term = Terminal::new(TestBackend::new(82, 14)).unwrap();
    term.draw(|f| {
        let view = page
            .paint_at(
                f,
                Rect::new(1, 1, 80, 12),
                TablePosition {
                    row: 900_000,
                    column: 60,
                    line: 0,
                },
                &mut vec![],
            )
            .unwrap();
        let reads = log.lock().unwrap();
        assert_eq!(reads.len(), 1 + view.rows.len());
        assert!(reads.len() <= 7);
        assert_eq!(reads[0].0, 0);
        assert_eq!(reads[1].0, 900_001);
        assert_eq!(view.columns.start, 60);
        assert!(view.columns.len() < 11);
        assert!(reads.iter().all(|(_, columns)| *columns == view.columns));
    })
    .unwrap();
}
