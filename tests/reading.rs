use pt_render::{Format, Renderer, TableMode, reading::Reading};

fn pieces(fmt: Format, text: &str) -> Vec<&str> {
    Reading::new(fmt, text.into())
        .unwrap()
        .ranges
        .into_iter()
        .map(|r| &text[r])
        .collect()
}

#[test]
fn source_units_never_swallow_containers_or_hidden_content() {
    let units = [
        "<H1 data-name='a>b'>Title &amp; more</H1>",
        "<nav><a href='#one'>A</a><a href='#two'>B</a></nav>",
        "Hello <b>world</b>!",
        "<p id='one'>A<img src='a.jpg'>B</p>",
        "<ul><li>one</li><li><ol><li>nested</li></ol></li></ul>",
        "<table><tr><td>A</td><td>B</td></tr></table>",
        "<pre><code>x &lt; y</code></pre>",
        "<blockquote><p>Test</p></blockquote>",
        "<figure><img src='a.png'><figcaption>caption</figcaption></figure>",
        "<img src='b.png'>",
        "<details><summary>More &amp; more</summary><p id='two'>X</p></details>",
    ];
    let text = format!(
        "\u{feff}<!doctype html><html><head><title>hide</title></head><body><!-- <p>skip</p> --><script>let s='<p>skip</p>'</script><div hidden><p id='gone'>Hidden</p></div><section><a name='start'></a>{}</section></body></html>",
        units.join("")
    );
    for fmt in [Format::Html, Format::Markdown] {
        assert_eq!(pieces(fmt, &text), units);
        let doc = Reading::new(fmt, text.clone().into()).unwrap();
        assert!(doc.anchors.find("start").is_some());
        assert!(doc.anchors.find("gone").is_none());
        assert!(doc.anchors.find("two").is_some());
        assert_eq!(doc.summaries[&10], "More & more");
    }
    assert!(Reading::new(Format::Markdown, "# Hello\n\n<div>world</div>".into()).is_none());
}

#[test]
fn navigation_labels_and_fragment_hints_wrap_together() {
    let src = "<nav><a href='#a'>初始</a><a href='#b'>P1 初稿</a><a href='#c'>最后</a></nav>";
    let mut doc = Renderer::default().render_as(Format::Html, src, 60, ".");
    assert_eq!(
        doc.lines()[0].to_string(),
        "初始 (#a) P1 初稿 (#b) 最后 (#c)"
    );
    doc.resize(17);
    assert_eq!(
        doc.lines()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["初始 (#a)", "P1 初稿 (#b)", "最后 (#c)"]
    );
    assert_eq!(
        doc.links(0..3)
            .iter()
            .map(|l| (l.row, l.column))
            .collect::<Vec<_>>(),
        [(0, 0), (1, 0), (2, 0)]
    );
}

#[test]
fn file_records_are_indexed_without_losing_quotes_or_line_breaks() {
    for (fmt, sep) in [(Format::Csv, ","), (Format::Tsv, "\t")] {
        let first = format!("a{sep}b");
        let second = format!("1{sep}\"foo\r\nbar\"\"baz\"");
        let third = format!("2{sep}end");
        let src = format!("\u{feff}{first}\r\n{second}\r\n\r\n{third}\r\n");
        assert_eq!(pieces(fmt, &src), [first, second, third]);
        let reading = Reading::new(fmt, src.into()).unwrap();
        let plan = reading.table(100, TableMode::Auto).unwrap();
        let lines = reading.record(&plan, 1, 0);
        assert!(lines[0].to_string().contains("foo"));
        assert!(lines[1].to_string().contains("bar\"baz"));
        assert!(reading.record(&plan, 2, 0)[0].to_string().contains("end"));
    }
}

#[test]
fn top_level_subtrees_keep_nested_values_and_multiline_strings() {
    let cases = [
        (
            Format::Json,
            r#" {"x": [1, "a,b", {}], "文": "\"yes\"", "t": false}"#,
            vec![
                r#""x": [1, "a,b", {}]"#,
                r#""文": "\"yes\"""#,
                r#""t": false"#,
            ],
        ),
        (
            Format::Json,
            r#"[ 1 , "ok" , [2,3] ]"#,
            vec!["1", r#""ok""#, "[2,3]"],
        ),
        (
            Format::Yaml,
            "中文: [1,2]\n文: |\n  first\n  second\nk: 2\n",
            vec!["中文: [1,2]", "文: |\n  first\n  second", "k: 2"],
        ),
        (
            Format::Yaml,
            "- one\n- nested:\n    name: a\n- three",
            vec!["- one", "- nested:\n    name: a", "- three"],
        ),
        (
            Format::Yaml,
            "[1, {key: 'x,y'}, abc]",
            vec!["1", "{key: 'x,y'}", "abc"],
        ),
        (
            Format::Toml,
            "# test\nx = [\n1,2\n]\nlabel=\"\"\"one\ntwo\"\"\"\n[table]\nitem=42\n",
            vec![
                "x = [\n1,2\n]",
                "label=\"\"\"one\ntwo\"\"\"",
                "[table]\nitem=42",
            ],
        ),
    ];
    for (fmt, s, expected) in cases {
        assert_eq!(pieces(fmt, s), expected, "{s}");
        let doc = Reading::new(fmt, s.into()).unwrap();
        for i in 0..expected.len() {
            assert!(!doc.tree(i, 44).unwrap().is_empty())
        }
    }
}

#[test]
fn empty_pages_do_not_expose_the_outer_shell_and_optional_end_tags_work() {
    let page = "<html><head><title>hide</title></head><body></body></html>";
    let doc = Reading::new(Format::Html, page.into()).unwrap();
    let pos = page.find("</body>").unwrap();
    assert_eq!(doc.ranges[0], pos..pos);
    assert_eq!(
        pieces(
            Format::Html,
            "<head><title>x</title><body><p>one<p>two</body>"
        ),
        ["<p>one", "<p>two"]
    );
}
