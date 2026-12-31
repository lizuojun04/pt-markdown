use pt_render::{Document, Mode, Renderer};
fn sources(doc: &Document) -> Vec<&str> {
    doc.blocks()
        .iter()
        .map(|b| &doc.source()[b.bytes.clone()])
        .collect()
}
fn verify(doc: &Document) {
    let mut row = 0;
    for block in doc.blocks() {
        assert!(row <= block.lines.start && !block.lines.is_empty());
        assert!(
            doc.lines()[row..block.lines.start]
                .iter()
                .all(|line| line.spans.is_empty())
        );
        row = block.lines.end;
    }
    assert!(doc.lines()[row..].iter().all(|line| line.spans.is_empty()));
}
#[test]
fn mapping_preserves_source_and_layout_after_normalization() {
    let source = [
        "# 中文标题",
        "  **强** ==高亮== $HOME \\(x\\)  \n下一行",
        "- one\n  - item\n- two",
        "> [!TIP] 提示\n> 用法\n>\n> ~~~sh\n> echo ok\n> ~~~",
        "|a|b|\n|-|-|\n|1|2|",
        "---",
        "~~~rs\nfn main() {}\n~~~",
        "尾部",
    ];
    for newline in ["\n", "\r\n"] {
        let parts = source.map(|s| s.replace('\n', newline));
        let raw = format!("\u{feff}{}{}", parts.join(&newline.repeat(2)), newline);
        let renderer = Renderer::default();
        let mut doc = renderer.render(&raw, 64, "");
        assert!(doc.blocks().is_empty());
        doc.configure(renderer.clone().with_block_map(), 64);
        for width in [64, 18, 91] {
            doc.resize(width);
            assert_eq!(doc.lines(), renderer.render(&raw, width, "").lines());
            assert_eq!(sources(&doc), parts);
            verify(&doc);
            let code = &doc.snippets()[0];
            assert!(doc.blocks()[3].lines.contains(&code.lines.start));
            assert_eq!(doc.blocks()[6].lines, doc.snippets()[1].lines);
        }
    }
}
#[test]
fn mapping_survives_streaming_media_and_shared_formula_frames() {
    let mut doc =
        Renderer::new(Mode::Kitty)
            .with_block_map()
            .render("A\n\n![](lake.png)\n\nB", 82, "");
    let request = doc.pending(0..doc.height()).next().unwrap();
    let before = doc.blocks()[2].lines.start;
    let mut bytes = std::io::Cursor::new(vec![]);
    image::RgbImage::new(40, 12)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    assert!(doc.apply([request.render(bytes.get_ref())]));
    assert!(doc.blocks()[2].lines.start < before);
    verify(&doc);
    doc.append("\n\n$$x$$\n\n$$y$$\n\nlast");
    assert_eq!(
        sources(&doc),
        ["A", "![](lake.png)", "B", "$$x$$\n\n$$y$$", "last"]
    );
    verify(&doc);
    doc.replace("Hello\n\n<html><body><b>hi</b></body></html>\n\nAfter");
    assert_eq!(
        sources(&doc),
        ["Hello", "<html><body><b>hi</b></body></html>", "After"]
    );
    verify(&doc);
}

#[test]
fn block_map_matches_whole_document_layout_even_mid_stream() {
    let raw = "## Heading\n\n[a][ref] and <strong>inline</strong>\n\n    indented\n    code\n\n> [!NOTE]\n> hi\n\n[ref]: ./file.md\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n~~~js\nlet x = 1;\n~~~\n";
    let mut doc = Renderer::default().with_block_map().render("", 30, "");
    let mut baseline = Renderer::default().render("", 30, "");
    for chunk in raw.split_inclusive('\n') {
        doc.append(chunk);
        baseline.append(chunk);
        assert_eq!(doc.lines(), baseline.lines());
        verify(&doc);
        for pair in doc.blocks().windows(2) {
            assert!(pair[0].bytes.end <= pair[1].bytes.start);
        }
    }
    assert_eq!(sources(&doc)[2], "    indented\n    code");
    assert_eq!(sources(&doc).len(), 6);
}

#[test]
fn multiline_display_math_shares_a_frame_in_either_order() {
    let matrix = r"$$
A=\begin{pmatrix}
1&2&3\\
4&5&6\\
7&8&9
\end{pmatrix}
$$";
    let normal = r"$$
f(x)=\frac{1}{\sigma\sqrt{2\pi}}e^{-\frac{(x-\mu)^2}{2\sigma^2}}
$$";
    let integral = r"$$
\int_{-\infty}^{+\infty}e^{-x^2}\,dx=\sqrt{\pi}
$$";
    for parts in [[normal, integral, matrix], [matrix, integral, normal]] {
        let raw = parts.join("\n\n");
        let mut doc = Renderer::new(Mode::Kitty)
            .with_block_map()
            .render(&raw, 82, "");
        let jobs: Vec<_> = doc.pending(0..doc.height()).collect();
        assert_eq!(jobs.len(), 3);
        for job in jobs.into_iter().rev() {
            assert!(doc.apply([job.render(&[])]));
        }
        for width in [82, 32, 108] {
            doc.resize(width);
            assert_eq!(sources(&doc), [raw.as_str()]);
            let lines = doc.lines();
            assert_eq!(
                lines.iter().filter(|l| l.to_string().contains('╭')).count(),
                1
            );
            assert_eq!(
                lines.iter().filter(|l| l.to_string().contains('╰')).count(),
                1
            );
            let mut top = doc.blocks()[0].lines.start + 1;
            for (item, source) in doc.media().iter().zip(parts) {
                assert_eq!(item.source().trim(), source[2..source.len() - 2].trim());
                let area = item.lines_in_row().unwrap();
                assert_eq!(area.start, top);
                top = area.end + 1;
            }
            assert_eq!(doc.blocks()[0].lines.end, top);
        }
    }
}
