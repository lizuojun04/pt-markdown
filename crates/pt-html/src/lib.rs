//! HTML5 tree to semantic events. HTML text never passes through Markdown syntax.
#![forbid(unsafe_code)]

use pt_document::{Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Section, Tag, TagEnd};
use scraper::{ElementRef, Html};

pub fn parse(source: &str) -> Result<Vec<Section>, String> {
    let doc = Html::parse_document(source);
    let mut page = Page::default();
    page.element(doc.root_element(), 0)?;
    page.boundary();
    if !page.current.anchors.is_empty() {
        page.sections.push(page.current);
    }
    Ok(page.sections)
}

#[derive(Default)]
struct Page {
    sections: Vec<Section>,
    current: Section,
    nested: usize,
    cell: bool,
    space: bool,
    occupied: bool,
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n'))
        .collect()
}
fn words(s: &str) -> String {
    clean(s)
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn target(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control()).collect()
}
fn hidden(el: ElementRef<'_>) -> bool {
    el.attr("hidden").is_some()
        || matches!(
            el.value().name(),
            "head"
                | "script"
                | "style"
                | "template"
                | "iframe"
                | "object"
                | "embed"
                | "title"
                | "canvas"
                | "noscript"
        )
        || el.attr("style").is_some_and(|style| {
            style.split(';').any(|rule| {
                rule.split_once(':').is_some_and(|(name, value)| {
                    name.trim().eq_ignore_ascii_case("display")
                        && value.trim().eq_ignore_ascii_case("none")
                })
            })
        })
}
fn contents(el: ElementRef<'_>) -> String {
    el.descendants()
        .filter_map(|node| {
            let text = node.value().as_text()?;
            (!node
                .ancestors()
                .filter_map(ElementRef::wrap)
                .take_while(|e| *e != el)
                .any(hidden))
            .then_some(text.text.as_ref())
        })
        .collect()
}

impl Page {
    fn emit(&mut self, event: Event<'static>) {
        self.current.events.push(event);
    }

    fn boundary(&mut self) {
        if self.occupied {
            self.emit(if self.cell {
                Event::InlineHtml("<br>".into())
            } else {
                Event::End(TagEnd::Paragraph)
            });
        }
        self.occupied = false;
        self.space = false;
        if self.nested == 0 && !self.current.events.is_empty() {
            self.sections.push(std::mem::take(&mut self.current));
        }
    }

    fn whitespace(&mut self) {
        if self.space && self.occupied {
            self.emit(Event::Text(" ".into()));
        }
        self.space = false;
    }

    fn text(&mut self, s: &str) {
        self.space |= s.starts_with(|c: char| c.is_ascii_whitespace());
        let content = words(s);
        if !content.is_empty() {
            self.whitespace();
            self.emit(Event::Text(content.into()));
            self.occupied = true;
        }
        self.space |= s.ends_with(|c: char| c.is_ascii_whitespace());
    }

    fn children(&mut self, el: ElementRef<'_>, depth: usize) -> Result<(), String> {
        for child in el.children() {
            if let Some(child) = ElementRef::wrap(child) {
                if el.value().name() == "nav" && child.value().name() == "a" && self.occupied {
                    self.space = true;
                }
                self.element(child, depth + 1)?;
            } else if let Some(text) = child.value().as_text() {
                self.text(text);
            }
        }
        Ok(())
    }

    fn anchor(&mut self, el: ElementRef<'_>) {
        self.current.anchors.extend(ids(el));
    }
    fn element(&mut self, el: ElementRef<'_>, depth: usize) -> Result<(), String> {
        if hidden(el) {
            return Ok(());
        }
        if depth > 192 {
            return Err("HTML nesting exceeds 192 levels".into());
        }
        let name = el.value().name();
        let block = matches!(
            name,
            "div"
                | "article"
                | "section"
                | "main"
                | "aside"
                | "nav"
                | "header"
                | "footer"
                | "p"
                | "address"
                | "figure"
                | "figcaption"
                | "details"
                | "summary"
                | "dl"
                | "dt"
                | "dd"
                | "fieldset"
                | "form"
                | "ul"
                | "ol"
                | "li"
                | "table"
                | "blockquote"
                | "pre"
                | "hr"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
        );
        if block {
            self.boundary();
        }
        self.anchor(el);
        let tag = match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if !self.cell => Some(Tag::Heading {
                level: HeadingLevel::try_from((name.as_bytes()[1] - b'0') as usize).unwrap(),
                id: el.attr("id").map(|id| target(id).into()),
                classes: vec![],
                attrs: vec![],
            }),
            "b" | "strong" | "dt" | "summary" => Some(Tag::Strong),
            "i" | "em" | "cite" | "figcaption" => Some(Tag::Emphasis),
            "del" | "s" | "strike" => Some(Tag::Strikethrough),
            "blockquote" if !self.cell => Some(Tag::BlockQuote(None)),
            "ul" | "ol" if !self.cell => Some(Tag::List((name == "ol").then(|| {
                el.attr("start")
                    .and_then(|n| n.parse::<u32>().ok())
                    .unwrap_or(1) as u64
            }))),
            "li" if !self.cell
                && el
                    .parent()
                    .and_then(ElementRef::wrap)
                    .is_some_and(|p| matches!(p.value().name(), "ol" | "ul")) =>
            {
                Some(Tag::Item)
            }
            "a" if el.attr("href").is_some() => Some(Tag::Link {
                link_type: LinkType::Inline,
                dest_url: target(el.attr("href").unwrap()).into(),
                title: "".into(),
                id: "".into(),
            }),
            _ => None,
        };
        if let Some(tag) = tag {
            self.whitespace();
            let end = tag.to_end();
            self.emit(Event::Start(tag));
            self.nested += 1;
            self.children(el, depth)?;
            self.nested -= 1;
            self.emit(Event::End(end));
            if block && !matches!(end, TagEnd::Strong | TagEnd::Emphasis) {
                self.occupied = false;
            }
        } else {
            match name {
                "br" => {
                    self.emit(Event::InlineHtml("<br>".into()));
                    self.occupied = false;
                    self.space = false;
                }
                "hr" if !self.cell => self.emit(Event::Rule),
                "img" | "video" => {
                    let alt = words(el.attr("alt").unwrap_or(""));
                    let src = el.attr("src").or_else(|| {
                        el.child_elements()
                            .find(|e| e.value().name() == "source")
                            .and_then(|e| e.attr("src"))
                    });
                    if let Some(src) = src.filter(|s| !s.trim().is_empty()) {
                        self.whitespace();
                        self.emit(Event::Start(Tag::Image {
                            link_type: LinkType::Inline,
                            dest_url: target(src).into(),
                            title: "".into(),
                            id: "".into(),
                        }));
                        self.emit(Event::Text(alt.into()));
                        self.emit(Event::End(TagEnd::Image));
                        self.occupied = true;
                    } else {
                        self.text(&alt);
                    }
                }
                "table" if !self.cell => self.table(el, depth)?,
                "pre" if !self.cell => {
                    let code = el
                        .child_elements()
                        .find(|e| e.value().name() == "code")
                        .unwrap_or(el);
                    let lang = code
                        .value()
                        .classes()
                        .find_map(|v| {
                            v.strip_prefix("language-")
                                .or_else(|| v.strip_prefix("lang-"))
                        })
                        .unwrap_or("text");
                    self.emit(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(
                        target(lang).into(),
                    ))));
                    self.emit(Event::Text(clean(&contents(el)).into()));
                    self.emit(Event::End(TagEnd::CodeBlock));
                }
                "code" | "kbd" | "samp" | "pre" => self.control(words(&contents(el))),
                "input" | "button" | "select" | "textarea" => self.form(el),
                "u" | "ins" | "mark" | "sub" | "sup" => {
                    self.whitespace();
                    self.emit(Event::InlineHtml(format!("<{name}>").into()));
                    self.children(el, depth)?;
                    self.emit(Event::InlineHtml(format!("</{name}>").into()));
                }
                _ => self.children(el, depth)?,
            }
        }
        if block {
            self.boundary();
        }
        Ok(())
    }

    fn control(&mut self, s: String) {
        self.whitespace();
        self.emit(Event::Code(s.into()));
        self.occupied = true;
    }

    fn form(&mut self, el: ElementRef<'_>) {
        let kind = el.attr("type").unwrap_or("text").to_ascii_lowercase();
        let label = match el.value().name() {
            "button" | "textarea" => words(&contents(el)),
            "select" => {
                let options = || {
                    el.descendent_elements()
                        .filter(|e| e.value().name() == "option")
                };
                options()
                    .find(|e| e.attr("selected").is_some())
                    .or_else(|| options().next())
                    .map(|e| words(&contents(e)))
                    .unwrap_or_default()
            }
            _ => match kind.as_str() {
                "hidden" => return,
                "password" => "••••".into(),
                "checkbox" | "radio" => {
                    self.control(
                        if el.attr("checked").is_some() {
                            "[x]"
                        } else {
                            "[ ]"
                        }
                        .into(),
                    );
                    return;
                }
                _ => words(
                    el.attr("value")
                        .filter(|s| !s.is_empty())
                        .or_else(|| el.attr("placeholder"))
                        .unwrap_or(&kind),
                ),
            },
        };
        self.control(format!("[ {label} ]"));
    }

    fn table(&mut self, el: ElementRef<'_>, depth: usize) -> Result<(), String> {
        let mut rows = vec![];
        for child in el.child_elements().filter(|e| !hidden(*e)) {
            match child.value().name() {
                "caption" => {
                    self.text(&contents(child));
                    self.boundary();
                }
                "tr" => rows.push(child),
                "thead" | "tbody" | "tfoot" => rows.extend(
                    child
                        .child_elements()
                        .filter(|e| e.value().name() == "tr" && !hidden(*e)),
                ),
                _ => {}
            }
        }
        fn cells(row: ElementRef<'_>) -> Vec<ElementRef<'_>> {
            row.child_elements()
                .filter(|e| matches!(e.value().name(), "th" | "td") && !hidden(*e))
                .collect()
        }
        let align = rows
            .first()
            .into_iter()
            .flat_map(|r| cells(*r))
            .map(|c| match c.attr("align") {
                Some("right") => Alignment::Right,
                Some("center") => Alignment::Center,
                _ => Alignment::Left,
            })
            .collect();
        self.emit(Event::Start(Tag::Table(align)));
        self.nested += 1;
        self.cell = true;
        for row in rows {
            self.anchor(row);
            self.emit(Event::Start(Tag::TableRow));
            for cell in cells(row) {
                self.anchor(cell);
                self.emit(Event::Start(Tag::TableCell));
                self.children(cell, depth + 1)?;
                self.emit(Event::End(TagEnd::TableCell));
                self.space = false;
                self.occupied = false;
            }
            self.emit(Event::End(TagEnd::TableRow));
        }
        self.emit(Event::End(TagEnd::Table));
        self.nested -= 1;
        self.cell = false;
        Ok(())
    }
}

fn ids(el: ElementRef<'_>) -> impl Iterator<Item = String> + '_ {
    let id = el.attr("id");
    id.into_iter()
        .chain(
            el.attr("name")
                .filter(|&n| el.value().name() == "a" && Some(n) != id),
        )
        .map(target)
        .filter(|id| !id.is_empty())
}

mod landmarks;
pub use landmarks::{Index, Landmark, index, landmarks};
