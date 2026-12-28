//! Ephemeral presence uses source bytes in both views. Remote offsets may refer
//! to an older revision, so clamp at render time after every local edit.
use super::*;
use gpui::{Hsla, Rgba, hsla};

pub(super) struct Peer {
    selection: Range<usize>,
    caret: usize,
    color: Hsla,
    highlight: u32,
}

impl Editor {
    pub fn presence(&self) -> (usize, usize) {
        (self.anchor, self.caret)
    }

    pub fn set_peers(&mut self, mut peers: Vec<(String, usize, usize)>, cx: &mut Context<Self>) {
        peers.sort_unstable();
        peers.dedup_by(|a, b| a.0 == b.0);
        if self.peers != peers {
            self.peers = peers;
            cx.notify();
        }
    }

    pub(super) fn collaborators(&self, theme: &Theme) -> Vec<Peer> {
        self.peers
            .iter()
            .map(|(id, anchor, caret)| Peer::new(&self.text, id, *anchor, *caret, theme))
            .collect()
    }
}

impl Peer {
    fn new(text: &str, id: &str, anchor: usize, caret: usize, theme: &Theme) -> Self {
        let anchor = text.floor_char_boundary(anchor);
        let caret = text.floor_char_boundary(caret);
        let accent = Hsla::from(rgb(theme.accent));
        let bg = rgb(theme.bg);
        let hash = id.bytes().fold(0u32, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(byte.into())
        });
        // Rotate away from the local cursor hue. Keep enough contrast on both
        // appearances without requiring a new palette in every theme file.
        let hue = (accent.h + (40 + hash % 280) as f32 / 360.).fract();
        let lightness = if Hsla::from(bg).l > 0.5 { 0.38 } else { 0.7 };
        let color = hsla(hue, accent.s.clamp(0.65, 0.85), lightness, 1.);
        let highlight = u32::from(bg.blend(Rgba::from(color).opacity(0.25))) >> 8;
        Self {
            selection: anchor.min(caret)..anchor.max(caret),
            caret,
            color,
            highlight,
        }
    }
}

pub(super) fn project(
    mut runs: Vec<Run>,
    peers: &[Peer],
    display: impl Fn(usize) -> usize,
    on_line: impl Fn(usize) -> bool,
) -> (Vec<Run>, Vec<(usize, Hsla)>) {
    let mut cursors = Vec::new();
    for peer in peers {
        if !peer.selection.is_empty() {
            let range = display(peer.selection.start)..display(peer.selection.end);
            runs = overlay(runs, range, peer.highlight);
        }
        if on_line(peer.caret) {
            cursors.push((display(peer.caret), peer.color));
        }
    }
    (runs, cursors)
}

pub(super) fn paint(window: &mut Window, layout: &TextLayout, cursors: Vec<(usize, Hsla)>) {
    for (offset, color) in cursors {
        if let Some(pos) = layout.position_for_index(offset) {
            let top = pos + point(px(0.), px(1.));
            window.paint_quad(fill(
                Bounds::new(top, size(px(2.), layout.line_height() - px(3.))),
                color,
            ));
            window.paint_quad(fill(Bounds::new(top, size(px(6.), px(3.))), color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synapbuddy_core::markdown::live;

    #[test]
    fn stale_offsets_clamp_and_live_projects_backwards_source_selection() {
        let theme = Theme::resolve(
            crate::design::Mode::System,
            gpui::WindowAppearance::Dark,
            "",
        )
        .unwrap();
        let text = "# Title\n**📝** body";
        let lines = live::project(text);
        let start = text.find('📝').unwrap();
        let peer = Peer::new(text, "one", usize::MAX, start + 1, &theme);
        assert_eq!(peer.caret, start);
        assert_eq!(peer.selection, start..text.len());
        let peers = [peer];
        let (first, cursors) = project(
            vec![],
            &peers,
            |i| lines[0].display(i),
            |i| i < lines[1].source.start,
        );
        assert!(first.is_empty() && cursors.is_empty());
        let (second, cursors) = project(
            vec![],
            &peers,
            |i| lines[1].display(i),
            |i| i >= lines[1].source.start,
        );
        assert_eq!(cursors[0].0, 0);
        assert_eq!(second[0].0, 0..lines[1].text.len());
        let (source, cursors) = project(vec![], &peers, |i| i, |_| true);
        assert_eq!(source[0].0, start..text.len());
        assert_eq!(cursors[0].0, start);
    }
}
