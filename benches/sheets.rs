use pt_render::{Format, Renderer};
use ratatui::{Terminal, backend::TestBackend, prelude::Rect};
use std::{fmt::Write, time::Instant};

fn main() {
    if cfg!(debug_assertions) {
        return;
    }
    for (rows, cols, format) in [
        (20000, 12, Format::Csv),
        (10000, 64, Format::Tsv),
        (100000, 100, Format::Tsv),
    ] {
        measure(rows, cols, format);
    }
}

fn measure(n: usize, m: usize, format: Format) {
    let delim = if format == Format::Csv { ',' } else { '\t' };
    let mut text = String::with_capacity(n * m * 6);
    for r in 0..=n {
        for c in 0..m {
            if c != 0 {
                text.push(delim)
            }
            if r == 0 {
                write!(text, "col{c}").unwrap()
            } else {
                write!(text, "{}", (c + 3) * r % 99991).unwrap()
            }
        }
        text.push('\n');
    }
    if n == 20000 {
        let renderer = Renderer::default();
        let raw = format!("~~~csv\n{text}~~~");
        let start = Instant::now();
        let inline = renderer.render(raw, 120, "");
        let elapsed = start.elapsed().as_micros();
        let mut opens = vec![];
        for _ in 0..100 {
            let start = Instant::now();
            let full = inline.embeds()[0].open(&renderer, 120, "").unwrap();
            std::hint::black_box(full.table_window(Default::default(), 32).unwrap());
            opens.push(start.elapsed().as_micros());
        }
        opens.sort_unstable();
        println!(
            "embedded {n}x{m} inline_us={elapsed} full_grid_p50_us={} p95_us={}",
            opens[50], opens[95]
        );
    }
    let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
    let mut placements = vec![];
    let renderer = Renderer::default();
    let start = Instant::now();
    let mut doc = renderer.render_as(format, text, 120, "");
    let parse = start.elapsed().as_secs_f64() * 1e3;
    let mut frame = |doc: &pt_render::Document, top| {
        term.draw(|f| doc.paint(f, Rect::new(0, 0, doc.width(), 32), top, &mut placements))
            .unwrap();
    };
    frame(&doc, 0);
    let first = start.elapsed().as_secs_f64() * 1e3;
    let mut times = vec![];
    for i in 0..120 {
        let start = Instant::now();
        frame(&doc, (i * 7927) % n);
        times.push(start.elapsed().as_micros());
    }
    times.sort_unstable();
    let mut resizes = vec![];
    for w in [88, 120, 90, 120, 100] {
        let t = Instant::now();
        doc.resize(w);
        frame(&doc, n / 2);
        resizes.push(t.elapsed().as_micros())
    }
    resizes.sort_unstable();
    doc.resize(120);
    let mut horizontal = Vec::with_capacity(120);
    for i in 0..120 {
        let start = Instant::now();
        let pos = pt_render::TablePosition {
            row: n / 2,
            column: (i * 67) % m,
            line: 0,
        };
        term.draw(|f| {
            doc.paint_at(f, f.area(), pos, &mut placements);
        })
        .unwrap();
        horizontal.push(start.elapsed().as_micros());
    }
    horizontal.sort_unstable();
    println!(
        "{n}x{m} {:?} init_ms={parse:.3} first_ms={first:.3} scroll_p50_us={} p95_us={} resize_p50_us={} horizontal_p50_us={}",
        format, times[60], times[114], resizes[2], horizontal[60]
    );
}
