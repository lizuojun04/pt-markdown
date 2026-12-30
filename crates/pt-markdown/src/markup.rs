use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::{borrow::Cow, collections::HashMap};

// Only mark actual Markdown prose. Literal HTML bodies and fences stay untouched.
pub fn prepare(s: &str, options: Options) -> Cow<'_, str> {
    if !s.contains("==") {
        return Cow::Borrowed(s);
    }
    let mut start = None;
    let islands = inline_html(s);
    let mut until = 0;
    let mut code = false;
    let mut out = String::new();
    let mut last = 0;
    for (event, r) in Parser::new_ext(s, options).into_offset_iter() {
        if let Some(&end) = islands.get(&r.start) {
            until = end
        }
        if r.start < until {
            continue;
        }
        match event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Text(t) if !code && t.as_ref() == &s[r.clone()] => {
                for (off, _) in t.match_indices("==") {
                    let i = r.start + off;
                    if s[..i].ends_with(['=', '\\']) || s[i + 2..].starts_with('=') {
                        continue;
                    }
                    if let Some(open) = start.take()
                        && !s[..i].ends_with(char::is_whitespace)
                    {
                        out.push_str(&s[last..open]);
                        out.push_str("<mark data-pt-highlight>");
                        out.push_str(&s[open + 2..i]);
                        out.push_str("</mark>");
                        last = i + 2;
                    } else if !s[i + 2..].starts_with(char::is_whitespace) {
                        start = Some(i)
                    }
                }
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::TableCell | TagEnd::Heading(_) | TagEnd::Item,
            ) => start = None,
            _ => {}
        }
    }
    if last == 0 {
        return Cow::Borrowed(s);
    }
    out.push_str(&s[last..]);
    Cow::Owned(out)
}

/// CommonMark ends an HTML block at a blank line. An entire HTML document
/// embedded as a page must not turn subsequent indented sections into code.
pub fn html_document(s: &str) -> bool {
    let text = s.trim();
    (text
        .get(..14)
        .is_some_and(|t| t.eq_ignore_ascii_case("<!doctype html"))
        || text
            .get(..5)
            .is_some_and(|t| t.eq_ignore_ascii_case("<html")))
        && text
            .get(text.len().saturating_sub(7)..)
            .is_some_and(|t| t.eq_ignore_ascii_case("</html>"))
}

/// Balanced inline HTML islands. Never inspect literal code or escaped tags.
pub fn inline_html(s: &str) -> HashMap<usize, usize> {
    let mut ranges = HashMap::new();
    if !s.contains('<') {
        return ranges;
    }
    let mut stack: Vec<(String, usize)> = vec![];
    for (e, r) in Parser::new_ext(s, crate::options()).into_offset_iter() {
        match e {
            Event::InlineHtml(t) => {
                let name = t
                    .trim_start_matches(['<', '/'])
                    .split([' ', '\t', '\n', '\r', '/', '>'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if t.starts_with("</") {
                    if let Some(i) = stack.iter().rposition(|(tag, _)| tag == &name) {
                        let start = stack[i].1;
                        stack.truncate(i);
                        ranges.insert(start, r.end);
                    }
                } else if matches!(
                    name.as_str(),
                    "img" | "input" | "hr" | "wbr" | "meta" | "link"
                ) || t.ends_with("/>")
                {
                    ranges.insert(r.start, r.end);
                } else if name != "br"
                    && !t.starts_with("<!")
                    && t.as_ref() != "<mark data-pt-highlight>"
                {
                    stack.push((name, r.start));
                }
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::TableCell | TagEnd::Heading(_) | TagEnd::Item,
            ) => {
                for (name, start) in stack.drain(..) {
                    if matches!(
                        name.as_str(),
                        "script" | "iframe" | "style" | "object" | "template"
                    ) {
                        ranges.insert(start, r.end);
                    }
                }
            }
            _ => {}
        }
    }
    ranges
}
