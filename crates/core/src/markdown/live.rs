//! Projection for the live editor. Every visible run refers to the original
//! UTF-8 bytes. Never serialize the projection to reconstruct a document.
use super::{BlockKind, Embed, Event, Range, Span, Tag, events, live_spans, parse};

#[derive(Debug, Default)]
pub struct Line {
    pub source: Range<usize>,
    pub text: String,
    pub spans: Vec<Span>,
    pub heading: u8,
    pub bullet: Option<String>,
    /// Source byte of the check mark, and its visible state.
    pub task: Option<(usize, bool)>,
    pub quote: bool,
    pub code: bool,
    pub divider: bool,
    pub embed: Option<Embed>,
    // Each run is a contiguous slice with a different source/display delta.
    runs: Vec<(usize, Range<usize>)>,
    pub start: usize,
}

impl Line {
    pub fn display(&self, source: usize) -> usize {
        for (start, raw) in &self.runs {
            if source <= raw.end {
                return start + source.saturating_sub(raw.start);
            }
        }
        self.text.len()
    }

    /// At a formatting boundary a selection starts inside the following
    /// run, and ends inside the preceding one.
    pub fn offset(&self, display: usize, right: bool) -> usize {
        let display = self.text.floor_char_boundary(display.min(self.text.len()));
        for (start, raw) in &self.runs {
            let end = start + raw.len();
            if display < end || (display == end && !right) {
                return raw.start + display.saturating_sub(*start);
            }
        }
        self.runs.last().map_or(self.start, |(_, raw)| raw.end)
    }

    pub fn visible(&self) -> Range<usize> {
        self.offset(0, true)..self.offset(self.text.len(), false)
    }

    fn include(&mut self, source: &str, raw: Range<usize>) {
        if raw.is_empty() {
            return;
        }
        self.runs.push((self.text.len(), raw.clone()));
        self.text.push_str(&source[raw]);
    }
}

/// Map inline markup to omitted ranges using the parser's exact offsets.
/// Unmatched punctuation and literal code stay visible and editable.
fn markup(source: &str) -> Vec<Range<usize>> {
    let mut hidden = Vec::new();
    for (event, range) in events(source) {
        let raw = &source[range.clone()];
        let delimiter = match event {
            Event::Start(Tag::Strong | Tag::Strikethrough) => 2,
            Event::Start(Tag::Emphasis) => 1,
            Event::Code(_) => raw.bytes().take_while(|b| *b == b'\x60').count(),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                let open = if raw.starts_with("[[") || raw.starts_with("![") {
                    2
                } else {
                    1
                };
                let close = if raw.starts_with('<') {
                    Some(raw.len() - 1)
                } else if raw.starts_with("[[") {
                    Some(raw.len() - 2)
                } else {
                    raw.rfind("](")
                        .or_else(|| raw.rfind("]["))
                        .or_else(|| raw.rfind(']'))
                };
                if let Some(close) = close
                    && close > open
                {
                    hidden.push(range.start..range.start + open);
                    hidden.push(range.start + close..range.end);
                }
                continue;
            }
            _ => continue,
        };
        if delimiter > 0 && raw.len() >= delimiter * 2 {
            hidden.push(range.start..range.start + delimiter);
            hidden.push(range.end - delimiter..range.end);
        }
    }
    hidden.sort_unstable_by_key(|r| r.start);
    hidden
}

fn prefix(line: &mut Line, raw: &str, kind: Option<&BlockKind>) {
    let trimmed = raw.trim_start();
    let indent = raw.len() - trimmed.len();
    let mut skip = 0;
    match kind {
        Some(BlockKind::Heading(n)) => {
            line.heading = *n;
            let rest = trimmed.trim_start_matches('#');
            if rest.len() != trimmed.len() {
                skip = indent + trimmed.len() - rest.len()
                    + usize::from(rest.starts_with([' ', '\t']));
            }
        }
        Some(BlockKind::Quote | BlockKind::Callout) => {
            line.quote = true;
            if let Some(rest) = trimmed.strip_prefix('>') {
                skip = indent + 1 + usize::from(rest.starts_with(' '));
                if rest.trim().starts_with("[!") && rest.trim().ends_with(']') {
                    skip = raw.len();
                }
            } else if trimmed.starts_with(":::") {
                skip = raw.len();
            }
        }
        Some(BlockKind::List) => {
            let marker = trimmed.split_whitespace().next().unwrap_or("");
            let ordered = marker
                .strip_suffix(['.', ')'])
                .is_some_and(|n| n.parse::<u64>().is_ok());
            if ordered || matches!(marker, "-" | "*" | "+") {
                skip = indent
                    + marker.len()
                    + usize::from(trimmed[marker.len()..].starts_with([' ', '\t']));
                line.bullet = Some(if ordered { marker.into() } else { "•".into() });
                if let Some(task) = raw[skip..].get(..3)
                    && matches!(task, "[ ]" | "[x]" | "[X]")
                    && (raw.len() == skip + 3 || raw[skip + 3..].starts_with([' ', '\t']))
                {
                    line.task = Some((line.source.start + skip + 1, task != "[ ]"));
                    skip += 3 + usize::from(raw.len() > skip + 3);
                }
            }
        }
        Some(BlockKind::Code(_)) => line.code = true,
        Some(BlockKind::Divider) => {
            line.divider = true;
            skip = raw.len();
        }
        _ => {}
    }
    line.start = line.source.start + skip;
}

pub fn project(source: &str) -> Vec<Line> {
    let blocks = parse(source);
    let spans = live_spans(source);
    let hidden = markup(source);
    let mut lines = Vec::new();
    let mut pos = 0;
    let mut index = 0;
    loop {
        while index < blocks.len() && blocks[index].range.end <= pos {
            index += 1;
        }
        let mut end = source[pos..].find('\n').map_or(source.len(), |i| pos + i);
        let last = end - usize::from(source[pos..end].ends_with('\r'));
        let block = blocks.get(index).filter(|b| b.range.start <= last);
        let mut line = Line {
            source: pos..last,
            start: pos,
            ..Default::default()
        };
        if let Some(BlockKind::Embed(reference)) = block.map(|b| &b.kind) {
            line.embed = Some(reference.clone());
            end = blocks[index].range.end;
            line.source.end = end;
            if source[end..].starts_with('\r') {
                end += 1;
            }
        } else {
            let raw = &source[pos..last];
            prefix(&mut line, raw, block.map(|b| &b.kind));
            if line.code
                && let Some(b) = block
            {
                let trim = raw.trim_start();
                if (trim.starts_with("\x60\x60\x60") || trim.starts_with("~~~"))
                    && (pos <= b.range.start || last == b.range.end)
                {
                    line.start = last;
                }
            }
            let mut cursor = line.start;
            for h in &hidden[hidden.partition_point(|r| r.start < pos)..] {
                if h.start >= last {
                    break;
                }
                if h.start > cursor {
                    line.include(source, cursor..h.start);
                }
                cursor = cursor.max(h.end.min(last));
            }
            line.include(source, cursor..last);
            for span in &spans[spans.partition_point(|s| s.range.end <= pos)..] {
                if span.range.start >= last {
                    break;
                }
                let range = line.display(span.range.start)..line.display(span.range.end);
                if !range.is_empty() {
                    line.spans.push(Span {
                        range,
                        style: span.style.clone(),
                    });
                }
            }
        }
        lines.push(line);
        if end >= source.len() {
            break;
        }
        pos = end + 1;
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn task_marker_points_to_exact_byte() {
        let text = "ź\n\n- [x] **done**\n- [ ] next";
        let lines = project(text);
        assert_eq!(lines[2].text, "done");
        assert_eq!(lines[2].task, Some((text.find('x').unwrap(), true)));
        assert_eq!(lines[3].text, "next");
        assert!(!lines[3].task.unwrap().1);
    }

    #[test]
    fn inline_offsets_keep_markers_out_of_replacements() {
        let text = "# A **Żółw** and _tea_ [link](https://a) \x60x\x60";
        let line = &project(text)[0];
        assert_eq!(line.text, "A Żółw and tea link x");
        assert_eq!(&text[line.offset(2, true)..line.offset(9, false)], "Żółw");
        for (i, _) in line.text.char_indices() {
            for right in [true, false] {
                assert_eq!(line.display(line.offset(i, right)), i);
            }
        }
    }
    #[test]
    fn embeds_are_atomic_and_blank_lines_remain_editable() {
        let text = "a\r\n\r\n\x60\x60\x60synap:table\n{\"id\":\"a\",\"source\":\"data/a.table.json\"}\n\x60\x60\x60\nb\n";
        let lines = project(text);
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[2].embed.as_ref().unwrap().kind, "table");
        assert_eq!(lines[3].text, "b");
        assert_eq!(lines.last().unwrap().start, text.len());
    }
    #[test]
    fn markup_is_context_sensitive() {
        let lines = project(
            "> **bold**\n\n- item\n\n\x60\x60\x60\n**literal**\n\x60\x60\x60\n\nx *unfinished",
        );
        assert_eq!(lines[0].text, "bold");
        assert!(lines[0].quote);
        assert_eq!(lines[2].text, "item");
        assert_eq!(lines[5].text, "**literal**");
        assert_eq!(lines[8].text, "x *unfinished");
    }
}
