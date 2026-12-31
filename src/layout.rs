use crate::theme;

mod flow;
use flow::markdown_events;

use ratatui::{prelude::*, style::Stylize};

mod block_map;
pub use block_map::RenderedBlock;
mod callouts;
pub(crate) use callouts::Callouts;
mod fences;
use fences::Fence;
pub(crate) use fences::Registry;
mod lists;
mod markup;
use crate::visual::{Kind, Layout as VisualLayout, placeholder};
mod reference;
pub use reference::picture;
mod snippets;
pub use snippets::Snippet;
pub(crate) use snippets::{CodeCache, code_block};
pub(crate) mod data;
mod table;
use crate::format::{Content, Parsed};
pub(crate) use table::table_rules;
pub use table::tsv;
mod template;

use std::sync::LazyLock;
use syntect::{
    easy::HighlightLines,
    highlighting::{StyleModifier, Theme, ThemeItem},
    parsing::SyntaxSet,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub type Lines = Vec<Line<'static>>;

pub fn clean(s: &str) -> String {
    clean_markdown(s).replace('\t', "    ")
}

pub(crate) fn clean_markdown(s: &str) -> String {
    s.chars()
        .filter(|c| matches!(c, '\t' | '\n') || !c.is_control())
        .collect()
}

pub fn wrap(line: Line<'static>, width: usize) -> Lines {
    wrap_indented(line, width, 0)
}

pub fn wrap_indented(line: Line<'static>, width: usize, indent: usize) -> Lines {
    if line.width() <= width {
        return vec![line];
    }
    let mut lines = vec![];
    let mut current = Line::default().style(line.style);
    let mut x = 0;
    for span in line.spans {
        if placeholder(&span) {
            if x + span.width() > width && x > indent {
                lines.push(current);
                current = Line::default().style(line.style);
                x = indent;
                if indent > 0 {
                    current.push_span(" ".repeat(indent));
                }
            }
            let mut mark = span;
            let n = mark.width().min(width.saturating_sub(x));
            if n < mark.width() {
                let len = n.max(mark.content.trim_end().len());
                mark.content.to_mut().truncate(len);
            }
            x += mark.width();
            current.push_span(mark);
            continue;
        }
        let mut text = String::new();
        for g in span.content.graphemes(true) {
            let size = g.width();
            if x + size > width && x > 0 {
                if !text.is_empty() {
                    current.push_span(Span::styled(std::mem::take(&mut text), span.style));
                }
                lines.push(current);
                current = Line::default().style(line.style);
                x = indent;
                if indent > 0 {
                    current.push_span(" ".repeat(indent));
                }
            }
            text.push_str(g);
            x += size;
        }
        if !text.is_empty() {
            current.push_span(Span::styled(text, span.style));
        }
    }
    lines.push(current);
    lines
}

static SYNTAX: LazyLock<SyntaxSet> = LazyLock::new(SyntaxSet::load_defaults_newlines);
static THEME: LazyLock<Theme> = LazyLock::new(|| {
    let mut theme = Theme::default();
    theme.settings.foreground = Some(syntect::highlighting::Color {
        r: 245,
        g: 249,
        b: 252,
        a: 255,
    });
    for (scope, (r, g, b)) in [
        ("source, text", (245, 249, 252)),
        ("entity.name.tag, entity.name.section", (82, 189, 255)),
        (
            "entity.other.attribute-name, support.type.property-name",
            (36, 220, 212),
        ),
        ("comment", (96, 133, 156)),
        ("string", (55, 221, 177)),
        ("keyword, storage", (82, 189, 255)),
        ("constant, variable.parameter", (255, 148, 82)),
        (
            "entity.name.function, support.function, variable.function",
            (0, 229, 255),
        ),
        (
            "entity.name.type, support.class, support.type",
            (36, 220, 212),
        ),
        ("keyword.operator", (0, 229, 255)),
        (
            "variable.other.shell, variable.other.readwrite.shell",
            (36, 220, 212),
        ),
        ("punctuation.definition.string.shell", (55, 221, 177)),
    ] {
        theme.scopes.push(ThemeItem {
            scope: scope.parse().unwrap(),
            style: StyleModifier {
                foreground: Some(syntect::highlighting::Color { r, g, b, a: 255 }),
                ..Default::default()
            },
        });
    }
    theme
});
pub fn code(src: &str, lang: &str) -> Lines {
    if lang.eq_ignore_ascii_case("toml") {
        return data::toml_code(src);
    }
    highlight(src, lang, &mut highlighter(lang)).collect()
}
fn highlighter(lang: &str) -> HighlightLines<'static> {
    let lower = lang.to_ascii_lowercase();
    let lang = match lower.as_str() {
        "svg" => "xml",
        "htm" => "html",
        "yml" => "yaml",
        other => other,
    };
    let syntax = SYNTAX
        .find_syntax_by_token(lang)
        .or_else(|| SYNTAX.find_syntax_by_extension(lang))
        .unwrap_or_else(|| SYNTAX.find_syntax_plain_text());
    HighlightLines::new(syntax, &THEME)
}

fn highlight<'a>(
    src: &'a str,
    lang: &'a str,
    highlighter: &'a mut HighlightLines<'static>,
) -> impl Iterator<Item = Line<'static>> + 'a {
    src.split_inclusive('\n').map(move |raw| {
        let s = raw.trim_end_matches('\n');
        if lang == "diff" {
            let color = match s.chars().next() {
                Some('+') => Color::Green,
                Some('-') => Color::Red,
                Some('@') => Color::Cyan,
                _ => Color::Reset,
            };
            return Line::from(s.to_owned()).fg(color);
        }
        let spans = highlighter
            .highlight_line(raw, &SYNTAX)
            .unwrap_or_default()
            .into_iter()
            .map(|(style, t)| {
                let c = style.foreground;
                Span::styled(
                    t.trim_end_matches('\n').to_owned(),
                    Color::Rgb(c.r, c.g, c.b),
                )
            })
            .collect::<Vec<_>>();
        if spans.is_empty() {
            Line::from(s.to_owned())
        } else {
            Line::from(spans)
        }
    })
}
/// Frame pre-styled lines, wrapping to the available cell width.
pub fn framed_block(
    mut body: Lines,
    label: &str,
    hint: &str,
    width: usize,
    border: Color,
    title: Color,
) -> Lines {
    if width < 7 {
        return body;
    }
    let hint = if width >= 6 + label.width() + hint.width() {
        hint
    } else {
        ""
    };
    let label = crate::clip(
        label.to_owned(),
        width.saturating_sub(6 + hint.width()) as u16,
    );
    let inner = width - 4;
    let rule = "─".repeat(inner.saturating_sub(label.width() + hint.width() + 1));
    let mut lines = vec![
        Line::from(vec![
            "╭─ ".into(),
            label.fg(title),
            format!("{hint} {rule}╮").into(),
        ])
        .fg(border),
    ];
    if body.is_empty() {
        body.push(Line::default());
    }
    for mut row in body.into_iter().flat_map(|l| wrap(l, inner)) {
        let pad = " ".repeat(inner.saturating_sub(row.width()));
        row.spans.insert(0, "│ ".fg(border));
        row.push_span(format!("{pad} │").fg(border));
        lines.push(row);
    }
    lines.push(Line::from(format!("╰{}╯", "─".repeat(inner + 2))).fg(border));
    lines
}
/// Render plain tabular data with shared column widths across groups.
/// The cells are literal text, including any Markdown delimiters.
pub fn text_tables(groups: &[Vec<Vec<String>>], width: usize) -> Lines {
    let groups: Vec<Vec<Lines>> = groups
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|cell| Line::from(clean(cell).replace('\n', "⏎")))
                        .collect()
                })
                .collect()
        })
        .collect();
    table::tables(
        &groups,
        width,
        &[],
        &mut VisualLayout::new(None, &crate::Renderer::default(), width),
    )
}

fn gap(out: &mut Lines) {
    if out.last().is_some_and(|line| line.width() > 0) {
        out.push(Line::default());
    }
}

#[cfg(test)]
pub fn markdown(s: &str, width: usize, cwd: &str) -> Lines {
    body(
        None,
        s,
        width,
        cwd,
        None,
        &crate::Renderer::default(),
        &mut CodeCache::default(),
    )
}

pub(crate) fn body(
    parsed: Option<&mut Parsed>,
    s: &str,
    width: usize,
    cwd: &str,
    mut diagrams: Option<&mut Vec<crate::Diagram>>,
    renderer: &crate::Renderer,
    code: &mut CodeCache,
) -> Lines {
    let mut layout = VisualLayout::new(diagrams.as_deref_mut(), renderer, width);
    code.snippets.clear();
    code.embed.begin();
    let lines = match parsed.as_deref().map(|p| &p.data.content) {
        None | Some(Ok(Content::Markdown)) => markdown_events(s, width, cwd, &mut layout, code),
        Some(Ok(Content::Sections(sections))) => {
            flow::sections(sections, width, cwd, &mut layout, code)
        }
        Some(Ok(Content::Sheet(_))) => vec![],
        Some(Ok(Content::Tree(values))) => data::tree(values, width),
        Some(Ok(content @ (Content::Mermaid | Content::Svg))) => {
            let kind = if matches!(content, Content::Mermaid) {
                Kind::Mermaid
            } else {
                Kind::Svg
            };
            vec![Line::from(layout.add_fence(s.to_owned(), None, kind))]
        }
        Some(Err(message)) => {
            let mut out = wrap(
                Line::from(clean(message).replace('\n', " ").fg(theme::CORAL)),
                width,
            );
            gap(&mut out);
            for line in clean(s).lines() {
                out.extend(wrap(Line::from(line.to_owned()), width));
            }
            out
        }
    };
    let mut lines = layout.finish(lines, width, &mut code.embed.marks);
    code.embed.finish(lines.len());
    block_map::finish(&mut code.embed.blocks, &lines, s);
    code.embed.links.finish(&mut lines);
    code.finish(&mut lines);
    let snippets = &mut code.snippets;
    if let Some(diagrams) = diagrams {
        let count = snippets.len();
        snippets.extend(diagrams.iter().filter_map(crate::visual::Diagram::snippet));
        if snippets.len() != count {
            snippets.sort_by_key(|s| s.lines.start);
        }
    }
    lines
}

pub fn half_blocks(thumb: &image::RgbImage) -> Lines {
    (0..thumb.height())
        .step_by(2)
        .map(|y| {
            let spans = (0..thumb.width())
                .map(|x| {
                    let color = |y| {
                        let [r, g, b] = thumb.get_pixel(x, y).0;
                        Color::Rgb(r, g, b)
                    };
                    Span::styled(
                        "▀",
                        Style::new()
                            .fg(color(y))
                            .bg(color((y + 1).min(thumb.height() - 1))),
                    )
                })
                .collect::<Vec<_>>();
            Line::from(spans)
        })
        .collect()
}
#[cfg(test)]
mod emphasis_tests {
    use super::markdown;
    use ratatui::style::Modifier;

    #[test]
    fn adjacent_strong_spans_keep_their_separator_unstyled() {
        let literal = markdown(r"\** 和 `**` 后的 **甲**：**“乙”**", 100, "");
        assert_eq!(literal[0].to_string(), "** 和 ** 后的 甲：“乙”");
        for input in [
            "**一句话理解**：**“实习生快速打草稿”——无损加速。**",
            "**一句话理解**：**“教练坐副驾”**——模仿学习",
            "**「甲」**：**乙**",
            "**中文**：**「测试」**，**又一项**",
            "**甲**:**（乙）**的说明",
            "来自**「上海」**、**北京**的团队",
            "从**“甲”**：**乙。**再到**“丙”**",
            "请看**！**。",
            "甲**！**乙**？**丙",
            "中文**「重点」**正文",
        ] {
            let lines = markdown(input, 120, "");
            assert_eq!(lines[0].to_string(), input.replace("**", ""), "{input}");
            let bold: String = lines[0]
                .spans
                .iter()
                .filter(|s| s.style.add_modifier.contains(Modifier::BOLD))
                .map(|s| s.content.as_ref())
                .collect();
            assert_eq!(
                bold,
                input.split("**").skip(1).step_by(2).collect::<String>(),
                "{input}"
            );
        }
    }

    #[test]
    fn punctuation_in_chinese_strong_text_does_not_expose_delimiters() {
        let src = "公司**舞肌科技（Wuji）**的前**算法**研究员，来自**「上海」**的团队。";
        let lines = markdown(src, 120, "");
        assert_eq!(lines[0].to_string(), src.replace("**", ""));
        let strong: String = lines[0]
            .spans
            .iter()
            .filter(|s| s.style.add_modifier.contains(Modifier::BOLD))
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(strong, "舞肌科技（Wuji）算法「上海」");
        let code = "公司**舞肌科技（Wuji）**的前成员";
        assert_eq!(markdown(&format!("`{code}`"), 120, "")[0].to_string(), code);
        assert!(
            markdown(&format!("~~~\n{code}\n~~~"), 120, "")[1]
                .to_string()
                .contains(code)
        );
        let input = "中文**手册**&amp;说明";
        assert_eq!(markdown(input, 120, "")[0].to_string(), "中文手册&说明");
    }
}

#[cfg(test)]
mod flow_tests {
    use super::markdown;

    #[test]
    fn quotes_align_every_wrapped_line_paragraph_and_nested_quote() {
        let lines = markdown(
            "> 第一段很长需要换行\n>\n> > nested quote\n>\n> tail\n\n正文",
            14,
            "",
        );
        let rows: Vec<_> = lines.iter().map(ToString::to_string).collect();
        assert!(lines.iter().all(|l| l.width() <= 14));
        assert!(
            rows[..rows.len() - 2].iter().all(|s| s.starts_with("▋ ")),
            "{rows:?}"
        );
        assert!(rows.iter().any(|s| s.starts_with("▋ ▋ ")));
        assert_eq!(rows[rows.len() - 2..], ["", "正文"]);
    }

    #[test]
    fn explicit_cell_breaks_count_toward_row_height_but_inline_code_stays_literal() {
        let lines = markdown(
            "|a|b|\n|---|---|\n|x|one<br>two<br />three|\n|y|`<br>`|",
            64,
            "",
        );
        let rows: Vec<_> = lines.iter().map(ToString::to_string).collect();
        assert_eq!(rows.len(), 7, "{rows:?}");
        assert!(rows[4].ends_with("three"));
        assert_eq!(rows[5], rows[1]);
        assert!(rows[6].contains("<br>"));
        assert!(lines.iter().all(|l| l.width() == lines[0].width()));
    }

    #[test]
    fn rules_precede_each_row_even_when_only_the_last_wraps() {
        let lines = markdown("|a|b|\n|---|---|\n|x|1|\n|y|2|\n|z|3<br>4|", 40, "");
        let rows: Vec<_> = lines.iter().map(ToString::to_string).collect();
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[3], rows[1]);
        assert_eq!(rows[5], rows[1]);
        assert!(rows[7].trim_end().ends_with('4'));
    }

    #[test]
    fn rules_separate_logical_rows_at_every_width_without_a_bottom_rule() {
        let text =
            "|A|B|C|\n|---|---|---|\n|x|abcdefghij|123456789012|\n|y|b|c|\n|z|long entry|end|";
        for width in [80, 20, 80] {
            let lines = markdown(text, width, "");
            let rows: Vec<_> = lines.iter().map(ToString::to_string).collect();
            assert_eq!(rows[1].matches('┼').count(), 2);
            assert_eq!(rows.iter().filter(|s| s.contains('┼')).count(), 3);
            for label in ['x', 'y', 'z'] {
                let start = rows.iter().position(|s| s.starts_with(label)).unwrap();
                assert_eq!(lines[start - 1], lines[1]);
            }
            assert!(rows.last().unwrap().contains('│'));
            assert!(rows.iter().all(|s| !s.trim_matches([' ', '│']).is_empty()));
            assert!(lines.iter().all(|l| l.width() == lines[0].width()));
        }
    }
}
