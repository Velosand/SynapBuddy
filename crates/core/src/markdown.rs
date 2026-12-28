//! SynapBuddy Markdown (SBM). The text is authoritative. All offsets are UTF-8 bytes.
//! Rendered text is a projection; edit original ranges rather than serializing this tree.
pub mod live;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Deserialize;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// Top-level source range, excluding the trailing line break.
    pub range: Range<usize>,
    pub kind: BlockKind,
    /// Plain content for display, never written back to disk.
    pub text: String,
    /// Disjoint inline styles in display text coordinates.
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    List,
    Quote,
    Callout,
    Code(String),
    Divider,
    Table,
    Embed(Embed),
    Unknown(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Embed {
    pub kind: String,
    pub id: String,
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

fn events(source: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    let opts = Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_WIKILINKS;
    Parser::new_ext(source, opts).into_offset_iter()
}

fn container_style(tag: &Tag<'_>, mut style: Style) -> Style {
    match tag {
        Tag::Heading { .. } | Tag::Strong | Tag::TableHead => style.bold = true,
        Tag::Emphasis | Tag::BlockQuote(_) => style.italic = true,
        Tag::Strikethrough => style.strike = true,
        Tag::CodeBlock(_) => style.code = true,
        Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
            style.link = Some(dest_url.to_string())
        }
        _ => {}
    }
    style
}

/// Inline styles in original source coordinates for the live editor. Keep the
/// punctuation visible, so selection, IME and the caret use the same string.
pub fn live_spans(source: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut stack = Vec::new();
    for (event, range) in events(source) {
        let mut style = stack.last().cloned().unwrap_or_default();
        match event {
            Event::Start(tag) => stack.push(container_style(&tag, style)),
            Event::End(_) => {
                stack.pop();
            }
            Event::Code(_) | Event::Text(_) => {
                if matches!(event, Event::Code(_)) {
                    style.code = true;
                }
                if style != Style::default() && !range.is_empty() {
                    spans.push(Span { range, style });
                }
            }
            _ => {}
        }
    }
    spans
}

/// Restrict names to a portable subset shared by the browser and OS backends.
/// The caller checks the enclosing directory and extension separately.
pub fn valid_asset_stem(stem: &str) -> bool {
    if stem.is_empty()
        || stem.len() > 160
        || !stem
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return false;
    }
    let upper = stem.to_uppercase();
    !matches!(upper.as_str(), "CON" | "NUL" | "AUX" | "PRN")
        && !["COM", "LPT"].iter().any(|prefix| {
            upper
                .strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && s.chars().all(char::is_numeric))
        })
}

/// Read a top-level fenced extension only when it is complete. Unknown keys
/// remain in the original text for other clients and future versions.
fn fenced(info: &str, raw: &str) -> BlockKind {
    fn default_version() -> u32 {
        1
    }
    #[derive(Deserialize)]
    struct Reference {
        id: String,
        source: String,
        #[serde(default = "default_version")]
        version: u32,
    }
    let Some(kind) = info.strip_prefix("synap:") else {
        return BlockKind::Code(info.to_owned());
    };
    let unknown = || BlockKind::Unknown(info.to_owned());
    let (dir, suffix) = match kind {
        "table" => ("data/", ".table.json"),
        "drawing" => ("drawings/", ".drawing.json"),
        "canvas" => ("canvases/", ".canvas.json"),
        _ => return unknown(),
    };
    let Some((opener, rest)) = raw.split_once('\n') else {
        return unknown();
    };
    let Some((json, closer)) = rest.rsplit_once('\n') else {
        return unknown();
    };
    let marker = if opener.trim_start().starts_with('~') {
        '~'
    } else {
        '`'
    };
    let count = opener
        .trim_start()
        .chars()
        .take_while(|c| *c == marker)
        .count();
    let fence = closer.trim_start_matches(' ');
    let indent = closer.len() - fence.len();
    let fence = fence.trim_end_matches([' ', '\t']);
    if indent > 3 || fence.len() < count || !fence.chars().all(|c| c == marker) {
        return unknown();
    }
    let Ok(reference) = serde_json::from_str::<Reference>(json) else {
        return unknown();
    };
    let Reference {
        id,
        source,
        version,
    } = reference;
    let valid_path = source
        .strip_prefix(dir)
        .and_then(|path| path.strip_suffix(suffix))
        .is_some_and(valid_asset_stem);
    if id.trim().is_empty() || version != 1 || !valid_path {
        return unknown();
    }
    BlockKind::Embed(Embed {
        kind: kind.to_owned(),
        id,
        source,
    })
}

fn classify(tag: &Tag<'_>, raw: &str) -> BlockKind {
    match tag {
        Tag::Heading { level, .. } => BlockKind::Heading(*level as u8),
        Tag::BlockQuote(Some(_)) => BlockKind::Callout,
        Tag::BlockQuote(None) => BlockKind::Quote,
        Tag::List(_) => BlockKind::List,
        Tag::Table(_) => BlockKind::Table,
        Tag::HtmlBlock => BlockKind::Unknown("html".into()),
        Tag::CodeBlock(CodeBlockKind::Fenced(info)) => fenced(info.trim(), raw),
        Tag::CodeBlock(CodeBlockKind::Indented) => BlockKind::Code(String::new()),
        _ => BlockKind::Paragraph,
    }
}

impl Block {
    fn push(&mut self, text: &str, style: Style) {
        let start = self.text.len();
        self.text.push_str(text);
        if !text.is_empty() && style != Style::default() {
            self.spans.push(Span {
                range: start..self.text.len(),
                style,
            });
        }
    }

    fn newline(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}

/// Parse the document body, leaving front matter to the workspace adapter.
pub fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut stack = Vec::new();
    let mut lists = Vec::new();
    for (event, range) in events(source) {
        if stack.is_empty() {
            let raw = source[range.clone()].trim_end_matches(['\r', '\n']);
            let kind = match &event {
                Event::Start(tag) => classify(tag, raw),
                Event::Rule => BlockKind::Divider,
                _ => continue,
            };
            blocks.push(Block {
                range: range.start..range.start + raw.len(),
                kind,
                text: String::new(),
                spans: Vec::new(),
            });
        }
        let block = blocks
            .last_mut()
            .expect("a root event precedes inline events");
        let style = stack.last().cloned().unwrap_or_default();
        match event {
            Event::Start(tag) => {
                match tag {
                    Tag::List(start) => lists.push(start),
                    Tag::Item => {
                        block.newline();
                        block
                            .text
                            .push_str(&"  ".repeat(lists.len().saturating_sub(1)));
                        if let Some(Some(n)) = lists.last_mut() {
                            block.text.push_str(&format!("{n}. "));
                            *n = n.saturating_add(1);
                        } else {
                            block.text.push_str("• ");
                        }
                    }
                    Tag::TableCell if !block.text.is_empty() && !block.text.ends_with('\n') => {
                        block.text.push_str("  |  ");
                    }
                    _ => {}
                }
                stack.push(container_style(&tag, style));
            }
            Event::End(tag) => {
                stack.pop();
                match tag {
                    TagEnd::List(_) => {
                        lists.pop();
                    }
                    TagEnd::TableHead | TagEnd::TableRow | TagEnd::Paragraph
                        if !stack.is_empty() =>
                    {
                        block.newline()
                    }
                    _ => {}
                }
                if stack.is_empty() {
                    if matches!(block.kind, BlockKind::Unknown(_)) {
                        block.text = source[block.range.clone()].to_owned();
                        block.spans.clear();
                    } else if block.text.ends_with('\n')
                        && !matches!(block.kind, BlockKind::Code(_))
                    {
                        block.text.pop();
                        // A terminal newline can be part of a styled leaf
                        // (e.g. code inside a quote), not just layout spacing.
                        if let Some(last) = block.spans.last_mut() {
                            last.range.end = last.range.end.min(block.text.len());
                            if last.range.is_empty() {
                                block.spans.pop();
                            }
                        }
                    }
                }
            }
            Event::Text(s) | Event::InlineHtml(s) | Event::Html(s) => block.push(&s, style),
            Event::Code(s) => block.push(
                &s,
                Style {
                    code: true,
                    ..style
                },
            ),
            Event::SoftBreak | Event::HardBreak => block.text.push('\n'),
            Event::TaskListMarker(done) => block.text.push_str(if done { "[x] " } else { "[ ] " }),
            _ => {}
        }
    }
    callouts(source, blocks)
}

// Coalesce explicit :::callout directives only at paragraph boundaries, so
// code samples and unclosed directives always stay available to the reader.
fn callouts(source: &str, blocks: Vec<Block>) -> Vec<Block> {
    let mut result = Vec::new();
    let mut pending = None;
    for block in blocks {
        let raw = &source[block.range.clone()];
        if block.kind == BlockKind::Paragraph {
            if raw
                .lines()
                .next()
                .is_some_and(|s| s.trim_end() == ":::callout" || s.starts_with(":::callout{"))
            {
                pending = Some((result.len(), block.range.start));
            }
            if raw.lines().next_back().is_some_and(|s| s.trim() == ":::")
                && let Some((index, start)) = pending.take()
            {
                result.truncate(index);
                let range = start..block.range.end;
                let mut lines = source[range.clone()].lines();
                let header = lines.next().unwrap_or_default();
                lines.next_back();
                let mut text = lines.collect::<Vec<_>>().join("\n");
                let mut spans = Vec::new();
                if let Some(title) = header
                    .split_once("title=\"")
                    .and_then(|(_, s)| s.split_once('"'))
                    .map(|(s, _)| s)
                    && !title.is_empty()
                {
                    text = format!("{title}\n{text}");
                    spans.push(Span {
                        range: 0..title.len(),
                        style: Style {
                            bold: true,
                            ..Style::default()
                        },
                    });
                }
                result.push(Block {
                    range,
                    kind: BlockKind::Callout,
                    text,
                    spans,
                });
                continue;
            }
        }
        result.push(block);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_ranges_are_valid_for_nested_code_and_empty_lines() {
        for source in [
            "> ~~~rs\n> hello\n> ~~~\n",
            "> ~~~\n>\n> ~~~",
            "A | B\n---|---\n | \n",
            "> _Łódź_ **🎒**\n",
            "> &#10;",
        ] {
            for block in parse(source) {
                for span in block.spans {
                    assert!(!span.range.is_empty());
                    assert!(block.text.get(span.range).is_some());
                }
            }
        }
    }

    #[test]
    fn source_edits_preserve_unrelated_bytes_and_unknown_extensions() {
        let mut source = "# First\r\n\r\n  <!-- metadata -->\r\n\r\nParagraph 🪴\r\n\r\n```synap:acme/calendar\r\n{ \"future\" : true }\r\n```\r\n".to_owned();
        let original = source.clone();
        let blocks = parse(&source);
        assert_eq!(blocks[0].kind, BlockKind::Heading(1));
        assert_eq!(blocks[2].text, "Paragraph 🪴");
        assert_eq!(
            blocks[3].kind,
            BlockKind::Unknown("synap:acme/calendar".into())
        );
        source.replace_range(blocks[2].range.clone(), "Zmieniony");
        assert_eq!(source, original.replace("Paragraph 🪴", "Zmieniony"));
    }

    #[test]
    fn names_reject_reserved_devices_or_path_separators() {
        assert!(valid_asset_stem("Łódź_2026-12"));
        for invalid in [
            "", "NUL", "prn", "aux", "cOm0", "lptⅦ", "../x", "a\\b", "A:x", "a.b", "..",
        ] {
            assert!(!valid_asset_stem(invalid));
        }
        assert!(!valid_asset_stem(&"Ż".repeat(81)));
    }

    #[test]
    fn requires_a_closed_fence_and_workspace_relative_reference() {
        let source = "~~~synap:table\n{\"id\":\"a\",\"source\":\"data/a.table.json\",\"view\":\"grid\"}\n~~~";
        let block = parse(source).remove(0);
        let BlockKind::Embed(reference) = block.kind else {
            panic!("expected embedded table")
        };
        assert_eq!(reference.source, "data/a.table.json");
        for bad in [
            source.replace("data/a", "data/../a"),
            source.replace("data/a", "drawings/a"),
            source.trim_end_matches('~').to_owned(),
            source.replace("\n~~~", "\n    ~~~"),
            source.replace("\"view\"", "\"version\":8,\"view\""),
            source.replace("~~~synap", "~~~~synap"),
        ] {
            assert!(
                matches!(parse(&bad)[0].kind, BlockKind::Unknown(_)),
                "{bad}"
            );
        }
    }

    #[test]
    fn spans_have_separate_source_and_display_coordinates() {
        let source = "**bold _italic_** [example](https://example.org) [[🪴]] ~~gone~~";
        let block = parse(source).remove(0);
        assert_eq!(block.text, "bold italic example 🪴 gone");
        for (text, spans) in [(source, live_spans(source)), (&block.text, block.spans)] {
            let italic = spans.iter().find(|s| s.style.italic).unwrap();
            assert!(italic.style.bold);
            assert_eq!(&text[italic.range.clone()], "italic");
            assert!(
                spans
                    .iter()
                    .any(|s| s.style.link.as_deref() == Some("https://example.org"))
            );
            assert!(spans.iter().any(|s| s.style.strike));
            assert!(spans.windows(2).all(|s| s[0].range.end <= s[1].range.start));
        }
    }

    #[test]
    fn reads_lists_tables_and_callouts_but_never_activates_example_code() {
        let source = "- [x] One\n- Two\n\nA | B\n---|---\n1 | 2\n\n:::callout{title=\"Check\"}\nFirst\n\nSecond\n:::\n\n````md\n```synap:table\n{}\n```\n````";
        let blocks = parse(source);
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0].kind, BlockKind::List);
        assert_eq!(blocks[0].text, "• [x] One\n• Two");
        assert_eq!(blocks[1].kind, BlockKind::Table);
        assert_eq!(blocks[2].kind, BlockKind::Callout);
        assert_eq!(blocks[2].text, "Check\nFirst\n\nSecond");
        assert_eq!(blocks[3].kind, BlockKind::Code("md".into()));
    }
}
