use pt_markdown::{CellSize, Document, Kind, Mode, Plugins, Renderer};
use ratatui::{backend::TestBackend, prelude::*};
use serde_json::json;

fn text(doc: &Document) -> String {
    doc.lines()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn incremental_revisions_match_fresh_layout_and_keep_live_work() {
    let renderer = Renderer::new(Mode::Kitty).with_preview_key("F1 m");
    let mut doc = renderer.render("", 72, "");
    for delta in [
        "[link][id]\n\n~~~python\n",
        "print(123)\n~~~\n\n",
        "~~~mermaid\nflowchart LR\n",
        " A --> B\n",
    ] {
        doc.append(delta);
        assert!(doc.media().is_empty());
        assert_eq!(doc.lines(), renderer.render(doc.source(), 72, "").lines());
    }
    doc.append_batch(["~~~", "\n\n[id]: https://example.org\n"]);
    let job = doc.pending(0..doc.height()).next().unwrap();
    assert_eq!(job.kind(), Kind::Mermaid);
    assert_eq!(&*doc.snippets()[0].source, "print(123)\n");
    doc.append("\n\n![demo](demo.gif)");
    assert_eq!(job.id(), doc.media()[0].id());
    assert!(text(&doc).contains("F1 m preview"));
    assert_eq!(doc.lines(), renderer.render(doc.source(), 72, "").lines());
    let image = doc.media()[1].id();
    doc.configure(
        renderer
            .clone()
            .with_preview_key("m")
            .with_plugins(Plugins::theme("tide")),
        72,
    );
    assert_eq!(image, doc.media()[1].id());
    assert!(!text(&doc).contains("F1 m"));
    doc.configure(
        renderer.with_cell_size(CellSize::new(10., 21.).unwrap()),
        71,
    );
    assert_eq!(image, doc.media()[1].id());
    doc.configure(Renderer::default(), 71);
    assert!(!doc.apply([job.failed("[Render failed]")]));
    assert_ne!(image, doc.media()[1].id());
    doc.replace("### Done");
    assert!(doc.media().is_empty() && doc.snippets().is_empty());
}

#[test]
fn templates_restore_original_and_never_interpret_inserted_markdown() {
    let extension = json!([{"id":"survey","markdown":{
        "renderers":{"tab":{"target":"table","split":"|","line":"$1\t$2","header":"Name\tValue"},
                     "bad":{"target":"render:tab","line":"$0"}},
        "fences":{"results":"render:tab","again":"render:bad","calc":"code:python"}
    }}]);
    let a = Renderer::default().with_plugins(Plugins::new(&extension, "tide"));
    let s = "~~~results\nA|![x](x.jpg)\nB|$1\n~~~\n\n~~~again\nA|B\n~~~\n\n~~~calc\nx=3\n~~~";
    let doc = a.render(s, 80, "");
    assert_eq!(doc.media().len(), 1);
    assert_eq!(doc.media()[0].kind(), Kind::Table);
    assert!(text(&doc).contains("Name") && text(&doc).contains("![x](x.jpg)"));
    assert!(text(&doc).contains("python"));
    assert_eq!(doc.snippets().len(), 3);
    assert_eq!(&*doc.snippets()[0].source, "A|![x](x.jpg)\nB|$1\n");
    assert_eq!(doc.pending(0..doc.height()).count(), 0);
    assert!(Renderer::default().render(s, 80, "").media().is_empty());
}

#[test]
fn concurrent_plugins_color_their_own_rectangles_and_leave_pixels_alone() {
    let threads=["#aabbcc","#115566"].map(|color|std::thread::spawn(move||{
        let manifests=json!([{"id":"x","theme":{"base":"tide","colors":{"h3":color}},
        "icons":{"code":{"foo":{"glyph":"!","color":"#00e5ff"},"bad":{"glyph":"\u{001b}]52;","color":color}}}}]);
        let plugins=Plugins::new(&manifests,"x");
        assert!(plugins.code_icon("bad").is_none());
        let doc=Renderer::default().with_plugins(plugins).render("### demo\n\n~~~foo\nxyz\n~~~",40,"");
        let mut term=Terminal::new(TestBackend::new(48,10)).unwrap();
        term.draw(|frame|doc.paint(frame,Rect::new(2,1,40,9),0,&mut vec![])).unwrap();
        let buffer=term.backend().buffer();
        assert_eq!(buffer[(1,1)].fg,Color::Reset);
        assert_eq!(buffer[(6,1)].fg,Color::from_u32(u32::from_str_radix(&color[1..],16).unwrap()));
        let icon=buffer.content.iter().find(|c| c.symbol()=="!").unwrap();
        assert_eq!(icon.fg,Color::from_u32(0x00e5ff));
    }));
    for t in threads {
        t.join().unwrap()
    }
}

#[test]
fn narrow_or_hidden_viewports_survive_unicode_and_incomplete_fences() {
    let source = "\u{feff}# 中🧑‍💻文\u{1b}[31m\n\n> [!NOTE]\n> 组合 e\u{301}\n\n| 中文 | $x$ |\n|---|---|\n| ![](p.png) | $$x=2$$ |\n\n~~~rs\nlet msg=\"测试\";\n";
    for mode in [Mode::Blocks, Mode::Kitty] {
        let mut doc = Renderer::new(mode).render(source, 1, "");
        for width in 0..48 {
            doc.resize(width);
            assert!(!text(&doc).contains('\u{1b}'));
            let mut term = Terminal::new(TestBackend::new(width.max(1), 15)).unwrap();
            term.draw(|f| doc.paint(f, Rect::new(0, 0, width, 15), 0, &mut vec![]))
                .unwrap();
        }
    }
}

#[test]
fn static_views_use_the_same_local_plugins_without_media_or_control_sequences() {
    let custom = Renderer::new(Mode::Kitty).with_plugins(Plugins::new(
        &json!([{"id":"demo","markdown":{"fences":{"data":"table","run":"code:rust"}},
            "icons":{"code":{"rust":{"glyph":"R","color":"#123456"}}}}]),
        "terminal",
    ));
    let source = "~~~data\nx\ty\na\tb\n~~~\n\n~~~run\nfn main() {}\n~~~";
    let text = custom.render_text(source, 60, "");
    assert_eq!(&text, custom.render(source, 60, "").lines());
    assert_eq!(text[0].to_string(), "x  │ y ");
    assert!(text.iter().any(|l| l.to_string().contains("R rust")));
    let plain = Renderer::default().render_text(source, 60, "");
    assert_ne!(plain, text);
    let link = custom.render_text("![demo](image.png)\x1b", 60, "");
    assert!(
        link.iter()
            .all(|line| !line.to_string().contains(['\x1b', '\u{10eeee}']))
    );
}

#[test]
fn host_semantic_colors_do_not_rewrite_graphics_or_other_cells() {
    let plugins = Plugins::new(
        &json!([{"id":"test","theme":{"base":"night","colors":{"h1":"#123456","success":"#00FF00"}}}]),
        "test",
    );
    let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
    let status = Color::Indexed(250);
    buf.content[0].set_fg(pt_markdown::theme::H1);
    buf.content[1].set_fg(status);
    buf.content[2]
        .set_symbol(pt_markdown::graphics::ANCHOR)
        .set_fg(status);
    buf.content[3]
        .set_symbol("▀")
        .set_fg(status)
        .set_bg(Color::Red);
    assert_eq!(plugins.base_theme(), "night");
    plugins.apply_cells_with(&mut buf.content, |fg| {
        if fg == status {
            plugins.color_override(pt_markdown::theme::GREEN, "")
        } else {
            None
        }
    });
    assert_eq!(buf.content[0].fg, Color::from_u32(0x123456));
    assert_eq!(buf.content[1].fg, Color::from_u32(0x00ff00));
    assert_eq!(buf.content[2].fg, status);
    assert_eq!(buf.content[3].fg, status);
}

#[test]
fn partial_multiline_code_and_reclaimed_frames_match_clean_renders() {
    let mut renderer = Renderer::new(Mode::Kitty);
    let mut doc = renderer.render("", 72, "");
    for delta in [
        "~~~rust\n",
        "let x=/* 未",
        "完成\n",
        "注释 */ 3;\nlet y=\"",
        "🌊\";",
        "\n~~~\n",
        "\n> ~~~rust\n> // hello\n> ~~~\n\n",
        "tail",
        "\n\n~~~diff\n+new\n-old\n~~~\n",
        "end",
    ] {
        doc.append(delta);
        assert_eq!(
            doc.lines(),
            renderer.render(doc.source(), 72, "").lines(),
            "{delta:?}"
        );
    }
    for source in [
        "~~~rust\nfn f(){}\n~~~",
        "prefix\n\n~~~rust\nfn f(){}\n~~~",
        "> ~~~rust\n> fn f(){}\n> ~~~",
        "~~~rust\nfn f(){}\n~~~",
    ] {
        doc.replace(source);
        assert_eq!(doc.lines(), renderer.render(source, 72, "").lines());
    }
    for width in [12, 4, 43, 72] {
        doc.resize(width);
        doc.append("\nmore");
        assert_eq!(
            doc.lines(),
            renderer.render(doc.source(), width, "").lines()
        );
    }
    renderer = renderer.with_plugins(Plugins::new(
        &json!([{"id":"rust","icons":{"code":{"rust":{"glyph":"X","color":"#abcdef"}}}}]),
        "terminal",
    ));
    doc.configure(renderer.clone(), 72);
    assert!(text(&doc).contains("X rust"));
    assert_eq!(doc.lines(), renderer.render(doc.source(), 72, "").lines());
}

#[test]
fn indented_streams_and_unfinished_fences_keep_parser_state_local() {
    let renderer = Renderer::default();
    let mut doc = renderer.render("", 54, "");
    for part in [
        "    let x = ",
        "1;\n",
        "    next\n",
        "\n",
        "~~~python\n",
        "s = '''abc\n",
        "\t",
        "def",
        "'''\n",
        "print(s)",
        "\n~~~",
    ] {
        doc.append(part);
        assert_eq!(doc.lines(), renderer.render(doc.source(), 54, "").lines());
    }
}
