use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Widget;

use super::{
    Axes, Chrome, Format, LOWER, Scale, Series, axes, chrome_setters, gutter, known, put,
    ticks_for, x_labels, x_stride, y_labels,
};
use crate::Palette;

const MOST: usize = 8;

#[derive(Clone, Copy)]
pub struct AreaChart<'a> {
    chrome: Chrome<'a>,
    series: &'a [Series<'a>],
    labels: &'a [&'a str],
    y_axis: bool,
    most: Option<f64>,
    format: Option<Format<'a>>,
    palette: Palette,
}

#[derive(Debug, Clone, Copy)]
struct Lay {
    inner: Rect,
    axes: Axes,
    scale: Scale,
    n: usize,
}

impl<'a> AreaChart<'a> {
    pub fn new(series: &'a [Series<'a>], palette: &Palette) -> Self {
        AreaChart {
            chrome: Chrome::default(),
            series,
            labels: &[],
            y_axis: true,
            most: None,
            format: None,
            palette: *palette,
        }
    }

    chrome_setters!();

    pub fn x_labels(mut self, labels: &'a [&'a str]) -> Self {
        self.labels = labels;
        self
    }

    pub fn y_axis(mut self, on: bool) -> Self {
        self.y_axis = on;
        self
    }

    pub fn most(mut self, most: f64) -> Self {
        self.most = Some(most);
        self
    }

    pub fn format(mut self, format: Format<'a>) -> Self {
        self.format = Some(format);
        self
    }

    fn series(&self) -> &'a [Series<'a>] {
        &self.series[..self.series.len().min(MOST)]
    }

    fn stacked(&self, index: usize) -> Option<f64> {
        let mut sum = 0.0;
        let mut any = false;
        for s in self.series() {
            match s.values.get(index).copied().and_then(known) {
                Some(v) => {
                    sum += v.max(0.0);
                    any = true;
                }
                None => break,
            }
        }
        any.then_some(sum)
    }

    fn lay(&self, area: Rect) -> Option<Lay> {
        let (inner, _) = self.chrome.heading(area);
        let n = self
            .series()
            .iter()
            .map(|s| s.values.len())
            .max()
            .unwrap_or(0);
        if inner.width < 4 || inner.height < 1 || self.series().iter().all(Series::is_empty) {
            return None;
        }
        let top = match self.most {
            Some(most) => most,
            None => (0..n).filter_map(|i| self.stacked(i)).fold(0.0, f64::max),
        };
        let ticks = ticks_for(inner.height);
        let scale = match self.most {
            Some(_) => Scale::fixed(0.0, top, ticks),
            None => Scale::nice(0.0, top, ticks),
        };
        let left = if self.y_axis {
            gutter(&scale, self.format)
        } else {
            0
        };
        let axes = axes(inner, left, 0, !self.labels.is_empty());
        if axes.plot.width < 1 || axes.plot.height < 1 {
            return None;
        }
        Some(Lay {
            inner,
            axes,
            scale,
            n,
        })
    }

    pub fn plot(&self, area: Rect) -> Option<Rect> {
        self.lay(area).map(|l| l.axes.plot)
    }

    fn column_of(n: usize, cols: usize, index: usize) -> usize {
        if n <= 1 || cols <= 1 {
            cols / 2
        } else {
            (index * (cols - 1) + (n - 1) / 2) / (n - 1)
        }
    }

    pub fn index_at(&self, area: Rect, x: u16) -> Option<usize> {
        let lay = self.lay(area)?;
        let plot = lay.axes.plot;
        if x < plot.x || x >= plot.right() || lay.n == 0 {
            return None;
        }
        let cols = usize::from(plot.width);
        if lay.n == 1 || cols == 1 {
            return Some(0);
        }
        let c = usize::from(x - plot.x);
        Some(((c * (lay.n - 1) + (cols - 1) / 2) / (cols - 1)).min(lay.n - 1))
    }

    fn sample(values: &[Option<f64>], n: usize, cols: usize, c: usize) -> Option<f64> {
        let get = |i: usize| values.get(i).copied().and_then(known).map(|v| v.max(0.0));
        if n <= 1 {
            return get(0);
        }
        if cols <= 1 {
            return get(n - 1);
        }
        let p = c as f64 * (n - 1) as f64 / (cols - 1) as f64;
        let i = (p.floor() as usize).min(n - 2);
        let t = p - i as f64;
        match (get(i), get(i + 1)) {
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            (Some(a), None) if c == Self::column_of(n, cols, i) => Some(a),
            (_, Some(b)) if c == Self::column_of(n, cols, i + 1) => Some(b),
            _ => None,
        }
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let palette = &self.palette;
        let inner = self.chrome.draw(buf, area, palette);
        let Some(lay) = self.lay(area) else {
            self.chrome.say_empty(buf, inner, palette);
            return;
        };
        let plot = lay.axes.plot;
        let (cols, rows) = (usize::from(plot.width), usize::from(plot.height));
        let eighths = rows * 8;
        let series = self.series();
        for c in 0..cols {
            let mut tops = [0usize; MOST];
            let mut count = 0;
            let mut sum = 0.0;
            for s in series {
                let Some(v) = Self::sample(s.values, lay.n, cols, c) else {
                    break;
                };
                sum += v;
                tops[count] = (lay.scale.share(sum) * eighths as f64).round() as usize;
                count += 1;
            }
            if count == 0 {
                continue;
            }
            if tops[count - 1] == 0 {
                put(
                    buf,
                    plot.x + c as u16,
                    plot.bottom() - 1,
                    LOWER[1],
                    palette.line,
                );
                continue;
            }
            let layer = |eighth: usize| (0..count).find(|k| eighth < tops[*k]);
            for cy in 0..rows {
                let from = (rows - 1 - cy) * 8;
                let Some(bottom) = layer(from) else { continue };
                let at = (from as f64 + 4.0) / eighths as f64;
                let fg = series[bottom].paint.fg(palette, at);
                let mut style = series[bottom].paint.colour(palette, at);
                let filled = (tops[bottom] - from).min(8);
                if filled < 8
                    && let Some(top) = layer(from + 7)
                {
                    let bg = series[top].paint.fg(palette, at);
                    style = Style::new().fg(fg.unwrap_or_default());
                    if let Some(bg) = bg
                        && !palette.mono
                    {
                        style = style.bg(bg);
                    }
                }
                put(
                    buf,
                    plot.x + c as u16,
                    plot.y + cy as u16,
                    LOWER[filled],
                    style,
                );
            }
        }
        y_labels(
            buf,
            &lay.axes,
            &lay.scale,
            self.format,
            |v| {
                let r = ((1.0 - lay.scale.share(v)) * (rows as f64 - 0.5)).floor() as usize;
                r.min(rows - 1) as u16
            },
            palette,
        );
        if let Some(y) = lay.axes.foot {
            let shown = &self.labels[..self.labels.len().min(lay.n)];
            let spacing = if lay.n > 1 {
                (cols - 1) as f64 / (lay.n - 1) as f64
            } else {
                cols as f64
            };
            x_labels(
                buf,
                lay.inner,
                y,
                shown,
                |i| plot.x + Self::column_of(lay.n, cols, i) as u16,
                x_stride(shown, spacing),
                palette,
            );
        }
    }
}

impl Widget for AreaChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &AreaChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
