use pt_render::{Document, Embed, Format, Kind, Mode, Presentation, Renderer};
fn text(d: &Document) -> String {
    d.lines()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}
fn renderer() -> Renderer {
    Renderer::new(Mode::Kitty).with_preview_key("m")
}

#[test]
fn ordinary_and_structured_code_defer_rich_parsing_until_preview() {
    for (lang, src, fmt) in [
        ("html", "<h1>Title</h1>", Some(Format::Html)),
        ("json", r#"{"root":[1,2]}"#, Some(Format::Json)),
        ("yaml", "root: [1, 2]", Some(Format::Yaml)),
        ("toml", "[root]\nname = \"test\"", Some(Format::Toml)),
        ("python", "print('Hi')", None),
    ] {
        let raw = format!("~~~{lang}\n{src}\n~~~");
        let mut doc = renderer().render(&raw, 80, "");
        assert!(doc.media().is_empty());
        let item = doc.embeds()[0].clone();
        assert!(
            item == Embed::fence(raw.as_str().into(), 0..raw.len()).unwrap(),
            "{lang} {:?}",
            item.source()
        );
        assert_eq!(item.presentation(), Presentation::Source);
        assert_eq!(item.source(), format!("{src}\n"));
        assert!(text(&doc).contains(src.lines().next().unwrap()));
        assert_eq!(item.format(), fmt);
        assert!(!item.parsed());
        assert!(
            item.source_lines()
                .iter()
                .flat_map(|l| &l.spans)
                .filter_map(|s| s.style.fg)
                .collect::<std::collections::HashSet<_>>()
                .len()
                > 1,
            "{lang} missing highlights"
        );
        if let Some(full) = item.open(&renderer(), 50, "/tmp") {
            assert!(item.parsed());
            if fmt == Some(Format::Html) {
                assert!(text(&full).contains("# Title"))
            } else {
                assert!(text(&full).contains("└─ root"), "{}", text(&full))
            }
        } else {
            assert!(fmt.is_none())
        }
        doc.resize(12);
        assert_eq!(doc.embeds()[0].parsed(), fmt.is_some());
        assert_eq!(doc.embeds()[0].lines, doc.snippets()[0].lines);
    }
}
#[test]
fn tables_are_compact_reusable_and_keep_tsv_and_quoted_fields() {
    for (lang, sep) in [("csv", ","), ("tsv", "\t")] {
        let rows = (0..10000)
            .map(|i| format!("{i}{sep}\"item{sep}{i}\"\n"))
            .collect::<String>();
        let body = format!("id{sep}name\n{rows}");
        let raw = format!("~~~{lang}\n{body}~~~");
        let doc = renderer().render(&raw, 64, "");
        let item = &doc.embeds()[0];
        assert_eq!(item.presentation(), Presentation::Table);
        assert!(item.parsed());
        assert!(item == &Embed::fence(raw.as_str().into(), 0..raw.len()).unwrap());
        assert_eq!(item.source(), body);
        assert_eq!(&*doc.snippets()[0].source, body);
        assert!(doc.height() < 22);
        assert!(text(&doc).contains("10000 rows"), "{}", text(&doc));
        let mut full = item.open(&renderer(), 54, "").unwrap();
        assert_eq!(full.table().unwrap().rows(), 10000);
        assert_eq!(item.source().as_ptr(), full.source().as_ptr());
        full.append(&format!("new{sep}new\n"));
        assert_eq!(full.table().unwrap().rows(), 10001);
        assert_eq!(item.source(), body);
        full.resize(8);
        assert_eq!(full.table_cell(9999, 1).unwrap(), format!("item{sep}9999"));
        assert!(
            full.table_window(
                pt_render::TablePosition {
                    row: 9999,
                    ..Default::default()
                },
                5
            )
            .unwrap()
            .lines
            .len()
                <= 5
        );
    }
}

#[test]
fn streamed_fences_change_only_when_closed_and_keep_source_on_failure() {
    for lang in [
        "html", "json", "yaml", "toml", "csv", "tsv", "svg", "math", "mermaid", "python",
    ] {
        let raw = format!("~~~{lang}\na,b\nc,d\n");
        let mut doc = renderer().render(&raw, 55, "");
        assert!(doc.embeds().is_empty() && doc.media().is_empty());
        assert!(Embed::fence(raw.as_str().into(), 0..raw.len()).is_none());
        doc.append("~~~");
        assert_eq!(doc.embeds().len() + doc.media().len(), 1, "{lang}");
        let complete = renderer().render(format!("{raw}~~~"), 55, "");
        assert_eq!(text(&doc), text(&complete), "{lang}");
    }
    let bad = renderer().render("~~~json\n{bad:\n~~~", 60, "");
    let full = bad.embeds()[0].open(&renderer(), 60, "").unwrap();
    assert!(full.diagnostic().is_some());
    assert!(text(&full).contains("{bad:"));
}

#[test]
fn raw_html_in_markdown_keeps_semantics_anchors_and_literal_pre() {
    let raw = "<!DOCTYPE html>\n<html><body>\n<p>First</p>\n\n    <section id='contact'><h2>Contact</h2><button>Send</button></section>\n<script>bad()</script></body></html>";
    let mut doc = renderer().render(raw, 50, "");
    for w in [36, 80] {
        doc.resize(w);
        assert_eq!(doc.embeds()[0].source(), raw);
        assert_eq!(doc.embeds()[0].presentation(), Presentation::Html);
        assert!(!text(&doc).contains("bad()"));
        assert!(text(&doc).contains("[ Send ]"));
        let row = doc.fragment("#contact").unwrap();
        assert!(doc.lines()[row].to_string().contains("Contact"));
    }
    let md = "before <strong>red</strong> and <a id='codex'></a>after\n\n<pre><code class='language-mermaid'>graph LR;A--&gt;B</code></pre>\n\n~~~html\n<img src='test.png'>\n~~~";
    let doc = renderer().render(md, 64, "");
    assert!(
        text(&doc).contains("before red and after"),
        "{}",
        text(&doc)
    );
    assert_eq!(doc.fragment("codex"), Some(0));
    assert_eq!(doc.embeds().len(), 4);
    assert!(doc.media().is_empty());
    assert_eq!(
        doc.embeds()[3].open(&renderer(), 64, "").unwrap().media()[0].source(),
        "test.png"
    );
}

#[test]
fn source_order_survives_reflow_nested_quotes_and_inline_html() {
    let md = "Intro <span>**hi** [name](abc)</span> after\n\n> [!NOTE]\n> comment\n>\n> ~~~json\n> [42]\n> ~~~\n\n~~~csv\nid,x\n1,2\n~~~";
    let mut d = renderer().render(md, 60, "");
    for w in [55, 19, 84] {
        d.resize(w);
        assert_eq!(d.embeds().len(), 3);
        for (item, needle) in d.embeds().iter().zip(["hi", "[42]", "id"]) {
            assert!(
                d.lines()[item.lines.clone()]
                    .iter()
                    .any(|l| l.to_string().contains(needle)),
                "{needle} {:?}\n{}",
                item.lines,
                text(&d)
            );
        }
    }
}
#[test]
fn graphics_stay_single_media_targets() {
    let doc=renderer().render("~~~svg\n<svg width='40' height='40'/>\n~~~\n\n~~~mermaid\ngraph TD;A-->B\n~~~\n\n~~~math\ny=x^2\n~~~",60,"");
    assert!(doc.embeds().is_empty());
    assert_eq!(
        doc.media().iter().map(|d| d.kind()).collect::<Vec<_>>(),
        [Kind::Svg, Kind::Mermaid, Kind::Display]
    );
    assert!(doc.media().iter().all(|d| d.lines_in_row().is_some()));
}
#[test]
fn an_html_page_between_markdown_paragraphs_and_the_same_page_inside_a_fence() {
    let page = "<!DOCTYPE html>\n<html><head><title>Hidden</title></head>\n<body>\n\n    <section><button>Send</button></section></body></html>";
    let raw = format!("# Read\n\n{page}\n\n~~~html\n{page}\n~~~\n\n## Edit");
    let index = pt_render::markdown::Index::new(&raw);
    assert_eq!(index.blocks.len(), 4);
    assert_eq!(index.headings.len(), 2);
    assert_eq!(&raw[index.blocks[1].clone()], page);
    let doc = renderer().render(&raw, 80, "");
    assert_eq!(doc.embeds().len(), 2);
    assert_eq!(doc.embeds()[0].source(), page);
    let output = text(&doc);
    assert!(
        output.contains("[ Send ]") && output.contains("## Edit"),
        "{output}"
    );
    assert_eq!(output.matches("Hidden").count(), 1);
}
#[test]
fn real_mark_is_previewable_and_prose_highlights_do_not_become_code() {
    let doc = renderer().render(
        "==word== and <mark>real</mark> or <code>==literal==</code>",
        64,
        "",
    );
    assert_eq!(doc.embeds().len(), 2);
    assert_eq!(doc.embeds()[0].source(), "<mark>real</mark>");
    assert_eq!(doc.embeds()[1].source(), "<code>==literal==</code>");
    assert_eq!(text(&doc), "word and real or ==literal==");
}
