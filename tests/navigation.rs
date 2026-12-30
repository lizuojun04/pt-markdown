use pt_render::{
    Renderer,
    markdown::Index,
    navigation::{Catalog, Kind, Target, line_range, target},
};
use ratatui::style::Modifier;

#[test]
fn names_are_global_across_sections_and_ignore_examples() {
    let src = "# First: *A* — B! \n\n## 中文 **标题**\n\n中文 标题\n--------\n\n# 中文 标题-1\n\n###### Details {#Exact}\n\n~~~html\n<a id='fake'></a>\n~~~\n\n<a id='target' name='old'></a>\n\n<div id='outer'><h3 id='info'>A &amp; B</h3><h4>Nested</h4><span hidden id='no'>hide</span></div>\n";
    let idx = Index::new(src);
    let nav = Catalog::markdown(src, &idx);
    let ids = nav
        .entries()
        .iter()
        .map(|x| x.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "first-a--b",
            "中文-标题",
            "中文-标题-1",
            "中文-标题-1-1",
            "Exact",
            "target",
            "old",
            "outer",
            "info",
            "nested"
        ]
    );
    assert_eq!(nav.entries()[8].kind, Kind::Heading(3));
    assert_eq!(nav.entries()[8].title, "A & B");
    assert_eq!(nav.entries()[5].line, 16);
    let doc = Renderer::default().render(src, 35, "");
    assert!(doc.fragment("#Exact").is_some());
    assert!(doc.fragment("#%E4%B8%AD%E6%96%87-标题-1").is_some());
    assert!(!doc.lines().iter().any(|l| l.to_string().contains("{#")));
}

#[test]
fn every_visible_link_survives_wrapping_table_layout_and_replacement() {
    let src = "预览 [**Alpha**](#hello) 和 <a href='#other'>Bravo</a>\n\n> - [Charlie][ref]\n\n| key | value |\n| --- | --- |\n| 表格 | [Delta](./path.md#L8) |\n\n~~~md\n[Fake](#fake)\n~~~\n\n[ref]: https://example.com/path";
    let mut doc = Renderer::default().render(src, 84, "");
    for width in [84, 28, 18, 88] {
        doc.resize(width);
        let links = doc.links(0..doc.height());
        for (name, dest) in [
            ("Alpha", "#hello"),
            ("Bravo", "#other"),
            ("Charlie", "https://example.com/path"),
            ("Delta", "./path.md#L8"),
        ] {
            let first = links
                .iter()
                .find(|l| l.target.as_ref() == dest)
                .unwrap_or_else(|| panic!("missing {name}: {links:?} at {width}"));
            let text = doc.lines()[first.row].to_string();
            let start = text.find(name.chars().next().unwrap()).unwrap();
            assert_eq!(
                first.column,
                unicode_width::UnicodeWidthStr::width(&text[..start]),
                "{text:?}"
            );
            assert!(
                doc.links(first.row..first.row + 1)
                    .iter()
                    .any(|l| l.id == first.id)
            );
        }
        assert!(links.iter().all(|l| !l.target.contains("fake")));
        assert!(
            !doc.lines()
                .iter()
                .flat_map(|l| &l.spans)
                .any(|s| s.style.add_modifier.contains(Modifier::RAPID_BLINK))
        );
    }
    doc.replace("nothing");
    assert!(doc.links(0..usize::MAX).is_empty());
}
#[test]
fn split_notes_keep_numbers_and_repeated_sources() {
    let src = "See [^one] then [^two] and [^one].\n\n[^two]: Later\n\n[^one]: First";
    let idx = Index::new(src);
    let nav = Catalog::markdown(src, &idx);
    assert_eq!(nav.find("fn-one"), nav.find("fn-1"));
    assert!(nav.find("fnref-1-2").is_some());
    let mut urls = vec![];
    for block in &idx.blocks {
        let raw = nav.block(&src[block.clone()], block.start);
        let d = Renderer::default()
            .with_footnote_returns()
            .render(raw, 100, "");
        urls.extend(d.links(0..d.height()).iter().map(|l| l.target.to_string()));
    }
    assert_eq!(urls, ["#fn-1", "#fn-2", "#fn-1", "#fnref-2", "#fnref-1"]);
}
#[test]
fn navigation_decodes_once_and_rejects_nonlocal_file_authorities() {
    for dest in [
        "javascript:alert(1)",
        "file://bad/tmp/file",
        "//host/file",
        "data:text/html,hi",
        "/x%00y",
        "a%ff",
        "#bad%0a",
        "https://",
    ] {
        assert_eq!(target(dest), None);
    }
    for (dest, p, f) in [
        ("#", "", ""),
        ("file://localhost/tmp/x%20y#%E6%AD%A3", "/tmp/x y", "正"),
        ("../a%23b.md?view#%2520", "../a#b.md", "%20"),
    ] {
        assert_eq!(
            target(dest),
            Some(Target::Local {
                path: p.into(),
                fragment: f.into()
            })
        )
    }
    assert_eq!(line_range("L2-L4"), Some(2..=4));
    assert_eq!(line_range("L0"), None);
    assert_eq!(line_range("L4-3"), None);
}

#[test]
fn html_positions_ignore_comments_and_hidden_content() {
    let text = "<html><body>\n<p>A</p>\n<!-- <p id='oops'> -->\n<script>let p='<p>'</script>\n<p class='a>b' id='after'>after</p>\n<h1><b>New</b> <span hidden>old</span>Page</h1>\n<a name='tail'></a></body></html>";
    let index = Catalog::html(text);
    assert_eq!(
        index
            .entries()
            .iter()
            .map(|e| (&*e.id, e.line))
            .collect::<Vec<_>>(),
        [("after", 5), ("new-page", 6), ("tail", 7)]
    );
    let d = Renderer::default().render(text, 40, "");
    for name in ["after", "new-page", "tail"] {
        assert!(d.fragment(name).is_some(), "{name}")
    }
}
#[test]
fn heading_links_and_numbering_follow_semantic_text_and_first_reference() {
    let src = "# See [Docs](https://example.com)\n\n[^late]: no. 2\n\nfirst [^early], later [^late]\n\n[^early]: no. 1";
    let doc = Renderer::default().render(src, 28, "");
    assert_eq!(doc.fragment("#see-docs"), Some(0));
    let index = Index::new(src);
    let nav = Catalog::markdown(src, &index);
    assert_eq!(nav.find("fn-early"), nav.find("fn-1"));
    assert_eq!(nav.find("fn-late"), nav.find("fn-2"));
}
