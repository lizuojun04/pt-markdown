use super::{Lines, template, theme, wrap_indented};
use pulldown_cmark::{Event, Options, Parser, Tag};
use ratatui::prelude::*;
use serde_json::Value;
use std::{borrow::Cow, collections::HashMap};
use unicode_width::UnicodeWidthStr;

const PURPLE: Color = Color::from_u32(0xc8a8ff);
const GROUPS: &[(&[&str], &str, Color)] = &[
    (&["Note", "Info"], "󰋽", theme::SAPPHIRE),
    (&["Tip", "Hint"], "󰌶", theme::MINT),
    (&["Important"], "󰅾", PURPLE),
    (&["Warning", "Attention"], "󰀪", theme::PEACH),
    (&["Caution"], "󰳦", theme::CORAL),
    (&["Abstract", "Summary", "TLDR"], "󰨸", theme::SAPPHIRE),
    (&["Todo"], "󰗡", theme::SAPPHIRE),
    (&["Success", "Check", "Done"], "󰄬", theme::MINT),
    (&["Question", "Help", "FAQ"], "󰘥", theme::PEACH),
    (&["Failure", "Fail", "Missing"], "󰅖", theme::CORAL),
    (&["Danger", "Error"], "󱐌", theme::CORAL),
    (&["Bug"], "󰨰", theme::CORAL),
    (&["Example"], "󰉹", PURPLE),
    (&["Quote", "Cite"], "󱆨", theme::SUBTEXT0),
];

#[derive(PartialEq)]
struct Callout {
    title: String,
    icon: String,
    color: Color,
    quote: String,
}

#[derive(PartialEq)]
pub(crate) struct Callouts(HashMap<String, Callout>);

impl Callouts {
    pub(crate) fn new(manifests: &Value) -> Self {
        let mut types = HashMap::new();
        for &(names, icon, color) in GROUPS {
            for &title in names {
                types.insert(
                    title.to_ascii_lowercase(),
                    Callout {
                        title: title.into(),
                        icon: icon.into(),
                        color,
                        quote: "▋".into(),
                    },
                );
            }
        }
        for (name, config) in manifests
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["markdown"]["callouts"].as_object())
            .flatten()
        {
            let key = name.to_ascii_lowercase();
            if !template::valid_name(&key) || !config.is_object() {
                continue;
            }
            let style = types.entry(key).or_insert_with(|| Callout {
                title: name.to_ascii_uppercase(),
                icon: "󰋽".into(),
                color: theme::SAPPHIRE,
                quote: "▋".into(),
            });
            if let Some(title) = theme::plugin_text(&config["title"]) {
                style.title = title.to_owned();
            }
            if config["icon"] == "" {
                style.icon.clear();
            } else if let Some(icon) = theme::plugin_text(&config["icon"]) {
                style.icon = icon.to_owned();
            }
            if let Some(color) = theme::explicit_color(&config["color"]) {
                style.color = color;
            }
            if let Some(quote) = theme::plugin_text(&config["quote"]) {
                style.quote = quote.to_owned();
            }
        }
        Self(types)
    }

    // Only real block-quote openers participate. Strip the heading from the
    // parser input so a following list, table or rule starts a fresh block.
    pub(super) fn prepare<'a>(
        &'a self,
        s: &'a str,
        options: Options,
    ) -> (Cow<'a, str>, HashMap<usize, Header<'a>>) {
        let mut headers = HashMap::new();
        if !s.contains("[!") || !s.contains('>') {
            return (Cow::Borrowed(s), headers);
        }
        let mut body = String::new();
        let mut last = 0;
        for (event, range) in Parser::new_ext(s, options).into_offset_iter() {
            let Event::Start(Tag::BlockQuote(native)) = event else {
                continue;
            };
            let Some(line) = s[range.start..]
                .lines()
                .next()
                .and_then(|v| v.strip_prefix('>'))
            else {
                continue;
            };
            let raw = line.trim_start_matches([' ', '\t']);
            if line.len() - raw.len() > 4 {
                continue;
            }
            let Some((name, rest)) = raw.strip_prefix("[!").and_then(|v| v.split_once(']')) else {
                continue;
            };
            if rest.starts_with(['(', '[', ':']) {
                continue;
            }
            let Some(style) = self.0.get(&name.to_ascii_lowercase()) else {
                continue;
            };
            let header = Header {
                style,
                title: rest.trim(),
            };
            headers.insert(body.len() + (range.start - last), header);
            if native.is_none() {
                body.push_str(&s[last..=range.start]);
                last = range.start + 1 + line.len();
            }
        }
        if last == 0 {
            (Cow::Borrowed(s), headers)
        } else {
            body.push_str(&s[last..]);
            (Cow::Owned(body), headers)
        }
    }
}

pub(super) struct Header<'a> {
    style: &'a Callout,
    title: &'a str,
}

impl Header<'_> {
    fn label(&self) -> String {
        let mut label = self.style.icon.clone();
        if !label.is_empty() {
            label.push(' ');
        }
        if self.title.is_empty() {
            label.push_str(&self.style.title);
        } else if !self
            .title
            .contains(['&', '<', '*', '_', '`', '[', '=', '\t', '$'])
        {
            label.push_str(self.title);
        } else {
            // Read inline text after markup and math escaping, keeping a single title style.
            let title = pt_markdown::prepare_inline(self.title, Options::empty());
            for event in Parser::new(&title) {
                if let Event::Text(text) | Event::Code(text) = event {
                    label.push_str(&text);
                }
            }
            label = super::clean(&pt_markdown::cell_source(&label));
        }
        label
    }
}

pub(super) fn quote(
    header: Option<Header<'_>>,
    width: usize,
    body: impl FnOnce(usize) -> Lines,
) -> Lines {
    let (rail, color) = header.as_ref().map_or(("▋", theme::TEAL), |h| {
        (h.style.quote.as_str(), h.style.color)
    });
    let margin = rail.width() + 1;
    let inner = if width > margin {
        width - margin
    } else {
        width
    };
    let mut lines = vec![];
    if let Some(h) = header {
        let icon = &h.style.icon;
        let indent = icon.width() + usize::from(!icon.is_empty());
        lines = wrap_indented(
            Line::from(h.label()).fg(color).bold(),
            inner,
            if inner >= indent + 2 { indent } else { 0 },
        );
    }
    lines.extend(body(inner));
    if width > margin {
        let prefix = if rail == "▋" {
            "▋ ".fg(color)
        } else {
            format!("{rail} ").fg(color)
        };
        for row in &mut lines {
            row.spans.insert(0, prefix.clone());
        }
    }
    lines
}
