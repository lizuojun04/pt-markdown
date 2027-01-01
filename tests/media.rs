use image::{ImageFormat, RgbImage};
use pt_render::{
    CellSize, Document, Kind, Mode, Motion, Renderer, Request, Status, Update,
    clipboard::{CopyAction, Payload},
    graphics::Graphics,
    preview::{Action, Viewer},
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::io::Cursor;

fn pixels(w: u32, h: u32, format: ImageFormat) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    let img = RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 175]));
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut buf, format)
        .unwrap();
    buf.into_inner()
}
fn row(doc: &Document, text: &str) -> usize {
    doc.lines()
        .iter()
        .position(|line| line.to_string().contains(text))
        .unwrap()
}
fn all(doc: &Document) -> Vec<Request> {
    doc.pending(0..doc.height()).collect()
}

#[test]
fn staged_picture_sizes_and_table_layout_survive_reflow() {
    let data = pixels(90, 54, ImageFormat::Png);
    for mode in [Mode::Kitty, Mode::Tmux, Mode::Blocks] {
        let mut doc=Renderer::new(mode).with_preview_key("F1 m").render(
            "before\n\n![](./sample.png)\n\nCaption\n\n|left|right|\n|-|-|\n|![](./sample.png)|![](v.gif)|\n|Target|next|\n\nEnd",96,"");
        let ids = all(&doc);
        assert_eq!(ids.len(), 2);
        assert_eq!(doc.media().len(), 3);
        assert!(doc.media()[1].in_table());
        assert_eq!(doc.media()[0].id(), doc.media()[1].id());
        let anchor = doc.anchor(row(&doc, "Target"));
        let initial = row(&doc, "Caption");
        assert!(initial > 7);
        let measures = ids.iter().map(|r| r.header(Cursor::new(&data)).unwrap());
        assert!(doc.apply(measures));
        let y = row(&doc, "Caption");
        assert!(initial > y || mode == Mode::Blocks);
        assert_eq!(doc.locate(anchor), row(&doc, "Target"));
        let height = doc.height();
        assert!(doc.apply(ids.iter().map(|r| r.render(&data))));
        assert_eq!((row(&doc, "Caption"), doc.height()), (y, height));
        assert_eq!(doc.locate(anchor), row(&doc, "Target"));
        assert!(all(&doc).is_empty());
        assert!(!doc.apply([
            ids[0].failed("[Image not found]"),
            ids[1].dimensions(30, 30).unwrap()
        ]));
        assert!(doc.media().iter().all(|m| m.status() == Status::Ready));
        let mut terminal = Terminal::new(TestBackend::new(98, height as u16 + 2)).unwrap();
        let mut placements = vec![];
        terminal
            .draw(|f| doc.paint(f, Rect::new(1, 1, 96, height as u16), 0, &mut placements))
            .unwrap();
        if mode == Mode::Blocks {
            assert!(placements.is_empty());
            assert!(
                terminal
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .any(|c| c.symbol() == "▀")
            );
        } else {
            assert_eq!(placements.len(), 3);
            let mut state = Graphics::default();
            let mut out = vec![];
            let viewport = terminal.backend().buffer().area;
            state.sync(&mut out, viewport, &placements).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert_eq!(text.contains("\x1bPtmux;"), mode == Mode::Tmux);
            assert_eq!(text.matches("a=p,").count(), 3);
            let mut again = vec![];
            state.sync(&mut again, viewport, &placements).unwrap();
            assert!(again.is_empty());
        }
    }
}

#[test]
fn scoped_generation_and_visible_requests() {
    fn transferable<T: Send + Sync>() {}
    transferable::<Renderer>();
    transferable::<Request>();
    transferable::<Update>();
    transferable::<Document>();
    let renderer = Renderer::new(Mode::Kitty);
    let mut a = renderer.render("![](local.png)\n\n![](remote.png)", 92, "/first");
    let mut b = renderer.render("![](local.png)", 92, "/second");
    assert!(a.pending(1..2).count() == 1);
    let req = all(&a)[0].clone();
    assert!(!b.apply([req.failed("[Image not found]")]));
    let old = req.render(&pixels(20, 40, ImageFormat::Png));
    assert!(a.invalidate(req.id()));
    assert!(!a.apply([old]));
    let new_id = a.media()[0].id();
    assert_ne!(req.id(), new_id);
    a.append("\n\nMore");
    a.resize(45);
    assert_eq!(new_id, a.media()[0].id());
    a.replace("just text");
    assert!(a.media().is_empty());
    assert!(a.pending(0..2).next().is_none());
}

#[test]
fn media_copy_distinguishes_reference_source_frame_and_video_poster() {
    let img = pixels(64, 48, ImageFormat::Png);
    let gif = pixels(64, 48, ImageFormat::Gif);
    let renderer = Renderer::new(Mode::Kitty);
    let mut doc = renderer.render(
        "![](a.png)\n\n![](b.GIF?rev=1)\n\n![](clip.webm)",
        70,
        "/dir",
    );
    let jobs = all(&doc);
    assert_eq!(jobs.len(), 3);
    let frame = Viewer::frame(&img, Mode::Kitty, None).unwrap();
    doc.apply(jobs.iter().map(|r| {
        r.render(if r.motion() == Some(Motion::Gif) {
            &gif
        } else {
            &img
        })
        .with_duration(65123)
    }));
    for (d, kind) in doc
        .media()
        .iter()
        .zip([None, Some(Motion::Gif), Some(Motion::Video)])
    {
        assert_eq!(d.status(), Status::Ready);
        assert_eq!(
            d.copy(CopyAction::Source, None).unwrap(),
            Payload::Text(d.source())
        );
        assert_eq!(
            d.copy(CopyAction::Original, None).unwrap(),
            Payload::Original {
                target: d.source(),
                motion: kind
            }
        );
        assert_eq!(
            d.copy(CopyAction::Frame, Some(&frame)).unwrap(),
            Payload::Png(img.clone())
        );
        assert_eq!(d.copy(CopyAction::Frame, None).is_err(), kind.is_some());
    }
    assert!(doc.lines().iter().any(|l| l.to_string().contains("01:05")));
    assert_ne!(doc.media()[2].viewer().unwrap().png().unwrap(), img);
}

#[test]
fn simultaneous_formula_and_mermaid_can_export_png_and_source() {
    let mut doc = Renderer::new(Mode::Kitty).render(
        "When $x=2$:\n\n$$y=x^2$$\n\n$$z=y+1$$\n\n~~~mermaid\nflowchart LR\n A --> B\n~~~",
        86,
        "",
    );
    let jobs = all(&doc);
    assert_eq!(
        jobs.iter().map(Request::kind).collect::<Vec<_>>(),
        vec![Kind::Inline, Kind::Display, Kind::Display, Kind::Mermaid]
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        for job in jobs {
            let done = job.render_measured(&[], |u| tx.send(u).unwrap());
            tx.send(done).unwrap();
        }
    });
    assert!(doc.apply(rx));
    worker.join().unwrap();
    for item in doc.media() {
        let Payload::Png(bytes) = item.copy(CopyAction::Original, None).unwrap() else {
            panic!()
        };
        assert!(bytes.starts_with(b"\x89PNG"));
        assert_eq!(
            item.copy(CopyAction::Source, None).unwrap(),
            Payload::Text(item.source())
        );
    }
    assert_eq!(
        doc.lines()
            .iter()
            .filter(|l| l.to_string().contains('╭'))
            .count(),
        2
    );
}

#[test]
fn duplicate_local_and_web_pictures_collapse_and_recover() {
    let bytes = pixels(16, 16, ImageFormat::Png);
    let mut d =
        Renderer::new(Mode::Kitty).render("[file](pic.png): ![](https://a.test/pic.png)", 90, "");
    let jobs = all(&d);
    assert_eq!(jobs.len(), 2);
    d.apply(jobs.iter().map(|r| r.render(&bytes)));
    assert!(d.media()[0].lines_in_row().is_some());
    assert!(d.media()[1].lines_in_row().is_none());
    d.invalidate(jobs[0].id());
    assert!(d.apply([all(&d)[0].failed("[Image not found]")]));
    assert!(d.media()[1].lines_in_row().is_some());
}

#[test]
fn viewer_pan_uses_the_visible_crop_in_subwindows() {
    let bytes = pixels(300, 200, ImageFormat::Png);
    for mode in [Mode::Kitty, Mode::Blocks, Mode::Tmux] {
        let mut view = Viewer::image(&bytes, mode).unwrap();
        let mut term = Terminal::new(TestBackend::new(28, 16)).unwrap();
        let mut draw = |view: &mut Viewer| {
            term.draw(|f| {
                view.canvas(f, Rect::new(3, 2, 18, 6), CellSize::default(), &mut vec![]);
            })
            .unwrap();
            image::load_from_memory(&view.png().unwrap())
                .unwrap()
                .into_rgb8()
        };
        view.adjust(Action::Actual);
        let old = draw(&mut view);
        assert_eq!(old.dimensions(), (144, 96));
        view.adjust(Action::Right);
        let new = draw(&mut view);
        assert!(new.get_pixel(0, 0).0[0] > old.get_pixel(0, 0).0[0]);
        view.adjust(Action::Fit);
        assert_eq!(draw(&mut view).dimensions(), (300, 200));
    }
}

#[test]
fn table_with_mixed_media_aligns_and_schedules_the_visible_rows_only() {
    let input = "| Frame | Movie | Calculation |\n|---|---|---|\n| ![](a.gif) | ![](b.mp4) | $x$ and $$y=2$$ |\n| ![](a.gif) | ![](a.jpg) | $y$ |\n\nAfter";
    let gif = pixels(42, 110, ImageFormat::Gif);
    let png = pixels(190, 52, ImageFormat::Png);
    for mode in [Mode::Blocks, Mode::Kitty, Mode::Tmux] {
        let mut doc = Renderer::new(mode).render(input, 86, "");
        let anchor = doc.anchor(row(&doc, "After"));
        let jobs = all(&doc);
        assert_eq!(jobs.len(), 6);
        assert_eq!(doc.media().len(), 7);
        assert!(doc.media().iter().all(|m| m.in_table()));
        assert!(
            doc.apply(jobs.iter().map(|r| r.render(match (r.kind(), r.motion()) {
                (_, Some(Motion::Gif)) => &gif,
                (Kind::Picture, _) => &png,
                _ => &[],
            })))
        );
        assert!(doc.media().iter().all(|d| d.status() == Status::Ready));
        assert!(all(&doc).is_empty());
        assert_eq!(doc.locate(anchor), row(&doc, "After"));
        for width in [86, 36, 120] {
            doc.resize(width);
            for y in 0..doc.height() {
                let expected = doc
                    .media()
                    .iter()
                    .filter(|m| m.lines_in_row().is_some_and(|rows| rows.contains(&y)))
                    .map(|m| m.id())
                    .collect::<std::collections::HashSet<_>>();
                assert_eq!(
                    doc.visible(y..y + 1)
                        .map(|m| m.id())
                        .collect::<std::collections::HashSet<_>>(),
                    expected
                );
            }
            assert_eq!(doc.visible(1..1).count(), 0);
            let mut term = Terminal::new(TestBackend::new(width, doc.height() as u16)).unwrap();
            let mut places = vec![];
            term.draw(|f| doc.paint(f, f.area(), 0, &mut places))
                .unwrap();
            assert_eq!(places.len(), if mode == Mode::Blocks { 0 } else { 7 });
        }
    }
}

#[test]
fn measurements_retain_original_pixels_and_restore_reference_after_a_failure() {
    let source = "![](a.png)\n\n![](b.png)\n\n![](a.png)";
    let mut doc = Renderer::new(Mode::Kitty).render(source, 70, "");
    let requests = all(&doc);
    let data = pixels(153, 76, ImageFormat::Png);
    let size = requests[0].header(Cursor::new(&data)).unwrap();
    assert!(doc.apply([size.clone()]));
    assert!(!doc.apply([size]));
    assert!(doc.apply([requests[1].render(b"invalid"), requests[0].render(&data)]));
    assert!(matches!(doc.media()[1].status(), Status::Failed(_)));
    assert_eq!(doc.media()[2].viewer().unwrap().png().unwrap(), data);
    assert!(doc.invalidate(requests[1].id()));
    let pending = all(&doc);
    assert_eq!(pending.len(), 1);
    assert_ne!(pending[0].id(), requests[1].id());
    assert!(doc.apply([pending[0].render(&data)]));
    assert!(doc.media().iter().all(|m| m.status() == Status::Ready));
}

#[test]
fn monochrome_keeps_image_detail_without_color_or_kitty_anchors() {
    let png = pixels(240, 140, ImageFormat::Png);
    let mut doc = Renderer::new(Mode::Mono).render("![](a.png)", 72, "");
    let request = all(&doc).pop().unwrap();
    assert!(doc.apply([request.render(&png)]));
    let mut viewer = Viewer::image(&png, Mode::Mono).unwrap();
    let mut term = Terminal::new(TestBackend::new(72, 24)).unwrap();
    for preview in [true, false] {
        let mut places = vec![];
        term.draw(|f| {
            if preview {
                viewer.canvas(f, f.area(), CellSize::default(), &mut places);
            } else {
                doc.paint(f, f.area(), 0, &mut places);
            }
        })
        .unwrap();
        let cells = &term.backend().buffer().content;
        assert!(places.is_empty());
        assert!(cells.iter().all(|c| c.fg == ratatui::style::Color::Reset
            && c.bg == ratatui::style::Color::Reset
            && c.symbol() != "▀"));
        assert!(cells.iter().any(|c| c.symbol() == "="));
        assert!(cells.iter().any(|c| c.symbol() == ":"));
    }
}

#[test]
fn failures_survive_reflow_and_are_shared_by_prose_cells_and_previews() {
    let source = "![](missing.png)\n\n![](bad.gif)\n\n| Left | Right |\n|-|-|\n|![](missing.png)|![](bad.gif)|";
    for mode in [Mode::Kitty, Mode::Tmux, Mode::Blocks, Mode::Mono] {
        let mut doc = Renderer::new(mode).render(source, 88, "");
        let jobs = all(&doc);
        assert_eq!(jobs.len(), 2);
        let missing = jobs[0].failed("[Image not found]");
        let invalid = jobs[1].render(b"broken");
        assert!(doc.apply([
            jobs[0].dimensions(23, 20).unwrap(),
            missing.clone(),
            invalid
        ]));
        for width in [88, 26, 100] {
            doc.resize(width);
            assert_eq!(doc.visible(0..doc.height()).count(), 4);
            assert!(all(&doc).is_empty());
            for (i, item) in doc.media().iter().enumerate() {
                let message = ["[Image not found]", "[Image decode failed]"][i % 2];
                assert_eq!(item.status(), Status::Failed(message));
                let lines = &doc.lines()[item.lines_in_row().unwrap()];
                assert!(lines.iter().all(|l| l.width() <= width.into()));
                if width > 26 {
                    assert!(lines.iter().any(|l| l.to_string().contains(message)));
                }
            }
        }
        assert!(doc.invalidate(jobs[0].id()));
        assert!(!doc.apply([missing]));
        let retry = all(&doc);
        assert_eq!(retry.len(), 1);
        assert!(doc.apply([retry[0].render(&pixels(8, 8, ImageFormat::Png))]));
        assert_eq!(doc.media()[0].status(), Status::Ready);
        assert_eq!(doc.media()[2].status(), Status::Ready);
        assert!(
            !doc.lines()
                .iter()
                .any(|l| l.to_string().contains("not found"))
        );
    }
}

#[test]
fn render_exceptions_are_not_reported_as_corrupt_input() {
    let mut doc = Renderer::new(Mode::Kitty).render("![](a.png)", 50, "");
    let update =
        all(&doc)[0].render_measured(&pixels(12, 10, ImageFormat::Png), |_| panic!("test"));
    assert!(doc.apply([update]));
    assert_eq!(doc.media()[0].status(), Status::Failed("[Render failed]"));
    assert!(
        doc.lines()
            .iter()
            .any(|l| l.to_string().contains("[Render failed]"))
    );
}

#[test]
fn cached_art_is_explicitly_rebound_and_stale_replies_stay_rejected() {
    let img = pixels(56, 48, ImageFormat::Png);
    let r = Renderer::new(Mode::Kitty);
    let mut doc = r.render("![](x.png)\n\n![](other.png)\n\n![](x.png)", 80, "/root");
    let req = all(&doc);
    let hit = req[0].render(&img).with_duration(3800);
    assert!(hit.cache_bytes().unwrap() >= img.len());
    assert!(
        req[0]
            .header(Cursor::new(&img))
            .unwrap()
            .reuse(&req[0])
            .is_none()
    );
    assert!(req[0].failed("missing").reuse(&req[0]).is_none());
    assert!(hit.reuse(&req[1]).is_none());
    let other_mode = Renderer::default().render("![](x.png)", 80, "/root");
    assert!(hit.reuse(&all(&other_mode)[0]).is_none());
    assert!(doc.apply([hit.clone()]));
    let rows = doc.height();
    doc.release(req[0].id());
    assert_eq!(doc.height(), rows);
    assert!(doc.media().iter().all(|d| d.status() == Status::Pending));
    assert!(doc.invalidate_many([req[0].id(), req[1].id(), req[0].id()]));
    assert!(!doc.apply([hit.clone()]));
    let target = all(&doc);
    let new = hit.reuse(&target[0]).unwrap();
    let mut preview = doc.media()[0].clone();
    assert!(preview.apply(&new));
    assert_eq!(preview.viewer().unwrap().dimensions(), (56, 48));
    assert_eq!(doc.media()[0].status(), Status::Pending);
    assert!(doc.apply([new]));
    assert_eq!(doc.media()[2].duration_ms(), Some(3800));
    assert_eq!(doc.height(), rows);
}

#[test]
fn base64_frame_and_gallery_preserve_original_png_and_downscale_when_required() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let png = pixels(120, 60, ImageFormat::Png);
    let data = STANDARD.encode(&png);
    for viewer in [
        Viewer::image_base64(data.clone(), Mode::Kitty).unwrap(),
        Viewer::frame_base64(data.clone(), Mode::Tmux, None).unwrap(),
    ] {
        assert_eq!(viewer.dimensions(), (120, 60));
        assert!(viewer.is_graphic());
        assert_eq!(viewer.png().unwrap(), png);
        assert!(viewer.bytes() >= data.len());
    }
    let small = Viewer::frame_base64(data.clone(), Mode::Tmux, Some(40)).unwrap();
    assert_eq!(small.dimensions(), (40, 20));
    assert!(
        !Viewer::frame_base64(data, Mode::Blocks, None)
            .unwrap()
            .is_graphic()
    );
    assert!(Viewer::frame_base64("AA==".repeat(8), Mode::Kitty, None).is_none());
}

#[test]
fn shrinking_a_picture_keeps_a_reader_inside_the_picture() {
    let mut doc = Renderer::new(Mode::Kitty).render(
        format!(
            "{}\n![](wide.png)\n\nAfter",
            "prior paragraph\n\n".repeat(20)
        ),
        90,
        "",
    );
    let old = doc.media()[0].lines_in_row().unwrap();
    let anchor = doc.anchor(old.start + 1);
    let job = all(&doc).pop().unwrap();
    assert!(doc.apply([job.dimensions(640, 10).unwrap()]));
    let new = doc.media()[0].lines_in_row().unwrap();
    assert!(new.len() < old.len());
    assert!(
        new.contains(&doc.locate(anchor)),
        "anchored at {}, expected {new:?}",
        doc.locate(anchor)
    );
}

#[test]
fn compact_history_can_gain_and_lose_media_during_revisions() {
    let source = "## Header\n\n**text** and \x60code\x60\n\n- item\n- second";
    let renderer = Renderer::new(Mode::Kitty);
    let mut doc = renderer.render(source, 80, "");
    doc.shrink_to_fit();
    assert_eq!(doc.lines(), renderer.render(source, 80, "").lines());
    assert_eq!(doc.visible(0..doc.height()).count(), 0);
    doc.append("\n\n![](file.png)");
    let job = all(&doc).pop().unwrap();
    doc.shrink_to_fit();
    assert!(doc.request(job.id()).is_some());
    doc.replace(source);
    assert!(doc.request(job.id()).is_none());
    assert!(!doc.apply([job.failed("[Image not found]")]));
    assert!(!doc.invalidate(job.id()));
    doc.release(job.id());
    doc.append("\n\n![](file.png)");
    assert_ne!(all(&doc)[0].id(), job.id());
}

#[test]
fn math_fence_control_spaces_at_line_ends_render_without_rewriting_source() {
    let formula = r"C_t =
\left(
g,\ I_0,\ \mathcal{R},\
\mathcal{H}_{0:t-2},\
p_{t-1},\
\mathcal{T}_{t-1}
\right)";
    let explicit = formula.replace("\\\n", "\\ \n");
    for mode in [Mode::Kitty, Mode::Tmux, Mode::Blocks] {
        let render = |src: &str| {
            let raw = format!("~~~math\n{src}\n~~~");
            let mut doc = Renderer::new(mode).render(&raw, 100, "");
            let requests = all(&doc);
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].kind(), Kind::Display);
            doc.apply(requests.iter().map(|r| r.render(&[])));
            assert_eq!(doc.source(), raw);
            doc
        };
        let doc = render(formula);
        let expected = render(&explicit);
        let item = &doc.media()[0];
        assert_eq!(
            item.copy(CopyAction::Source, None).unwrap(),
            Payload::Text(&format!("{formula}\n"))
        );
        assert_eq!(item.status(), Status::Ready);
        assert_eq!(doc.lines(), expected.lines());
        if mode != Mode::Blocks {
            let png = item.copy(CopyAction::Original, None).unwrap();
            assert!(matches!(png, Payload::Png(_)));
            assert_eq!(
                png,
                expected.media()[0]
                    .copy(CopyAction::Original, None)
                    .unwrap()
            );
        }
    }
}
