use pua_markdown::{Mode, Renderer};
use ratatui::{Terminal, backend::TestBackend};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

fn measure<T>(name: &str, mut run: impl FnMut() -> T) {
    black_box(run());
    // Amortize the clock read when a lookup takes less than one tick.
    let mut batch = 1usize;
    loop {
        let t = Instant::now();
        for _ in 0..batch {
            black_box(run());
        }
        if t.elapsed() >= Duration::from_micros(100) {
            break;
        }
        batch *= 2;
    }
    let mut times = vec![];
    let start = Instant::now();
    while times.len() < 20 || start.elapsed() < Duration::from_millis(350) {
        let t = Instant::now();
        for _ in 0..batch {
            black_box(run());
        }
        times.push(t.elapsed().as_nanos() / batch as u128);
    }
    times.sort_unstable();
    println!(
        "{name:42} p50 {:>10} ns  p95 {:>10} ns  samples={} batch={batch}",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times.len()
    );
}

fn main() {
    if cfg!(debug_assertions) {
        return;
    }
    let renderer = Renderer::new(Mode::Kitty);
    let text = include_str!("../tests/fixtures/reference.md");
    measure("layout mixed Markdown, 118 columns", || {
        renderer.render(text, 118, "/lab")
    });
    let mut doc = renderer.render(text, 118, "/lab");
    let mut w = 118;
    measure("reflow mixed Markdown, warm code", || {
        w = 235 - w;
        doc.resize(w);
        doc.height()
    });
    let chunks = ["the "; 32];
    measure("stream 32 deltas separately", || {
        let mut doc = renderer.render(text, 118, "/lab");
        for piece in chunks {
            doc.append(piece)
        }
        doc.height()
    });
    measure("stream 32 deltas together", || {
        let mut doc = renderer.render(text, 118, "/lab");
        doc.append_batch(chunks);
        doc.height()
    });
    let mut terminal = Terminal::new(TestBackend::new(118, 32)).unwrap();
    for n in [50, 5000] {
        let body = (0..n)
            .map(|i| format!("![Field](image-{i}.png)\n\n"))
            .collect::<String>();
        let doc = renderer.render(body, 118, "");
        let top = doc.height() / 2;
        measure(&format!("linear scan, {n} images"), || {
            black_box(&doc)
                .media()
                .iter()
                .filter(|d| {
                    d.lines_in_row()
                        .is_some_and(|r| r.start < top + 32 && r.end > top)
                })
                .count()
        });
        measure(&format!("indexed lookup, {n} images"), || {
            black_box(&doc).visible(top..top + 32).count()
        });
        measure(&format!("paint 118x32 cells, {n} images"), || {
            let mut frame = terminal.get_frame();
            let area = frame.area();
            doc.paint(&mut frame, area, top, &mut vec![]);
            black_box(frame.buffer_mut());
        });
    }
}
