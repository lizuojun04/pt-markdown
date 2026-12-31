use super::{
    CodeCache, Fence, Kind, Lines, VisualLayout, callouts, clean_markdown, gap, lists, markup,
    placeholder, reference, table, theme, wrap,
};
use pt_document::{Event, Tag, TagEnd};
use ratatui::prelude::*;

pub(super) fn markdown_events(
    text: &str,
    width: usize,
    cwd: &str,
    layout: &mut VisualLayout,
    code: &mut CodeCache,
) -> Lines {
    if !text.contains("</") {
        return part(text, 0, width, cwd, layout, code);
    }
    let sections = pt_markdown::segments(text);
    if sections.len() == 1 {
        return part(text, 0, width, cwd, layout, code);
    }
    let mut lines = Vec::new();
    for span in sections {
        let segment = &text[span.clone()];
        if segment.trim().is_empty() {
            continue;
        }
        gap(&mut lines);
        let from = code.embed.marks.len();
        let chunk = part(segment, span.start, width, cwd, layout, code);
        code.embed.shift(from, lines.len());
        lines.extend(chunk);
    }
    lines
}
fn part(
    original: &str,
    base: usize,
    width: usize,
    cwd: &str,
    layout: &mut VisualLayout,
    code: &mut CodeCache,
) -> Lines {
    let renderer = layout.renderer;
    let text = original;
    let clean;
    let text = if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        clean = clean_markdown(text);
        &clean
    } else {
        text
    };
    if pt_markdown::html_document(text) {
        if renderer.record_blocks {
            code.embed.marks.push((
                crate::embed::Mark::Block(
                    base..base + original.trim_end_matches(['\n', '\r']).len(),
                ),
                0,
            ));
        }
        return html(text, width, cwd, layout, code, 0);
    }
    let options = pt_markdown::options();
    let prepared = pt_markdown::prepare(text);
    let (s, mut headers) = renderer.plugins.callouts.prepare(&prepared, options);
    let source = pt_markdown::Source::new(&s);
    let mut positions = renderer
        .record_blocks
        .then(|| super::block_map::SourceLines::new(original, &s, base));
    let registry = &renderer.plugins.fences;
    let islands = pt_markdown::inline_html(&s);
    let mut island = 0..0;
    let mut events = source
        .events()
        .filter_map(|(event, range)| {
            let span = positions
                .as_mut()
                .and_then(|m| m.block(&event, range.clone()));
            if range.start > island.start && range.start < island.end {
                return None;
            }
            if matches!(event, Event::InlineHtml(_))
                && let Some(&end) = islands.get(&range.start)
            {
                island = range.start..end;
                return Some((Event::Html(s[range.start..end].into()), range, span));
            }
            Some((event, range, span))
        })
        .map(|(event, range, span)| {
            if let Event::Start(Tag::CodeBlock(block)) = &event {
                let renderer = registry.resolve(block, &s[range]);
                return (event, Some(renderer), None, span);
            }
            let header = if matches!(event, Event::Start(Tag::BlockQuote(_))) {
                headers.remove(&range.start)
            } else {
                None
            };
            (event, None, header, span)
        });
    blocks(&mut events, width, cwd, layout, code)
}
// Space whole blocks before resolving visual placeholders. Neighbours share
// the same gap, and blocks() removes the final gap at each nesting level.
fn push_block(out: &mut Lines, block: impl IntoIterator<Item = Line<'static>>) {
    gap(out);
    out.extend(block);
    gap(out);
}

pub(super) fn blocks<'a>(
    events: &mut impl Iterator<
        Item = (
            Event<'a>,
            Option<Fence>,
            Option<callouts::Header<'a>>,
            Option<std::ops::Range<usize>>,
        ),
    >,
    width: usize,
    cwd: &str,
    layout: &mut VisualLayout<'_>,
    snippets: &mut CodeCache,
) -> Lines {
    let marks = snippets.embed.marks.len();
    let mut out = vec![];
    let mut line = Line::default();
    let mut style = Style::default();
    let mut styles = vec![];
    let mut links = Vec::new();
    let mut note = None;
    let mut heading = None;
    let mut title = None::<String>;
    let mut lists = lists::Lists::default();
    let mut fence = None;
    let mut body = String::new();
    let mut rows: Vec<Lines> = vec![];
    let mut alignment = vec![];
    let mut pictures = vec![];
    let mut injected = std::collections::VecDeque::new();
    while let Some((e, renderer, header, span)) = injected.pop_front().or_else(|| events.next()) {
        if let Some(span) = span {
            snippets
                .embed
                .marks
                .push((crate::embed::Mark::Block(span), out.len()));
        }
        let e = match e {
            Event::Text(t) if fence.is_none() && t.contains('\t') => {
                Event::Text(t.replace('\t', "    ").into())
            }
            Event::Code(t) if t.contains('\t') => Event::Code(t.replace('\t', "    ").into()),
            other => other,
        };
        if let Some((_, linked)) = pictures.last_mut()
            && matches!(&e, Event::Text(t) | Event::Code(t) if t.contains(char::is_alphanumeric))
        {
            // Prose between an original link and a new image makes them independent.
            *linked = false;
        }
        // Tight list items have no Paragraph event. Finish their text before
        // emitting previews, including punctuation following a picture link.
        if !pictures.is_empty()
            && matches!(
                e,
                Event::End(
                    TagEnd::Paragraph
                        | TagEnd::Item
                        | TagEnd::Heading(_)
                        | TagEnd::BlockQuote(_)
                        | TagEnd::FootnoteDefinition
                ) | Event::Start(
                    Tag::List(_)
                        | Tag::BlockQuote(_)
                        | Tag::CodeBlock(_)
                        | Tag::Heading { .. }
                        | Tag::Table(_)
                ) | Event::DisplayMath(_)
                    | Event::Rule
            )
        {
            lists.flush(&mut out, &mut line, width);
            for picture in layout.pictures(&mut pictures) {
                push_block(&mut out, [picture]);
            }
        }
        if let Some(label) = &mut title
            && let Event::Text(t) | Event::Code(t) | Event::InlineMath(t) = &e
        {
            label.push_str(t);
        }
        match e {
            Event::Start(Tag::HtmlBlock) => {
                let mut raw = String::new();
                for (item, _, _, _) in events.by_ref() {
                    match item {
                        Event::Html(t) => raw.push_str(&t),
                        Event::End(TagEnd::HtmlBlock) => break,
                        _ => {}
                    }
                }
                lists.flush(&mut out, &mut line, width);
                gap(&mut out);
                let body = html(&raw, width, cwd, layout, snippets, out.len());
                out.extend(body);
                gap(&mut out);
            }
            Event::Html(t) => {
                let row = out.len();
                let id = snippets.embed.push(
                    row,
                    t.as_ref().into(),
                    "html",
                    Some(crate::Format::Html),
                    crate::Presentation::Html,
                );
                let data = snippets.embed.items[id].data().clone();
                if let Ok(pt_document::Content::Sections(parts)) = &data.content {
                    for section in parts {
                        for anchor in &section.anchors {
                            snippets.embed.anchor(anchor, row)
                        }
                        for event in &section.events {
                            if !matches!(event, Event::End(TagEnd::Paragraph)) {
                                let fence = if let Event::Start(Tag::CodeBlock(block)) = event {
                                    Some(Fence::literal(block))
                                } else {
                                    None
                                };
                                injected.push_back((event.clone(), fence, None, None));
                            }
                        }
                    }
                } else {
                    line.push_span(t.into_string());
                }
                snippets.embed.end(id, row + 1);
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(vec![]),
            Event::Start(Tag::Table(a)) => {
                alignment = a;
                lists.flush(&mut out, &mut line, width)
            }
            Event::End(TagEnd::TableCell) => {
                rows.last_mut().unwrap().push(std::mem::take(&mut line))
            }
            Event::End(TagEnd::Table) => {
                lists.flush(&mut out, &mut line, width);
                let table = table::tables(&[std::mem::take(&mut rows)], width, &alignment, layout);
                push_block(&mut out, table);
            }
            Event::Start(Tag::Heading { level, id, .. }) => {
                heading = id.map(|v| v.into_string());
                title = Some(String::new());
                lists.flush(&mut out, &mut line, width);
                line.push_span(format!("{} ", "#".repeat(level as usize)).fg(theme::OVERLAY1));
                style = markup::heading(level);
            }
            Event::End(TagEnd::Heading(_)) => {
                let title = title.take().unwrap_or_default();
                snippets.embed.marks.push((
                    crate::embed::Mark::Heading(heading.take(), title),
                    out.len(),
                ));
                lists.flush(&mut out, &mut line, width);
                gap(&mut out);
                style = Style::default();
            }
            Event::Start(tag @ (Tag::Strong | Tag::Emphasis | Tag::Strikethrough)) => {
                styles.push(style);
                style = match tag {
                    Tag::Emphasis => style.italic(),
                    Tag::Strikethrough => style.crossed_out(),
                    _ => markup::strong(style),
                };
            }
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => {
                style = styles.pop().unwrap_or_default()
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let mut alt = String::new();
                while let Some((e, _, _, _)) = injected.pop_front().or_else(|| events.next()) {
                    match e {
                        Event::End(TagEnd::Image) => break,
                        Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                        _ => {}
                    }
                }
                if !rows.is_empty() && layout.interactive() {
                    let image = layout.add_cell(dest_url.to_string(), Kind::Picture);
                    table::block(&mut line, image);
                    continue;
                }
                if !alt.is_empty() || !layout.interactive() || !links.is_empty() {
                    if alt.is_empty() {
                        alt = "Image".into()
                    }
                    line.push_span(Span::styled(alt, style.fg(theme::PICTURE)));
                }
                if layout.interactive() {
                    pictures.push((dest_url.to_string(), false));
                    if pictures.len() == 1 && links.is_empty() {
                        // An explicit image without a preceding file link is a block in its own right.
                        lists.flush(&mut out, &mut line, width);
                        for picture in layout.pictures(&mut pictures) {
                            push_block(&mut out, [picture]);
                        }
                    }
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                styles.push(style);
                let picture = reference::picture(&dest_url);
                let color = if picture {
                    theme::PICTURE
                } else {
                    theme::WEB_LINK
                };
                style = style.fg(color).underlined();
                links.push((line.spans.len(), dest_url, picture, pictures.len()));
            }
            Event::End(TagEnd::Link) => {
                let (start, dest, picture, before) = links.pop().unwrap();
                if line.spans[start.min(line.spans.len())..]
                    .iter()
                    .any(placeholder)
                {
                    line.push_span(Span::styled(dest.to_string(), style));
                } else {
                    reference::finish(&mut line, start, &dest, cwd, picture);
                    if layout.interactive() && pictures.len() == before && picture {
                        if rows.is_empty() {
                            pictures.push((dest.to_string(), true));
                        } else {
                            table::block(
                                &mut line,
                                layout.add_cell(dest.to_string(), Kind::Picture),
                            );
                        }
                    }
                }
                let from = start.min(line.spans.len());
                snippets.embed.links.tag(&mut line.spans[from..], &dest);
                // Keep a navigation label and its target together when the pair fits a fresh row.
                if from >= 2
                    && lists.empty()
                    && rows.is_empty()
                    && line.spans[from - 1].content.trim().is_empty()
                    && crate::navigation::Links::marked(&line.spans[from - 2])
                    && line.width() > width
                    && line.spans[from..].iter().map(Span::width).sum::<usize>() <= width
                {
                    let link = line.spans.split_off(from);
                    line.spans.pop();
                    lists.flush(&mut out, &mut line, width);
                    line.spans = link;
                }
                style = styles.pop().unwrap_or_default();
            }
            Event::Start(Tag::List(n)) => {
                lists.flush(&mut out, &mut line, width);
                lists.start(n);
            }
            Event::End(TagEnd::List(_)) => {
                lists.end(&mut out);
                if lists.empty() {
                    gap(&mut out);
                }
            }
            Event::Start(Tag::Item) => {
                lists.flush(&mut out, &mut line, width);
                lists.item(&mut out, &mut line, width);
            }
            Event::Start(Tag::FootnoteDefinition(name)) => {
                lists.flush(&mut out, &mut line, width);
                gap(&mut out);
                snippets.embed.anchor(&format!("fn-{name}"), out.len());
                note = layout.renderer.backlinks.then(|| format!("#fnref-{name}"));
                line.push_span(format!("[{name}] ").fg(theme::SKY).bold());
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some(back) = note.take() {
                    while out.last().is_some_and(|l| l.spans.is_empty()) {
                        out.pop();
                    }
                    let tail = if line.spans.is_empty() {
                        out.last_mut().unwrap_or(&mut line)
                    } else {
                        &mut line
                    };
                    tail.push_span(" ");
                    let mut arrow = "↩".fg(theme::SKY);
                    snippets
                        .embed
                        .links
                        .tag(std::slice::from_mut(&mut arrow), &back);
                    tail.push_span(arrow);
                }
                lists.flush(&mut out, &mut line, width);
                gap(&mut out);
            }
            Event::FootnoteReference(name) => {
                let mut mark = format!("[{name}]").fg(theme::SKY);
                snippets
                    .embed
                    .links
                    .tag(std::slice::from_mut(&mut mark), &format!("#fn-{name}"));
                snippets.embed.anchor(&format!("fnref-{name}"), out.len());
                line.push_span(mark);
            }
            Event::Start(Tag::BlockQuote(_)) => {
                lists.flush(&mut out, &mut line, width);
                gap(&mut out);
                let from = snippets.embed.marks.len();
                let mut nested = 0;
                let quote = callouts::quote(header, width, |inner| {
                    let lines = blocks(events, inner, cwd, layout, snippets);
                    nested = lines.len();
                    lines
                });
                snippets.embed.shift(from, out.len() + quote.len() - nested);
                push_block(&mut out, quote);
            }
            Event::End(TagEnd::BlockQuote(_)) => break,
            Event::Start(Tag::CodeBlock(_)) => {
                lists.flush(&mut out, &mut line, width);
                fence = renderer;
            }
            Event::End(TagEnd::CodeBlock) => {
                let source = std::mem::take(&mut body);
                snippets.unprefixed = width == layout.width && lists.empty() && width >= 7;
                gap(&mut out);
                let block =
                    fence
                        .take()
                        .unwrap()
                        .render(source, width, layout, snippets, out.len());
                push_block(&mut out, block);
            }
            Event::DisplayMath(t) if rows.is_empty() => {
                lists.flush(&mut out, &mut line, width);
                let formula = layout.add(t.into_string(), Kind::Display);
                push_block(&mut out, [Line::from(formula)]);
            }
            Event::DisplayMath(t) => {
                table::block(&mut line, layout.add_cell(t.into_string(), Kind::Display));
            }
            Event::InlineMath(t) if !rows.is_empty() => {
                line.push_span(layout.add_cell(t.into_string(), Kind::Inline));
            }
            Event::InlineMath(t) => {
                if links.is_empty() {
                    line.push_span(layout.add(t.into_string(), Kind::Inline));
                } else {
                    line.push_span(Span::styled(t.into_string(), style));
                }
            }
            Event::Text(t) if fence.is_some() => body.push_str(&t),
            Event::InlineHtml(t)
                if ["<br>", "<br/>", "<br />"]
                    .iter()
                    .any(|br| t.eq_ignore_ascii_case(br)) =>
            {
                if rows.is_empty() {
                    lists.flush(&mut out, &mut line, width);
                } else {
                    line.push_span("\n");
                }
            }
            Event::InlineHtml(t) => markup::inline(&t, &mut style, &mut styles, &mut line),
            Event::Text(t)
                if line.spans.last().is_some_and(|s| s.content == "\n")
                    || (line.spans.is_empty()
                        && out.last().is_some_and(|l| l.spans.is_empty())) =>
            {
                let value = t.trim_start();
                if !value.is_empty() {
                    line.push_span(Span::styled(value.to_owned(), style));
                }
            }
            Event::Text(t) => line.push_span(Span::styled(t.into_string(), style)),
            Event::Code(t) => line.push_span(Span::styled(
                t.into_string(),
                if links.is_empty() {
                    style.fg(theme::INLINE_CODE)
                } else {
                    style
                },
            )),
            Event::TaskListMarker(checked) => line.push_span(if checked {
                "[x] ".fg(theme::TASK_DONE)
            } else {
                "[ ] ".dark_gray()
            }),
            Event::SoftBreak | Event::HardBreak if !links.is_empty() => line.push_span(" "),
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Item) => {
                lists.flush(&mut out, &mut line, width)
            }
            Event::End(TagEnd::Paragraph) => {
                lists.flush(&mut out, &mut line, width);
                if lists.empty() {
                    gap(&mut out);
                }
            }
            Event::Rule => {
                lists.flush(&mut out, &mut line, width);
                push_block(&mut out, [Line::from("─".repeat(width)).dark_gray()]);
            }
            _ => {}
        }
    }
    lists.flush(&mut out, &mut line, width);
    while out.last().is_some_and(|r| r.spans.is_empty()) {
        out.pop();
    }
    if snippets.embed.marks.len() == marks {
        return out.into_iter().flat_map(|line| wrap(line, width)).collect();
    }
    let mut lines = Vec::with_capacity(out.len());
    // Several inline elements can start on the same row, before the
    // preceding element's exclusive end. Both reflow passes walk forward.
    let targets = &mut snippets.embed.marks[marks..];
    targets.sort_by_key(|(_, row)| *row);
    let mut map = targets.iter_mut().peekable();
    for (i, row) in out.into_iter().enumerate() {
        while let Some((_, at)) = map.next_if(|(_, at)| *at <= i) {
            *at = lines.len();
        }
        lines.extend(wrap(row, width));
    }
    for (_, at) in map {
        *at = lines.len();
    }
    lines
}

pub(super) fn sections(
    sections: &[pt_document::Section],
    width: usize,
    cwd: &str,
    layout: &mut VisualLayout,
    code: &mut CodeCache,
) -> Lines {
    let mut out = vec![];
    for section in sections {
        gap(&mut out);
        for anchor in &section.anchors {
            code.embed.anchor(anchor, out.len());
        }
        let mut events = section.events.iter().cloned().map(|event| {
            let fence = if let Event::Start(Tag::CodeBlock(block)) = &event {
                Some(Fence::literal(block))
            } else {
                None
            };
            (event, fence, None, None)
        });
        let from = code.embed.marks.len();
        let body = blocks(&mut events, width, cwd, layout, code);
        code.embed.shift(from, out.len());
        out.extend(body);
    }
    if out.last().is_some_and(|l| l.spans.is_empty()) {
        out.pop();
    }
    out
}

fn html(
    raw: &str,
    width: usize,
    cwd: &str,
    layout: &mut VisualLayout,
    code: &mut CodeCache,
    row: usize,
) -> Lines {
    let id = code.embed.push(
        row,
        raw.into(),
        "html",
        Some(crate::Format::Html),
        crate::Presentation::Html,
    );
    let data = code.embed.items[id].data().clone();
    let from = code.embed.marks.len();
    let result = if let Ok(pt_document::Content::Sections(parts)) = &data.content {
        sections(parts, width, cwd, layout, code)
    } else {
        layout.renderer.code_block(raw, "html", width)
    };
    code.embed.shift(from, row);
    code.embed.end(id, row + result.len());
    result
}
