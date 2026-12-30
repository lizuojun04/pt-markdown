use pt_render::{
    Adapter, Content, Document, Format, Kind, Mode, Plugins, Renderer, Status,
    clipboard::{CopyAction, Payload},
    format::{Event, Section, Tag, TagEnd},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn text(page: &Document) -> String {
    page.lines()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn detect_extensions_is_explicit_and_case_insensitive() {
    for (name, format) in [
        ("file.MD", Format::Markdown),
        ("x.html", Format::Html),
        ("x.HTM", Format::Html),
        ("a.csv", Format::Csv),
        ("a.tsv", Format::Tsv),
        ("a.json", Format::Json),
        ("a.yaml", Format::Yaml),
        ("a.YML", Format::Yaml),
        ("a.toml", Format::Toml),
        ("a.mmd", Format::Mermaid),
        ("a.mermaid", Format::Mermaid),
        ("a.SVG", Format::Svg),
    ] {
        assert_eq!(Format::from_path(name), Some(format));
    }
    for name in ["notes", "a.svg.exe"] {
        assert_eq!(Format::from_path(name), None);
    }
}

#[test]
fn markdown_stays_on_the_original_path() {
    let renderer = Renderer::default();
    let source = "## Header\n\n> [!TIP]\n> **样本**\n\n~~~html\n<form>Page</form>\n~~~\n\n~~~json\n{\"a\":1}\n~~~\n\n$x^2$";
    let old = renderer.render(source, 60, "");
    let new = renderer.render_as(Format::Markdown, source, 60, "");
    assert_eq!(old.lines(), new.lines());
    assert_eq!(new.snippets().len(), 2);
    assert!(text(&new).contains("<form>Page</form>"));
    assert_eq!(new.media()[0].kind(), Kind::Inline);
}

#[test]
fn html_indentation_blank_lines_and_empty_anchors_are_structural() {
    let source = r##"<!DOCTYPE html>
<html lang="en"><head><title>Secret</title><style>hide</style></head>
<body><header><h1>Welcome</h1>
<nav><ul><li><a href="#about">About</a></li><li><a href="#contact">Contact</a></li></ul></nav></header>
    <section id="about">
        <h2>About HTML</h2>
        <p>HTML stands for <strong>HyperText Markup Language</strong>, which
           gives structure to web pages.</p>
        <img src="https://example.org/logo.png" alt="Browser logo" width="150">
    </section>

    <section id="contact">
      <h2>Contact</h2>
      <form>
        <label>Email:</label> <input type="email" placeholder="mail">
        <input type="password" value="Secret"> <input type="hidden" value="Secret">
        <button>Send</button>
      </form>
    </section>
    <script>Secret</script><p hidden>Secret</p>
    <a id="codex"></a>
    <h3>Codex</h3><a name="旧"></a><p>next</p>
</body></html>"##;
    let mut page = Renderer::new(Mode::Kitty).render_as(Format::Html, source, 80, "");
    let html = text(&page);
    assert!(!html.contains("Secret"), "{html}");
    assert!(!html.contains("<section"));
    for expected in [
        "# Welcome",
        "About (#about)",
        "Language, which gives",
        "Browser logo",
        "Email: [ mail ]",
        "[ Send ]",
    ] {
        assert!(html.contains(expected), "{expected}: {html}");
    }
    assert!(page.snippets().is_empty());
    assert_eq!(page.media()[0].source(), "https://example.org/logo.png");
    let check = |page: &Document| {
        for (name, label) in [
            ("about", "## About HTML"),
            ("#contact", "## Contact"),
            ("codex", "### Codex"),
            ("#%E6%97%A7", "next"),
        ] {
            assert_eq!(
                page.lines()[page.fragment(name).unwrap()].to_string(),
                label
            );
        }
    };
    check(&page);
    let old = page.fragment("contact").unwrap();
    let request = page.pending(0..page.height()).next().unwrap();
    page.apply([request.dimensions(200, 10).unwrap()]);
    check(&page);
    assert_ne!(old, page.fragment("#contact").unwrap());
    page.resize(21);
    check(&page);
    page.apply([request.failed("[offline]")]);
    check(&page);
    page.replace("<h2>Replaced</h2>");
    assert!(page.fragment("codex").is_none());
    assert!(page.media().is_empty());
}

#[test]
fn html_never_executes_text_as_markup_or_markdown() {
    let mut page=Renderer::default().render_as(Format::Html,r#"
    <p>**literal** &amp; &lt;em&gt; $n$ &#27; [test](no.png)</p>
    <blockquote>note<br>continued</blockquote>
    <table><tr><th>地点</th><th>图像</th></tr><tr><td>森林<br>溪水</td><td><img src="lake.png"></td></tr></table>
    <pre><code class="language-mermaid">flowchart LR
A --&gt; B</code></pre>
    <pre><code class="language-rust">let a = 2;</code></pre>"#,66,"");
    let body = text(&page);
    assert!(body.contains("**literal** & <em> $n$"));
    assert!(!body.contains('\u{1b}'));
    for word in ["note", "continued", "森林", "溪水", "let a = 2;"] {
        assert!(body.contains(word), "{word}: {body}");
    }
    assert_eq!(page.media().len(), 1);
    assert!(page.media()[0].in_table());
    assert_eq!(page.snippets().len(), 2);
    assert_eq!(&*page.snippets()[0].source, "flowchart LR\nA --> B");
    for width in [15, 100, 32, 66] {
        page.resize(width);
        assert_eq!(page.snippets().len(), 2);
    }
    assert_eq!(body, text(&page));
}

#[test]
fn csv_and_tsv_preserve_fields_and_use_headers_at_narrow_widths() {
    for (format, delimiter) in [(Format::Csv, ','), (Format::Tsv, '\t')] {
        let source="\u{feff}名称|数值|备注\r\n甲|2|\"a|b\"\r\n乙|10|\"第一行\r\n第二行 \"\"ok\"\"\"\r\n丙||\r\n".replace('|',&delimiter.to_string());
        let mut page = Renderer::default().render_as(format, &source, 60, "");
        assert_eq!(source, page.source());
        let body = text(&page);
        assert!(
            body.contains(if delimiter == ',' { "a,b" } else { "a    b" }),
            "{body}"
        );
        assert!(body.contains("第二行 \"ok\""));
        assert!(!body.contains(['\r', '\u{feff}']));
        let data = body
            .lines()
            .filter(|line| line.contains(['甲', '乙']))
            .collect::<Vec<_>>();
        assert_eq!(data[0].find("2 ").unwrap(), data[1].find("0 ").unwrap());
        page.resize(13);
        assert!(page.table().unwrap().scrollable());
        assert!(text(&page).contains("名称"));
        assert!(!text(&page).contains("Row 1"));
        assert_eq!(
            page.table_cell(1, 2).as_deref(),
            Some("第一行\r\n第二行 \"ok\"")
        );
        assert!(page.lines().iter().all(|line| line.width() <= 13));
        page.resize(60);
        assert_eq!(text(&page), body);
    }
}

#[test]
fn trees_keep_key_order_types_and_yaml_references() {
    let renderer = Renderer::default();
    let page = renderer.render_as(
        Format::Json,
        r#"{"z":12345678901234567890123456789,"a":[false,null,"false","line\nbreak\u001b"]}"#,
        78,
        "",
    );
    let body = text(&page);
    assert!(body.find("z  ").unwrap() < body.find("a  ").unwrap());
    for word in [
        "12345678901234567890123456789",
        "false",
        "null",
        "\"false\"",
        "line\\nbreak\\u001b",
    ] {
        assert!(body.contains(word), "{body}");
    }
    let yaml = renderer.render_as(
        Format::Yaml,
        "---\n名称: &station 湖畔\n引用: *station\n---\nname: 'true'\nb: false\n",
        48,
        "",
    );
    let out = text(&yaml);
    for word in [
        "Document 1",
        "&station",
        "*station",
        "Document 2",
        "\"true\"",
        "false",
    ] {
        assert!(out.contains(word), "{out}");
    }
    let toml = renderer.render_as(
        Format::Toml,
        "start = 2026-01-01\n[[station]]\nname = '湖畔'\n",
        60,
        "",
    );
    assert!(text(&toml).contains("2026-01-01"));
    assert!(text(&toml).contains("[0]"));
}

#[test]
fn invalid_documents_show_source_and_recover_on_revision() {
    let mut page = Renderer::default().render_as(Format::Json, r#"{"x":1}"#, 40, "");
    page.replace(r#"{"new":"#);
    assert!(page.diagnostic().is_some());
    assert!(text(&page).contains(r#"{"new":"#));
    page.append_batch(["true", "}"]);
    assert!(page.diagnostic().is_none());
    assert!(text(&page).contains("true"));
    for (format, source) in [(Format::Yaml, "x: [a"), (Format::Toml, "[missing")] {
        let doc = Renderer::default().render_as(format, source, 40, "");
        assert!(doc.diagnostic().is_some());
        assert!(text(&doc).contains(source));
    }
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><circle fill="red" cx="40" cy="25" r="20"/></svg>"#;

#[test]
fn standalone_graphics_share_the_media_lifecycle() {
    for mode in [Mode::Kitty, Mode::Blocks] {
        for (format, kind, source) in [
            (Format::Svg, Kind::Svg, SVG),
            (Format::Mermaid, Kind::Mermaid, "flowchart LR\nA --> B\n"),
        ] {
            let mut page = Renderer::new(mode).render_as(format, source, 70, "");
            let job = page.pending(0..page.height()).next().unwrap();
            assert_eq!(job.source(), source);
            assert_eq!(job.kind(), kind);
            assert!(page.apply([job.render(&[])]));
            page.resize(50);
            let item = &page.media()[0];
            assert_eq!(item.status(), Status::Ready);
            assert_eq!(item.id(), job.id());
            assert_eq!(
                item.copy(CopyAction::Source, None).unwrap(),
                Payload::Text(source)
            );
            if kind == Kind::Svg {
                let Payload::Png(bytes) = item.copy(CopyAction::Original, None).unwrap() else {
                    panic!()
                };
                assert!(image::load_from_memory(&bytes).is_ok());
            }
            assert!(page.pending(0..page.height()).next().is_none());
            assert_eq!(&*page.snippets()[0].source, source);
        }
    }
}

#[test]
fn svg_invalid_input_and_stale_jobs() {
    let mut doc = Renderer::new(Mode::Kitty).render_as(Format::Svg, SVG, 50, "");
    let stale = doc.media()[0].request().render(&[]);
    doc.replace("<svg");
    assert!(!doc.apply([stale]));
    assert!(doc.apply([doc.media()[0].request().render(&[])]));
    assert_eq!(
        doc.media()[0].status(),
        Status::Failed("[SVG decode failed]")
    );
}

#[test]
fn adapter_output_survives_reflow_without_reparsing() {
    struct Example(Arc<AtomicUsize>);
    impl Adapter for Example {
        fn name(&self) -> &'static str {
            "custom"
        }
        fn parse(&self, s: &str) -> Result<Content, String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Content::Sections(vec![Section {
                anchors: vec!["custom".into()],
                events: vec![
                    Event::Start(Tag::Paragraph),
                    Event::Text(s.to_string().into()),
                    Event::End(TagEnd::Paragraph),
                ],
            }]))
        }
    }
    let count = Arc::new(AtomicUsize::new(0));
    let renderer = Renderer::default();
    let mut doc = renderer.render_as(Example(count.clone()), "hello", 10, "");
    doc.resize(90);
    doc.configure(renderer.with_plugins(Plugins::theme("tide")), 60);
    assert_eq!(count.load(Ordering::Relaxed), 1);
    doc.append("!");
    assert_eq!(count.load(Ordering::Relaxed), 2);
    assert_eq!(text(&doc), "hello!");
}

#[test]
fn example_files_reflow_in_narrow_viewports_and_never_emit_terminal_controls() {
    use ratatui::{Terminal, backend::TestBackend};
    let renderer = Renderer::new(Mode::Blocks).with_plugins(Plugins::theme("tide"));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/documents");
    for file in root.read_dir().unwrap() {
        let path = file.unwrap().path();
        let source = std::fs::read_to_string(&path).unwrap();
        let mut page = renderer.render_as(Format::from_path(&path).unwrap(), source, 72, "");
        assert_eq!(page.diagnostic(), None, "{path:?}");
        let requests = page
            .pending(0..page.height())
            .map(|req| req.render(include_bytes!("../examples/documents/morning.svg")))
            .collect::<Vec<_>>();
        page.apply(requests);
        assert!(page.media().iter().all(|d| d.status() == Status::Ready));
        let before = text(&page);
        for width in [0, 1, 2, 5, 7, 16, 28, 40, 72] {
            page.resize(width);
            let mut terminal = Terminal::new(TestBackend::new(width.max(1), 12)).unwrap();
            terminal
                .draw(|frame| page.paint(frame, frame.area(), 0, &mut vec![]))
                .unwrap();
            assert!(
                page.lines()
                    .iter()
                    .flat_map(|l| &l.spans)
                    .all(|s| !s.content.chars().any(char::is_control)),
                "{path:?} at {width}"
            );
            if width >= 7 {
                assert!(
                    page.lines().iter().all(|l| l.width() <= width as usize),
                    "{path:?} at {width}: {:?}",
                    page.lines()
                        .iter()
                        .find(|l| l.width() > width as usize)
                        .map(ToString::to_string)
                );
            }
        }
        assert_eq!(before, text(&page), "{path:?}");
    }
}

#[test]
fn html_tables_lists_and_form_controls_never_produce_scripts_or_false_images() {
    let input = r#"<header>Intro</header><script>hidden</script>
      <section style="display: none"><img src="false.png"></section>
      <p>Sample <strong>R&amp;D</strong> <i>today</i>.</p>
      <ol start="3"><li>outer<ul><li>nested</li></ul></li><li>another</li></ol>
      <table><thead><tr><th>A</th><th>B</th></tr></thead>
      <tbody><tr><td>1</td><td>2</td></tr></tbody></table>
      <form><input type="checkbox" checked> Record
      <select><option>A</option><option selected>B</option></select></form>"#;
    let page = Renderer::default().render_as(Format::Html, input, 80, "");
    let out = text(&page);
    for word in [
        "Sample R&D today.",
        "3. outer",
        "nested",
        "4. another",
        "│",
        "[x] Record",
        "[ B ]",
    ] {
        assert!(out.contains(word), "{word}: {out}");
    }
    assert!(page.media().is_empty());
    assert!(!out.contains("hidden"));
}

#[test]
fn yaml_keeps_quoted_literals_and_anchor_names_across_documents() {
    let input = "name: 'value &key'\na: &first 1\nb: *first\n---\na: &second 2\nb: *second\n";
    let page = Renderer::default().render_as(Format::Yaml, input, 50, "");
    let out = text(&page);
    for word in ["&key", "&first", "*first", "&second", "*second"] {
        assert!(out.contains(word), "{word}: {out}");
    }
}
