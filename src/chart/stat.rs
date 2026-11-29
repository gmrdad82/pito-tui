use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Widget};

use crate::Palette;
use crate::text;

#[derive(Clone, Copy)]
pub struct Stat<'a> {
    label: &'a [&'a str],
    value: &'a [&'a str],
    foot: &'a [&'a str],
    style: Style,
    palette: Palette,
}

fn fitting<'t>(words: &[&'t str], room: usize) -> &'t str {
    words
        .iter()
        .find(|w| text::cells(w) <= room)
        .or(words.last())
        .copied()
        .unwrap_or("")
}

impl<'a> Stat<'a> {
    pub fn new(label: &'a [&'a str], value: &'a [&'a str], palette: &Palette) -> Self {
        Stat {
            label,
            value,
            foot: &[],
            style: palette.strong,
            palette: *palette,
        }
    }

    pub fn foot(mut self, foot: &'a [&'a str]) -> Self {
        self.foot = foot;
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let area = area.intersection(buf.area);
        if area.width < 4 || area.height < 3 {
            return;
        }
        let palette = &self.palette;
        Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(palette.rule)
            .render(area, buf);
        let inner = usize::from(area.width - 2);
        let label = fitting(self.label, inner.saturating_sub(2));
        if !label.is_empty() {
            let (kept, _) = text::split(label, inner.saturating_sub(2));
            buf.set_string(area.x + 1, area.y, " ", palette.muted);
            let (end, _) = buf.set_stringn(area.x + 2, area.y, kept, usize::MAX, palette.muted);
            buf.set_string(end, area.y, " ", palette.muted);
        }
        let value = fitting(self.value, inner);
        let (kept, _) = text::split(value, inner);
        let width = text::cells(kept) as u16;
        let y = area.y + 1 + (area.height - 3) / 2;
        buf.set_string(
            area.x + 1 + (area.width - 2 - width) / 2,
            y,
            kept,
            self.style.add_modifier(Modifier::BOLD),
        );
        let bottom = area.bottom() - 1;
        let under = y + 1 < bottom;
        let on_border = inner.saturating_sub(4);
        let Some(foot) = self.foot.iter().find(|w| {
            let cells = text::cells(w);
            cells > 0 && (cells <= on_border || (under && cells <= inner))
        }) else {
            return;
        };
        let cells = text::cells(foot) as u16;
        if usize::from(cells) <= on_border {
            let x = area.right() - 3 - cells;
            buf.set_string(x, bottom, " ", palette.muted);
            buf.set_string(x + 1, bottom, foot, palette.muted);
            buf.set_string(x + 1 + cells, bottom, " ", palette.muted);
        } else {
            let x = area.x + 1 + (area.width - 2 - cells) / 2;
            buf.set_string(x, y + 1, foot, palette.muted);
        }
    }
}

impl Widget for Stat<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &Stat<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
