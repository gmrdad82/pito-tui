use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Widget;

use super::put;
use crate::Palette;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    stops: u16,
    at: Option<u16>,
    before: Style,
    knob: Style,
    after: Style,
}

impl Track {
    pub fn new(stops: u16, at: Option<u16>, palette: &Palette) -> Self {
        Track {
            stops,
            at,
            before: palette.accent,
            knob: palette.strong,
            after: palette.line,
        }
    }

    pub fn before(mut self, style: Style) -> Self {
        self.before = style;
        self
    }

    pub fn knob(mut self, style: Style) -> Self {
        self.knob = style;
        self
    }

    pub fn after(mut self, style: Style) -> Self {
        self.after = style;
        self
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let area = area.intersection(buf.area);
        if area.height == 0 {
            return;
        }
        for k in 0..self.stops.min(area.width) {
            let (symbol, style) = match self.at.map(|at| k.cmp(&at)) {
                Some(std::cmp::Ordering::Less) => ("━", self.before),
                Some(std::cmp::Ordering::Equal) => ("●", self.knob),
                _ => ("─", self.after),
            };
            put(buf, area.x + k, area.y, symbol, style);
        }
    }
}

impl Widget for Track {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &Track {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
