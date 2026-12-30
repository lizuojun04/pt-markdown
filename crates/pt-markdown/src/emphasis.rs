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
    for (event, range) in Parser::new_ext(s, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                code = true;
                continue;
            }
            Event::End(TagEnd::CodeBlock) => {
                code = false;
                continue;
            }
            Event::Text(text) if !code && text.as_ref() == &s[range.clone()] => (),
            _ => continue,
        }
        while let Some(i) = offsets.next_if(|&i| i < range.end) {
            if i < range.start {
                continue;
            }
            let replacement = match s[i..].chars().next().unwrap().len_utf8() {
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
