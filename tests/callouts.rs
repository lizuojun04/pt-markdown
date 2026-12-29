use pt_markdown::{Document, Mode, Plugins, Renderer, theme};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;

fn text(doc: &Document) -> String {
    doc.lines()
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn all_builtins_support_titles_aliases_and_case_insensitive_markers() {
    let renderer = Renderer::default();
    for (names, icon) in [
        ("Note Info", "󰋽"),
        ("Tip Hint", "󰌶"),
        ("Important", "󰅾"),
        ("Warning Attention", "󰀪"),
        ("Caution", "󰳦"),
        ("Abstract Summary TLDR", "󰨸"),
        ("Todo", "󰗡"),
        ("Success Check Done", "󰄬"),
        ("Question Help FAQ", "󰘥"),
        ("Failure Fail Missing", "󰅖"),
        ("Danger Error", "󱐌"),
        ("Bug", "󰨰"),
        ("Example", "󰉹"),
        ("Quote Cite", "󱆨"),
    ] {
        for name in names.split(' ') {
            let raw = format!(
                "> [!{}]\n> 说明\n\n> [!{}] 标题\n> 正文",
                name.to_uppercase(),
                name.to_lowercase()
            );
            let doc = renderer.render(&raw, 62, "");
            assert_eq!(
                text(&doc),
                format!("▋ {icon} {name}\n▋ 说明\n\n▋ {icon} 标题\n▋ 正文"),
                "{raw}"
            );
            assert_eq!(doc.source(), raw);
        }
    }
}

#[test]
fn plain_quotes_and_examples_are_not_reinterpreted() {
    let renderer = Renderer::default();
    let source = "> [!UNLISTED] raw\n\n> plain\n> [!BUG] text\n\n> `[!TODO]`\n\n~~~md\n> [!BUG] inside\n~~~\n\n> [!BUG](page.md)\n\n>     [!TODO] indented\n\n> \\[!TIP] literal";
    let doc = renderer.render(source, 72, "");
    let output = text(&doc);
    for marker in [
        "[!UNLISTED] raw",
        "[!BUG] text",
        "[!TODO]",
        "> [!BUG] inside",
        "!BUG",
        "[!TODO] indented",
        "[!TIP] literal",
    ] {
        assert!(output.contains(marker), "{output}");
    }
    assert!(!output.contains(['󰨰', '󰗡', '󰌶']));
    assert_eq!(&*doc.snippets()[0].source, "> [!BUG] inside\n");
}

#[test]
fn nested_callouts_preserve_markdown_and_positions_on_refresh() {
    let source = "> [!WARNING] 部署检查\n> **加粗** 和 `code`\n>\n> > [!SuCcEss] 已完成\n> > - [x] 验证\n> > - [ ] 复核\n>\n> 仍在外层\n\n> [!EXAMPLE]\n> |图片|公式|\n> |-|-|\n> |![](plot.png)|$x$|\n\n> [!BUG]\n> ~~~sh\n> echo hello\n> ~~~";
    let renderer = Renderer::new(Mode::Kitty);
    let mut doc = renderer.render("", 70, "");
    for part in source.split_inclusive('\n') {
        doc.append(part);
    }
    let output = text(&doc);
    for s in [
        "▋ 󰀪 部署检查",
        "▋ 加粗 和 code",
        "▋ ▋ 󰄬 已完成",
        "[x] 验证",
        "[ ] 复核",
        "▋ 仍在外层",
        "▋ 󰉹 Example",
        "▋ 󰨰 Bug",
    ] {
        assert!(output.contains(s), "{output}");
    }
    assert_eq!(doc.media().len(), 2);
    assert!(doc.media().iter().all(|m| m.in_table()));
    assert_eq!(doc.snippets().len(), 1);
    assert_eq!(&*doc.snippets()[0].source, "echo hello\n");
    for width in [18, 34, 81] {
        doc.resize(width);
        assert_eq!(doc.lines(), renderer.render(source, width, "").lines());
    }
}

#[test]
fn inline_titles_keep_text_without_exposing_internal_escapes() {
    let doc = Renderer::default().render(
        "> [!TIP] **价格** $5 与 ==预算== `$HOME`\n> 记录\n\n> [!INFO] $|x|$",
        64,
        "",
    );
    assert_eq!(text(&doc), "▋ 󰌶 价格 $5 与 预算 $HOME\n▋ 记录\n\n▋ 󰋽 $|x|$");
}

#[test]
fn title_only_and_streaming_headers_keep_body_separate() {
    let renderer = Renderer::default();
    let mut doc = renderer.render("> [!WA", 54, "");
    assert!(text(&doc).contains("[!WA"));
    doc.append("RNING]");
    assert_eq!(text(&doc), "▋ 󰀪 Warning");
    doc.append(" 发布前确认");
    assert_eq!(text(&doc), "▋ 󰀪 发布前确认");
    doc.append("\r\n>\r\n> 检查\r\n\r\n> [!TODO]\r\n> - 准备\r\n");
    let rendered = text(&doc);
    assert!(rendered.starts_with("▋ 󰀪 发布前确认\n▋ 检查"), "{rendered}");
    assert!(rendered.contains("▋ 󰗡 Todo\n▋ "), "{rendered}");
    assert!(rendered.contains("准备"));
}

#[test]
fn custom_types_follow_manifest_precedence_and_do_not_leak_between_renderers() {
    let plugins = Plugins::new(
        &json!([
            {"markdown":{"callouts":{
                "performance":{"title":"运行效率","icon":"⚡","color":"#52bdff","quote":"▏"},
                "tip":{"icon":"★","title":"建议"},
                "bug":{"quote":"oops\n","icon":"\u{001b}[0m","color":"invalid"}
            }}},
            {"markdown":{"callouts":{"TIP":{"quote":"┃"}}}}
        ]),
        "tide",
    );
    let renderer = Renderer::default().with_plugins(plugins);
    let source = "> [!PERFORMANCE]\n> 检查\n\n> [!TIP]\n> 说明\n\n> [!Tip] 其他\n\n> [!BUG]";
    let mut doc = renderer.render(source, 50, "");
    let output = text(&doc);
    assert_eq!(
        output,
        "▏ ⚡ 运行效率\n▏ 检查\n\n┃ ★ 建议\n┃ 说明\n\n┃ ★ 其他\n\n▋ 󰨰 Bug"
    );
    let mut term = Terminal::new(TestBackend::new(50, 20)).unwrap();
    term.draw(|f| doc.paint(f, f.area(), 0, &mut vec![]))
        .unwrap();
    let buf = term.backend().buffer();
    for pos in [(0, 0), (2, 0), (0, 1)] {
        assert_eq!(buf[pos].fg, theme::SAPPHIRE);
    }
    assert_ne!(buf[(2, 1)].fg, theme::SAPPHIRE);
    doc.configure(Renderer::default(), 50);
    let normal = text(&doc);
    assert!(normal.contains("▋ [!PERFORMANCE]"));
    assert!(normal.contains("▋ 󰌶 Tip"));
}

#[test]
fn wide_rail_and_wrapped_title_leave_body_aligned() {
    let plugins = Plugins::new(
        &json!([{"markdown":{"callouts":{"faq":{"quote":"││"}}}}]),
        "terminal",
    );
    let renderer = Renderer::default().with_plugins(plugins);
    let doc = renderer.render("> [!FAQ] 如何自动刷新页面\n> 第一段\n>\n> 第二段", 11, "");
    let rail = &doc.lines()[0].spans[0];
    assert_eq!(rail.style.fg, Some(theme::PEACH));
    assert!(doc.lines().len() > 4);
    for row in doc.lines() {
        assert_eq!(&row.spans[0], rail);
        assert!(row.width() <= 11);
    }
    assert!(text(&doc).contains("││ 第一段\n││ \n││ 第二段"));
}
