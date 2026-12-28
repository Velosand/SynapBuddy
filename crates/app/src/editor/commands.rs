//! Byte-based source edits shared by typing, toolbar commands and undo.
use std::{collections::VecDeque, ops::Range};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Heading,
    Bullet,
    Task,
    Quote,
    Link,
    Undo,
    Redo,
}

pub type Selection = (usize, usize);

pub(super) struct Change {
    pub range: Range<usize>,
    pub insert: String,
    /// Selection after this edit. The anchor may be after the caret.
    pub next: Selection,
}

impl Change {
    pub fn replace(range: Range<usize>, text: impl Into<String>) -> Self {
        let insert = text.into();
        let end = range.start + insert.len();
        Self {
            range,
            insert,
            next: (end, end),
        }
    }

    /// Apply only this byte range. Store the inverse, not a document snapshot.
    fn apply(self, text: &mut String, selection: &mut Selection) -> Self {
        let inverse = Change {
            range: self.range.start..self.range.start + self.insert.len(),
            insert: text[self.range.clone()].to_owned(),
            next: *selection,
        };
        text.replace_range(self.range, &self.insert);
        *selection = self.next;
        inverse
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: VecDeque<Change>,
    redo: Vec<Change>,
}

impl History {
    pub fn apply(
        &mut self,
        text: &mut String,
        selection: &mut Selection,
        change: Change,
        composing: bool,
    ) {
        let extend_mark = composing
            && self
                .undo
                .back()
                .is_some_and(|last| last.range == change.range);
        let inverse = change.apply(text, selection);
        if extend_mark {
            // The input method is refining a single composition.
            if let Some(last) = self.undo.back_mut() {
                last.range.end = inverse.range.end;
            }
        } else {
            if self.undo.len() == 256 {
                self.undo.pop_front();
            }
            self.undo.push_back(inverse);
        }
        self.redo.clear();
    }

    pub fn step(&mut self, text: &mut String, selection: &mut Selection, redo: bool) -> bool {
        if redo {
            let Some(change) = self.redo.pop() else {
                return false;
            };
            self.undo.push_back(change.apply(text, selection));
        } else {
            let Some(change) = self.undo.pop_back() else {
                return false;
            };
            self.redo.push(change.apply(text, selection));
        }
        true
    }
}

pub(super) fn format_change(text: &str, range: Range<usize>, command: Format) -> Option<Change> {
    let (left, right) = match command {
        Format::Bold => ("**", "**"),
        Format::Italic => ("_", "_"),
        Format::Code => ("`", "`"),
        Format::Link => ("[", "](https://)"),
        Format::Heading => return Some(prefix_lines(text, range, "## ")),
        Format::Bullet => return Some(prefix_lines(text, range, "- ")),
        Format::Task => return Some(prefix_lines(text, range, "- [ ] ")),
        Format::Quote => return Some(prefix_lines(text, range, "> ")),
        Format::Undo | Format::Redo => return None,
    };
    let selected = &text[range.clone()];
    let (range, insert, start) =
        if text[..range.start].ends_with(left) && text[range.end..].starts_with(right) {
            let start = range.start - left.len();
            (start..range.end + right.len(), selected.to_owned(), start)
        } else if let Some(inner) = selected
            .strip_prefix(left)
            .and_then(|v| v.strip_suffix(right))
        {
            let start = range.start;
            (range, inner.to_owned(), start)
        } else {
            let start = range.start + left.len();
            let insert = format!("{left}{selected}{right}");
            let next = if command == Format::Link && !selected.is_empty() {
                let url = start + selected.len() + 2;
                (url, url + "https://".len())
            } else {
                (start, start + selected.len())
            };
            return Some(Change {
                range,
                insert,
                next,
            });
        };
    let end = start + insert.len();
    Some(Change {
        range,
        insert,
        next: (start, end),
    })
}

fn prefix_lines(text: &str, range: Range<usize>, prefix: &str) -> Change {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection ending at column zero does not include that next line.
    let end = if !range.is_empty() && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        text[range.end..]
            .find('\n')
            .map_or(text.len(), |i| range.end + i)
    };
    let original = &text[start..end];
    let remove = original.split('\n').all(|line| line.starts_with(prefix));
    let mut insert = String::new();
    for (n, line) in original.split('\n').enumerate() {
        if n > 0 {
            insert.push('\n');
        }
        if remove {
            insert.push_str(&line[prefix.len()..]);
        } else {
            insert.push_str(prefix);
            insert.push_str(line);
        }
    }
    let next = if range.is_empty() {
        let caret = if remove {
            range.start.saturating_sub(prefix.len()).max(start)
        } else {
            range.start + prefix.len()
        };
        (caret, caret)
    } else {
        (start, start + insert.len())
    };
    Change {
        range: start..end,
        insert,
        next,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_and_line_toggles_preserve_unicode_and_untouched_lines() {
        let mut text = "🐈\nŁódź\nNote\nNext".to_owned();
        let mut selection = (5, 12);
        let original = text.clone();
        let change = format_change(&text, 5..12, Format::Bold).unwrap();
        change.apply(&mut text, &mut selection);
        assert_eq!(text, "🐈\n**Łódź**\nNote\nNext");
        format_change(&text, selection.0..selection.1, Format::Bold)
            .unwrap()
            .apply(&mut text, &mut selection);
        assert_eq!(text, original);
        format_change(&text, 5..18, Format::Bullet)
            .unwrap()
            .apply(&mut text, &mut selection);
        assert_eq!(text, "🐈\n- Łódź\n- Note\nNext");
        format_change(&text, selection.0..selection.1, Format::Bullet)
            .unwrap()
            .apply(&mut text, &mut selection);
        assert_eq!(text, original);
    }

    #[test]
    fn undo_redo_restore_backward_selection_and_invalidate_old_redo() {
        let mut text = "abc".to_owned();
        let mut history = History::default();
        let mut sel = (2, 0);
        history.apply(&mut text, &mut sel, Change::replace(0..2, "👩‍💻"), false);
        assert!(history.step(&mut text, &mut sel, false));
        assert_eq!(text, "abc");
        assert_eq!(sel, (2, 0));
        assert!(history.step(&mut text, &mut sel, true));
        assert_eq!(text, "👩‍💻c");
        assert!(history.step(&mut text, &mut sel, false));
        history.apply(&mut text, &mut sel, Change::replace(0..2, "z"), false);
        assert!(!history.step(&mut text, &mut sel, true));
        assert_eq!(text, "zc");
    }

    #[test]
    fn composition_undo_is_one_edit() {
        let mut history = History::default();
        let mut text = String::new();
        let mut sel = (0, 0);
        history.apply(&mut text, &mut sel, Change::replace(0..0, "a"), false);
        history.apply(&mut text, &mut sel, Change::replace(0..1, "あ"), true);
        assert!(history.step(&mut text, &mut sel, false));
        assert!(text.is_empty());
        assert!(!history.step(&mut text, &mut sel, false));
    }
}
