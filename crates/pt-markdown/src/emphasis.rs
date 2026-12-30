use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::borrow::Cow;

fn han(c: char) -> bool {
    matches!(c, '㐀'..='鿿' | '豈'..='﫿' | '\u{20000}'..='\u{323af}')
}

fn punctuation(c: char) -> bool {
    c.is_ascii_punctuation()
        || matches!(c, '、'..='〿' | '！'..='／' | '：'..='＠' | '［'..='｀' | '｛'..='～' | '“' | '”' | '‘' | '’' | '…' | '—' | '·')
}

pub fn prepare(s: &str, options: Options) -> Cow<'_, str> {
    let mut offsets = s
        .match_indices("**")
        .filter_map(|(i, _)| {
            let left = s[..i].chars().next_back()?;
            let right = s[i + 2..].chars().next()?;
            if han(left) && punctuation(right) && right != '*' {
                Some(i + 2)
            } else if punctuation(left) && left != '*' && han(right) {
                Some(i - left.len_utf8())
            } else {
                None
            }
        })
        .peekable();
    if offsets.peek().is_none() {
        return Cow::Borrowed(s);
    }
    let mut source = Cow::Borrowed(s);
    let mut code = false;
    let mut in_pair = false;
    for (event, range) in Parser::new_ext(s, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Strong) | Event::End(TagEnd::Strong) => {
                if s[range].starts_with("**") {
                    in_pair = !in_pair;
                }
                continue;
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell,
            ) => {
                in_pair = false;
                continue;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                continue;
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                continue;
            }
            Event::Text(text) if !code && text.as_ref() == &s[range.clone()] => {
                // Unmatched delimiters arrive as separate literal stars.
                if text.as_ref() == "*"
                    && s[range.start..].starts_with("**")
                    && !s[..range.start].ends_with('\\')
                {
                    in_pair = !in_pair;
                }
            }
            _ => continue,
        }
        while let Some(i) = offsets.next_if(|&i| i < range.end) {
            if i < range.start {
                continue;
            }
            let len = s[i..].chars().next().unwrap().len_utf8();
            // Keep the separator in **甲**：**“乙”**, but allow 甲**！**乙.
            if !in_pair && s[..i].ends_with("**") && s[i + len..].starts_with("**") {
                continue;
            }
            let replacement = match len {
                1 => "a",
                2 => "é",
                _ => "字",
            };
            source
                .to_mut()
                .replace_range(i..i + replacement.len(), replacement);
        }
        if offsets.peek().is_none() {
            break;
        }
    }
    source
}
