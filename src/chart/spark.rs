use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use super::{Chrome, Format, LOWER, Paint, Scale, chrome_setters, known, put, written};
use crate::Palette;
use crate::text;

#[derive(Clone, Copy)]
pub struct Sparkline<'a> {
    chrome: Chrome<'a>,
    values: &'a [Option<f64>],
    paint: Paint,
    y_axis: bool,
    range: Option<(f64, f64)>,
    format: Option<Format<'a>>,
    palette: Palette,
}

impl<'a> Sparkline<'a> {
    pub fn new(values: &'a [Option<f64>], palette: &Palette) -> Self {
        Sparkline {
            chrome: Chrome::default(),
            values,
            paint: Paint::Accent,
            y_axis: false,
            range: None,
            format: None,
            palette: *palette,
        }
    }

    chrome_setters!();

    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = paint.into();
        self
    }

    pub fn y_axis(mut self, on: bool) -> Self {
        self.y_axis = on;
        self
    }

    pub fn range(mut self, lo: f64, hi: f64) -> Self {
        self.range = Some((lo, hi));
        self
    }

    pub fn format(mut self, format: Format<'a>) -> Self {
        self.format = Some(format);
        self
    }

    fn inline(&self, area: Rect) -> bool {
        area.height == 1 && !self.chrome.border && !self.chrome.title.is_empty()
    }

    fn scale(&self) -> Option<Scale> {
        if let Some((lo, hi)) = self.range {
            return Some(Scale {
                lo,
                hi: if hi > lo { hi } else { lo + 1.0 },
                step: 1.0,
            });
        }
        let mut lo = 0.0f64;
        let mut hi = f64::MIN;
        let mut any = false;
        for v in self.values.iter().filter_map(|v| known(*v)) {
            lo = lo.min(v);
            hi = hi.max(v);
            any = true;
        }
        any.then_some(Scale {
            lo,
            hi: if hi > lo { hi } else { lo + 1.0 },
            step: 1.0,
        })
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let palette = &self.palette;
        let area = area.intersection(buf.area);
        let mut inner = if self.inline(area) {
            let room = usize::from(area.width / 2);
            let (kept, _) = text::split(self.chrome.title, room);
            let (end, _) = buf.set_stringn(area.x, area.y, kept, room, palette.title);
            let used = end - area.x + 1;
            Rect {
                x: area.x + used,
                width: area.width.saturating_sub(used),
                ..area
            }
        } else {
            self.chrome.draw(buf, area, palette)
        };
        let Some(scale) = self.scale() else {
            self.chrome.say_empty(buf, inner, palette);
            return;
        };
        if self.y_axis && inner.width > 8 {
            let top = written(scale.hi, step_of(&scale), self.format);
            let low = written(scale.lo, step_of(&scale), self.format);
            let room = text::cells(top.as_str()).max(text::cells(low.as_str())) as u16;
            if inner.width > room + 4 {
                let x = inner.x;
                let right = |label: &str| x + room - text::cells(label) as u16;
                buf.set_stringn(
                    right(top.as_str()),
                    inner.y,
                    top.as_str(),
                    usize::from(room),
                    palette.muted,
                );
                if inner.height > 1 {
                    buf.set_stringn(
                        right(low.as_str()),
                        inner.bottom() - 1,
                        low.as_str(),
                        usize::from(room),
                        palette.muted,
                    );
                }
                inner.x += room + 1;
                inner.width -= room + 1;
            }
        }
        let cols = usize::from(inner.width);
        let rows = usize::from(inner.height);
        if cols == 0 || rows == 0 {
            return;
        }
        let skip = self.values.len().saturating_sub(cols);
        let eighths = rows * 8;
        for (cx, value) in self.values[skip..].iter().enumerate() {
            let Some(v) = known(*value) else { continue };
            let height = ((scale.share(v) * eighths as f64).round() as usize).clamp(1, eighths);
            for cy in 0..rows {
                let from = (rows - 1 - cy) * 8;
                if height <= from {
                    continue;
                }
                let part = (height - from).min(8);
                let at = (from as f64 + 4.0) / eighths as f64;
                put(
                    buf,
                    inner.x + cx as u16,
                    inner.y + cy as u16,
                    LOWER[part],
                    self.paint.colour(palette, at),
                );
            }
        }
    }
}

fn step_of(scale: &Scale) -> f64 {
    let span = scale.hi - scale.lo;
    if span >= 10.0 { 1.0 } else { span / 100.0 }
}

impl Widget for Sparkline<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &Sparkline<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
