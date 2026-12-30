use super::{ElementRef, Html, contents, hidden, ids, words};
use std::collections::{HashMap, VecDeque};

pub struct Landmark {
    pub offset: usize,
    pub level: Option<usize>,
    pub id: String,
    pub title: String,
}

// The HTML5 tree owns visibility, entity decoding and implicit elements.
// Match explicit opening tags back to source in occurrence order per tag;
// the parser can insert parents or even reorder nodes in malformed tables.
fn positions(raw: &str) -> HashMap<&str, VecDeque<usize>> {
    let mut starts = HashMap::<&str, VecDeque<usize>>::new();
    let mut pos = 0;
    while let Some(index) = raw[pos..].find('<') {
        let offset = pos + index;
        pos = offset + 1;
        let tail = &raw[pos..];
        if tail.starts_with("!--") {
            pos += tail.find("-->").map_or(tail.len(), |i| i + 3);
            continue;
        }
        if !tail.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
            continue;
        }
        let Some(len) = tail.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
        else {
            break;
        };
        let name = &tail[..len];
        starts.entry(name).or_default().push_back(offset);
        let mut quote = None;
        for (i, c) in tail[len..].char_indices() {
            if quote == Some(c) {
                quote = None
            } else if quote.is_none() {
                if c == '>' {
                    pos += len + i + 1;
                    break;
                }
                if matches!(c, '\'' | '"') {
                    quote = Some(c)
                }
            }
        }
        if matches!(name, "script" | "style" | "textarea" | "title") {
            let rest = &raw[pos..];
            pos += rest.find(&format!("</{name}")).unwrap_or(rest.len());
        }
    }
    starts
}

pub fn landmarks(raw: &str) -> Vec<Landmark> {
    let mut out = Vec::new();
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("id") && !lower.contains("name") && !lower.contains("<h") {
        return out;
    }
    let mut starts = positions(&lower);
    let page = Html::parse_document(raw);
    for el in page
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        let name = el.value().name();
        let Some(offset) = starts.get_mut(name).and_then(VecDeque::pop_front) else {
            continue;
        };
        let level = match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Some((name.as_bytes()[1] - b'0') as usize),
            _ => None,
        };
        let mut names = ids(el).peekable();
        if level.is_none() && names.peek().is_none() {
            continue;
        }
        if hidden(el) || el.ancestors().filter_map(ElementRef::wrap).any(hidden) {
            continue;
        }
        let title = if level.is_some() {
            words(&contents(el))
        } else {
            String::new()
        };
        out.push(Landmark {
            offset,
            level,
            id: names.next().unwrap_or_default(),
            title,
        });
        out.extend(names.map(|id| Landmark {
            offset,
            level: None,
            id,
            title: String::new(),
        }));
    }
    out
}
