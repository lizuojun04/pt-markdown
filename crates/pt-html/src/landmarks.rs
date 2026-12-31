use super::{ElementRef, Html, contents, hidden, ids, words};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
};

pub struct Landmark {
    pub offset: usize,
    pub level: Option<usize>,
    pub id: String,
    pub title: String,
}

pub fn landmarks(raw: &str) -> Vec<Landmark> {
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("id") && !lower.contains("name") && !lower.contains("<h") {
        return vec![];
    }
    build(raw, &lower).landmarks
}

#[derive(Default)]
pub struct Index {
    pub blocks: Vec<Range<usize>>,
    pub landmarks: Vec<Landmark>,
    pub summaries: HashMap<usize, String>,
}

struct Tag<'a> {
    name: &'a str,
    open: Range<usize>,
    end: usize,
    skip: bool,
    close: bool,
    summary: Option<String>,
}

fn tag_end(input: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in input.char_indices() {
        if quote == Some(c) {
            quote = None
        } else if quote.is_none() {
            match c {
                '>' => return Some(i + 1),
                '\'' | '"' => quote = Some(c),
                _ => (),
            }
        }
    }
    None
}

// HTML5 supplies visibility and decoded text. A parallel scan retains the exact
// spelling of tags, attributes, entities and whitespace for round-trip edits.
fn tags(raw: &str) -> Vec<Tag<'_>> {
    let mut result = Vec::<Tag>::new();
    let mut stack = Vec::<usize>::new();
    let mut pos = 0;
    while let Some(i) = raw[pos..].find('<') {
        let start = pos + i;
        pos = start + 1;
        let tail = &raw[pos..];
        let close = tail.starts_with('/');
        let name = &tail[usize::from(close)..];
        if !name
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'!' | b'?'))
        {
            continue;
        }
        let declaration = name.starts_with(['!', '?']);
        let Some(len) = name.find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
        else {
            break;
        };
        let name = &name[..len];
        let skip = declaration || matches!(name, "meta" | "base" | "link");
        pos += if tail.starts_with("!--") {
            tail.find("-->").map_or(tail.len(), |n| n + 3)
        } else if let Some(n) = tag_end(tail) {
            n
        } else {
            break;
        };
        if close {
            if let Some(at) = stack.iter().rposition(|&j| result[j].name == name) {
                for j in stack.drain(at..) {
                    result[j].end = if result[j].name == name { pos } else { start };
                }
            }
        } else if !skip
            && !matches!(
                name,
                "area"
                    | "base"
                    | "br"
                    | "col"
                    | "embed"
                    | "hr"
                    | "img"
                    | "input"
                    | "link"
                    | "meta"
                    | "param"
                    | "source"
                    | "track"
                    | "wbr"
            )
        {
            if let Some(&j) = stack.last()
                && ((result[j].name == "p"
                    && (container(name) || unit(name))
                    && !matches!(name, "img" | "video" | "picture"))
                    || (result[j].name == "head" && (name == "body" || unit(name))))
            {
                result[j].end = start;
                stack.pop();
            }
            stack.push(result.len());
        }
        result.push(Tag {
            name,
            open: start..pos,
            end: pos,
            skip,
            close,
            summary: None,
        });
        if !close && matches!(name, "script" | "style" | "textarea" | "title") {
            let rest = &raw[pos..];
            let closing = format!("</{name}");
            pos += rest
                .match_indices(&closing)
                .find(|(n, _)| {
                    rest[n + closing.len()..]
                        .starts_with(|c: char| c == '>' || c.is_ascii_whitespace())
                })
                .map_or(rest.len(), |(n, _)| n);
        }
    }
    for j in stack {
        result[j].end = raw.len()
    }
    result
}

fn container(name: &str) -> bool {
    matches!(
        name,
        "html"
            | "body"
            | "main"
            | "article"
            | "section"
            | "div"
            | "aside"
            | "header"
            | "footer"
            | "address"
            | "fieldset"
    )
}
fn unit(name: &str) -> bool {
    matches!(
        name,
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "nav"
            | "figure"
            | "ul"
            | "ol"
            | "dl"
            | "table"
            | "pre"
            | "blockquote"
            | "details"
            | "form"
            | "hr"
            | "img"
            | "video"
            | "picture"
    )
}

pub fn index(raw: &str) -> Index {
    build(raw, &raw.to_ascii_lowercase())
}
fn build(raw: &str, lower: &str) -> Index {
    let mut tags = tags(lower);
    let mut positions = HashMap::<&str, VecDeque<usize>>::new();
    for (i, tag) in tags.iter().enumerate().filter(|(_, t)| !t.close && !t.skip) {
        positions.entry(tag.name).or_default().push_back(i);
    }
    let mut out = Index::default();
    let doc = Html::parse_document(raw);
    for el in doc
        .root_element()
        .descendants()
        .filter_map(ElementRef::wrap)
    {
        let name = el.value().name();
        let Some(i) = positions.get_mut(name).and_then(VecDeque::pop_front) else {
            continue;
        };
        let tag = &mut tags[i];
        if hidden(el) {
            tag.skip = true;
            continue;
        }
        if name == "details" {
            tag.summary = Some(
                el.child_elements()
                    .find(|e| e.value().name() == "summary")
                    .map(|s| words(&contents(s)))
                    .unwrap_or_else(|| "Details".into()),
            );
        }
        let level = matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
            .then(|| (name.as_bytes()[1] - b'0') as usize);
        let mut names = ids(el).peekable();
        if level.is_none() && names.peek().is_none() {
            continue;
        }
        if el.ancestors().filter_map(ElementRef::wrap).any(hidden) {
            continue;
        }
        let offset = tag.open.start;
        out.landmarks.push(Landmark {
            offset,
            level,
            id: names.next().unwrap_or_default(),
            title: if level.is_some() {
                words(&contents(el))
            } else {
                String::new()
            },
        });
        out.landmarks.extend(names.map(|id| Landmark {
            offset,
            level: None,
            id,
            title: String::new(),
        }));
        if name == "a" && el.children().next().is_none() {
            tag.skip = true
        }
    }
    let mut cursor = raw.len() - raw.trim_start_matches('\u{feff}').len();
    let mut insertion = cursor;
    let mut inline_end = cursor;
    let text = |range: Range<usize>, blocks: &mut Vec<Range<usize>>| {
        let piece = &raw[range.clone()];
        if !piece.trim().is_empty() {
            blocks.push(range.end - piece.trim_start().len()..range.start + piece.trim_end().len());
        }
    };
    for t in tags {
        if t.open.start < cursor || t.open.start < inline_end {
            continue;
        }
        if t.name == "body" && !t.close {
            insertion = t.open.end;
        }
        if !t.skip && !container(t.name) && !unit(t.name) {
            inline_end = t.end;
            continue;
        }
        text(cursor..t.open.start, &mut out.blocks);
        if !t.close && !t.skip && unit(t.name) {
            if let Some(summary) = t.summary {
                out.summaries.insert(out.blocks.len(), summary);
            }
            out.blocks.push(t.open.start..t.end);
        }
        cursor = if t.skip || unit(t.name) {
            t.end
        } else {
            t.open.end
        };
    }
    text(cursor..raw.len(), &mut out.blocks);
    if out.blocks.is_empty() {
        out.blocks.push(insertion..insertion)
    }
    out
}
