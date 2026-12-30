use super::theme;
use pulldown_cmark::HeadingLevel;
use ratatui::prelude::*;
pub(super) fn strong(style: Style) -> Style {
    if style.fg.is_some() {
        style.bold()
    } else {
        style.bold().fg(theme::STRONG)
    }
}

pub(super) fn heading(level: HeadingLevel) -> Style {
    use HeadingLevel::*;
    let strong = Style::new().bold();
    match level {
        H1 => strong.fg(theme::H1).underlined(),
        H2 => strong.fg(theme::H2),
        H3 => strong.fg(theme::H3),
        H4 => strong.fg(theme::H4),
        H5 => strong.fg(theme::H5),
        H6 => strong.fg(theme::H6).italic(),
    }
}

pub(super) fn inline(
    t: &str,
    style: &mut Style,
    styles: &mut Vec<Style>,
    line: &mut Line<'static>,
) {
    let name = t
        .trim_start_matches(['<', '/'])
        .trim_end_matches('>')
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let styled = match name.as_str() {
        "mark" => style
            .fg(Color::from_u32(0xffdf88))
            .bg(Color::from_u32(0x493819))
            .bold(),
        "b" | "strong" => strong(*style),
        "i" | "em" | "cite" => style.italic(),
        "del" | "s" | "strike" => style.crossed_out(),
        "u" | "ins" => style.underlined(),
        "kbd" | "code" | "samp" => style.fg(theme::INLINE_CODE),
        "sup" | "sub" => {
            line.push_span(if t.starts_with("</") {
                ")"
            } else if name == "sup" {
                "^("
            } else {
                "_("
            });
            return;
        }
        "span" | "small" | "abbr" | "div" => *style,
        _ if t.starts_with("<!--") => return,
        _ => {
            line.push_span(Span::styled(t.to_string(), *style));
            return;
        }
    };
    if t.starts_with("</") {
        *style = styles.pop().unwrap_or_default()
    } else if !t.ends_with("/>") {
        styles.push(*style);
        *style = styled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::markdown;
    #[test]
    fn distinct_inline_styles_and_headers() {
        let lines = markdown(
            "# A\n## B\n### C\n#### D\n##### E\n###### F\n\n*i* ~~d~~ ==hi== **b** `==raw==`",
            100,
            "",
        );
        let spans: Vec<_> = lines.iter().flat_map(|l| &l.spans).collect();
        let style = |t: &str| {
            spans
                .iter()
                .find(|s| s.content == t)
                .unwrap_or_else(|| panic!("{t} in {spans:?}"))
                .style
        };
        let mut seen = vec![];
        for (i, s) in ["A", "B", "C", "D", "E", "F"].into_iter().enumerate() {
            let prefix = format!("{} ", "#".repeat(i + 1));
            assert_eq!(lines[i * 2].to_string(), format!("{prefix}{s}"));
            assert_eq!(style(&prefix), Style::new().fg(theme::OVERLAY1));
            assert!(!seen.contains(&style(s)));
            seen.push(style(s));
        }
        assert!(style("i").add_modifier.contains(Modifier::ITALIC));
        assert!(style("d").add_modifier.contains(Modifier::CROSSED_OUT));
        assert!(style("b").add_modifier.contains(Modifier::BOLD));
        assert!(style("hi").bg.is_some());
        assert!(style("==raw==").bg.is_none());
    }
    #[test]
    fn alerts_html_links_and_footnotes() {
        let lines = markdown(
            "> [!WARNING]\n> Check **input**\n\n<div><b>Title</b><br>More</div>\n\nRead [site](https://example.org/a?q=1)[^1]\n\n[^1]: Detail",
            100,
            "",
        );
        let text = lines
            .iter()
            .map(Line::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("▋ 󰀪 Warning")
                && text.contains("Title\nMore")
                && text.contains("[1] Detail"),
            "{text}"
        );
        let link = lines
            .iter()
            .find(|l| l.to_string().contains("site"))
            .unwrap();
        assert_eq!(
            link.spans
                .iter()
                .find(|s| s.content.contains("https://"))
                .unwrap()
                .style
                .fg,
            Some(theme::SUBTEXT0)
        );
    }
    #[test]
    fn alert_bars_keep_their_color_across_wrapped_titles_and_bodies() {
        for (name, color) in [
            ("Note", theme::SAPPHIRE),
            ("Tip", theme::MINT),
            ("Important", Color::from_u32(0xc8a8ff)),
            ("Warning", theme::PEACH),
            ("Caution", theme::CORAL),
        ] {
            let source = format!("> [!{}]\n> 一段需要换行的内容", name.to_uppercase());
            let lines = markdown(&source, 9, "");
            assert!(lines.len() > 2);
            for line in lines {
                assert!(line.width() <= 9);
                assert_eq!(line.spans[0].content, "▋ ");
                assert_eq!(line.spans[0].style.fg, Some(color));
            }
        }
    }
    #[test]
    fn alignment_uses_cell_width() {
        let lines = markdown("|abcde|abcde|abcde|\n|:---|:---:|---:|\n|A|B|中|", 35, "");
        let row = lines.last().unwrap().to_string();
        let cols: Vec<_> = row.split('│').collect();
        assert!(
            cols[0].starts_with('A')
                && cols[1].trim_start().len() == cols[1].trim_end().len()
                && cols[2].ends_with('中'),
            "{row:?}"
        );
    }
}
