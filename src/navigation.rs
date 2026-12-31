//! File-level navigation independent of the viewport, filesystem and key bindings.
use std::{borrow::Cow, collections::HashMap};
mod links;
pub use links::Link;
pub(crate) use links::Links;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Heading(usize),
    Html,
    Definition,
    Reference,
}

#[derive(Debug)]
pub struct Entry {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub offset: usize,
    pub line: usize,
}

#[derive(Default)]
pub(crate) struct Slugs(HashMap<String, usize>);

impl Slugs {
    pub fn next(&mut self, title: &str) -> String {
        let base: String = title
            .trim()
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '\u{300}'..='\u{36f}'))
            .map(|c| if c == ' ' { '-' } else { c })
            .collect();
        let Some(&previous) = self.0.get(&base) else {
            self.0.insert(base.clone(), 0);
            return base;
        };
        let mut n = previous;
        loop {
            n += 1;
            let id = format!("{base}-{n}");
            if !self.0.contains_key(&id) {
                self.0.insert(base, n);
                self.0.insert(id.clone(), 0);
                return id;
            }
        }
    }
}

#[derive(Default)]
pub struct Catalog {
    entries: Vec<Entry>,
    lookup: HashMap<String, usize>,
    notes: Vec<(usize, usize, String)>,
    headings: Vec<usize>,
}

impl Catalog {
    pub fn same_notes(&self, other: &Self) -> bool {
        self.notes == other.notes
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn find(&self, id: &str) -> Option<usize> {
        self.lookup.get(id).copied()
    }

    /// Translate a global entry into a row in a separately rendered source slice.
    /// Its title can repeat outside this slice, so use heading order rather than a local slug.
    pub fn row(&self, index: usize, start: usize, layout: &crate::Document) -> Option<usize> {
        let h = self.entries.get(index)?;
        if h.offset < start {
            return None;
        }
        match h.kind {
            Kind::Heading(_) => {
                let ordinal = self.headings.partition_point(|&p| p < h.offset)
                    - self.headings.partition_point(|&p| p < start);
                layout.heading_row(ordinal)
            }
            Kind::Reference => {
                let first = self.entries.partition_point(|x| x.offset < start);
                let n = self.entries[first..index]
                    .iter()
                    .filter(|x| x.kind == Kind::Reference && x.title.eq_ignore_ascii_case(&h.title))
                    .count();
                let dest = format!("#fn-{}", h.id.strip_prefix("fnref-")?.split('-').next()?);
                let mut seen = std::collections::HashSet::new();
                layout
                    .links(0..layout.height())
                    .iter()
                    .filter(|l| l.target.as_ref() == dest && seen.insert(l.id))
                    .nth(n)
                    .map(|l| l.row)
            }
            _ => layout.anchor_row(&h.id),
        }
    }

    pub(crate) fn from_html(text: &str, landmarks: Vec<pt_html::Landmark>) -> Self {
        let mut map = Self::default();
        for h in landmarks {
            map.add(
                h.level.map_or(Kind::Html, Kind::Heading),
                h.offset,
                h.id,
                h.title,
            );
        }
        map.finish(text);
        map
    }
    pub fn html(text: &str) -> Self {
        Self::from_html(text, pt_html::landmarks(text))
    }
    pub fn markdown(text: &str, index: &pt_markdown::Index) -> Self {
        let mut map = Self::default();
        for h in &index.headings {
            map.add(
                Kind::Heading(h.level),
                h.offset,
                h.id.clone().unwrap_or_default(),
                h.title.clone(),
            );
        }
        for range in &index.html {
            map.add_html(&text[range.clone()], range.start);
        }
        let mut numbers = HashMap::new();
        for note in index.notes.iter().filter(|note| !note.definition) {
            let n = numbers.len() + 1;
            numbers.entry(note.name.to_lowercase()).or_insert((n, 0));
        }
        for note in &index.notes {
            let n = numbers.len() + 1;
            let (number, count) = numbers.entry(note.name.to_lowercase()).or_insert((n, 0));
            let (kind, id, replacement) = if note.definition {
                (
                    Kind::Definition,
                    format!("fn-{number}"),
                    format!("[^{number}]"),
                )
            } else {
                *count += 1;
                let suffix = if *count == 1 {
                    String::new()
                } else {
                    format!("-{count}")
                };
                (
                    Kind::Reference,
                    format!("fnref-{number}{suffix}"),
                    format!("[&#91;{number}&#93;](#fn-{number})"),
                )
            };
            map.notes.push((note.offset, note.end, replacement));
            map.add(kind, note.offset, id, note.name.clone());
        }
        map.finish(text);
        map
    }
    /// Only replace parser-confirmed notes. A standalone paragraph otherwise
    /// lacks the definitions the GFM parser needs to recognize its references.
    pub fn block<'a>(&self, raw: &'a str, offset: usize) -> Cow<'a, str> {
        let mut next = 0;
        let mut text = String::new();
        let start = self.notes.partition_point(|n| n.0 < offset);
        for (from, to, replacement) in &self.notes[start..] {
            if *to > offset + raw.len() {
                break;
            }
            text.push_str(&raw[next..from - offset]);
            text.push_str(replacement);
            next = to - offset;
        }
        if next == 0 {
            return raw.into();
        }
        text.push_str(&raw[next..]);
        text.into()
    }
    fn add_html(&mut self, raw: &str, base: usize) {
        for h in pt_html::landmarks(raw) {
            self.add(
                h.level.map_or(Kind::Html, Kind::Heading),
                base + h.offset,
                h.id,
                h.title,
            )
        }
    }
    fn add(&mut self, kind: Kind, offset: usize, id: String, title: String) {
        self.entries.push(Entry {
            kind,
            offset,
            id,
            title,
            line: 0,
        })
    }
    fn finish(&mut self, text: &str) {
        self.entries.sort_by_key(|h| h.offset);
        let (mut line, mut prev) = (1, 0);
        let mut slugs = Slugs::default();
        for (i, h) in self.entries.iter_mut().enumerate() {
            if matches!(h.kind, Kind::Heading(_)) {
                self.headings.push(h.offset);
                if h.id.is_empty() {
                    h.id = slugs.next(&h.title)
                }
            }
            line += text.as_bytes()[prev..h.offset]
                .iter()
                .filter(|&&b| b == b'\n')
                .count();
            prev = h.offset;
            h.line = line;
            self.lookup.entry(h.id.clone()).or_insert(i);
        }
        for (i, h) in self.entries.iter().enumerate() {
            let prefix = match h.kind {
                Kind::Definition => "fn-",
                Kind::Reference => "fnref-",
                _ => continue,
            };
            self.lookup
                .entry(format!("{prefix}{}", h.title))
                .or_insert(i);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    Local { path: String, fragment: String },
    Web(String),
}

pub fn target(url: &str) -> Option<Target> {
    if url.is_empty() || url.chars().any(char::is_control) {
        return None;
    }
    if let Some((scheme, rest)) = url.split_once("://")
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
    {
        return (!rest.starts_with(['/', '?', '#']) && !rest.is_empty())
            .then(|| Target::Web(url.into()));
    }
    let (path, id) = url.split_once('#').unwrap_or((url, ""));
    let path = path.split('?').next()?;
    let path = if let Some(file) = path.strip_prefix("file://") {
        let file = file.strip_prefix("localhost").unwrap_or(file);
        if !file.starts_with('/') {
            return None;
        }
        file
    } else {
        if path.starts_with("//") || path.split('/').next()?.contains(':') {
            return None;
        }
        path
    };
    let decode = |s: &str| {
        let value = percent_encoding::percent_decode_str(s).decode_utf8().ok()?;
        (!value.chars().any(char::is_control)).then(|| value.into_owned())
    };
    Some(Target::Local {
        path: decode(path)?,
        fragment: decode(id)?,
    })
}

pub fn line_range(id: &str) -> Option<std::ops::RangeInclusive<usize>> {
    let id = id.strip_prefix('L')?;
    let (a, b) = id.split_once('-').unwrap_or((id, id));
    let b = b.strip_prefix('L').unwrap_or(b);
    if !a.bytes().chain(b.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let start = a.parse().ok()?;
    let end = b.parse().ok()?;
    (start > 0 && end >= start).then_some(start..=end)
}
