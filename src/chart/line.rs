use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::Widget;

use super::{
    Axes, Chrome, Format, Paint, Scale, axes, chrome_setters, fade, gutter, known, put, ticks_for,
    x_labels, x_stride, y_labels,
};
use crate::Palette;
use crate::text;

const MOST: usize = 8;
const LATTICE: [[u8; 4]; 4] = [[0, 7, 12, 11], [13, 10, 1, 6], [3, 4, 15, 8], [14, 9, 2, 5]];
const DENSE: f64 = 0.4;
const SPARSE: f64 = 0.04;
const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Series<'a> {
    pub values: &'a [Option<f64>],
    pub paint: Paint,
    pub dashed: bool,
    pub fill: bool,
    pub end: &'a str,
}

impl<'a> Series<'a> {
    pub const fn new(values: &'a [Option<f64>]) -> Self {
        Series {
            values,
            paint: Paint::Accent,
            dashed: false,
            fill: false,
            end: "",
        }
    }

    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = paint.into();
        self
    }

    pub const fn dashed(mut self, dashed: bool) -> Self {
        self.dashed = dashed;
        self
    }

    pub const fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    pub const fn end(mut self, end: &'a str) -> Self {
        self.end = end;
        self
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.values.iter().all(|v| known(*v).is_none())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Between {
    pub first: usize,
    pub second: usize,
    pub above: Paint,
    pub below: Paint,
}

impl Between {
    pub const fn new(first: usize, second: usize) -> Self {
        Between {
            first,
            second,
            above: Paint::Accent,
            below: Paint::Accent,
        }
    }

    pub fn above(mut self, paint: impl Into<Paint>) -> Self {
        self.above = paint.into();
        self
    }

    pub fn below(mut self, paint: impl Into<Paint>) -> Self {
        self.below = paint.into();
        self
    }
}

#[derive(Clone, Copy)]
pub struct LineChart<'a> {
    chrome: Chrome<'a>,
    series: &'a [Series<'a>],
    bands: &'a [Between],
    labels: &'a [&'a str],
    y_axis: bool,
    grid: bool,
    smooth: bool,
    range: Option<(f64, f64)>,
    format: Option<Format<'a>>,
    palette: Palette,
}

#[derive(Debug, Clone, Copy)]
struct Lay {
    inner: Rect,
    axes: Axes,
    scale: Scale,
    n: usize,
    right: u16,
}

struct Dots<'s> {
    scale: Scale,
    n: usize,
    dw: usize,
    dh: usize,
    smooth: bool,
    values: &'s [Option<f64>],
}

impl Dots<'_> {
    fn x_of(&self, index: usize) -> usize {
        if self.n <= 1 {
            self.dw / 2
        } else {
            (index * (self.dw - 1) + (self.n - 1) / 2) / (self.n - 1)
        }
    }

    fn get(&self, index: usize) -> Option<f64> {
        self.values.get(index).copied().and_then(known)
    }

    fn slope(&self, index: usize) -> Option<f64> {
        Some(self.get(index + 1)? - self.get(index)?)
    }

    fn tangent(&self, index: usize) -> f64 {
        let left = index.checked_sub(1).and_then(|i| self.slope(i));
        let right = self.slope(index);
        match (left, right) {
            (Some(l), Some(r)) if l * r <= 0.0 => 0.0,
            (Some(l), Some(r)) => 2.0 * l * r / (l + r),
            (Some(l), None) => l,
            (None, Some(r)) => r,
            (None, None) => 0.0,
        }
    }

    fn value(&self, x: usize) -> Option<f64> {
        if x >= self.dw {
            return None;
        }
        if self.n <= 1 {
            let v = self.get(0)?;
            return (x.abs_diff(self.dw / 2) <= 2).then_some(v);
        }
        let p = x as f64 * (self.n - 1) as f64 / (self.dw - 1) as f64;
        let i = (p.floor() as usize).min(self.n - 2);
        let t = p - i as f64;
        match (self.get(i), self.get(i + 1)) {
            (Some(a), Some(b)) if self.smooth => {
                let (t2, t3) = (t * t, t * t * t);
                let (ma, mb) = (self.tangent(i), self.tangent(i + 1));
                let v = (2.0 * t3 - 3.0 * t2 + 1.0) * a
                    + (t3 - 2.0 * t2 + t) * ma
                    + (-2.0 * t3 + 3.0 * t2) * b
                    + (t3 - t2) * mb;
                Some(v.clamp(a.min(b), a.max(b)))
            }
            (Some(a), Some(b)) => Some(a + (b - a) * t),
            (Some(a), None) if x == self.x_of(i) => Some(a),
            (_, Some(b)) if x == self.x_of(i + 1) => Some(b),
            (Some(a), _) if x == self.x_of(i) => Some(a),
            _ => None,
        }
    }

    fn row(&self, value: f64) -> usize {
        ((self.dh - 1) as f64 * (1.0 - self.scale.share(value))).round() as usize
    }

    fn at(&self, x: usize) -> Option<usize> {
        self.value(x).map(|v| self.row(v))
    }

    fn span(&self, x: usize) -> Option<(usize, usize)> {
        let y = self.at(x)?;
        let next = self.at(x + 1).unwrap_or(y);
        Some(match next.cmp(&y) {
            std::cmp::Ordering::Greater => (y, (next - 1).max(y)),
            std::cmp::Ordering::Less => (next + 1, y),
            std::cmp::Ordering::Equal => (y, y),
        })
    }
}

fn bit(dx: usize, dy: usize) -> u8 {
    BITS[dx][dy]
}

fn bits(dx: usize, from: usize, to: usize, cy: usize) -> u8 {
    let mut mask = 0;
    for dy in 0..4 {
        let r = cy * 4 + dy;
        if r >= from && r <= to {
            mask |= bit(dx, dy);
        }
    }
    mask
}

impl<'a> LineChart<'a> {
    pub fn new(series: &'a [Series<'a>], palette: &Palette) -> Self {
        LineChart {
            chrome: Chrome::default(),
            series,
            bands: &[],
            labels: &[],
            y_axis: true,
            grid: false,
            smooth: true,
            range: None,
            format: None,
            palette: *palette,
        }
    }

    chrome_setters!();

    pub fn bands(mut self, bands: &'a [Between]) -> Self {
        self.bands = bands;
        self
    }

    pub fn x_labels(mut self, labels: &'a [&'a str]) -> Self {
        self.labels = labels;
        self
    }

    pub fn y_axis(mut self, on: bool) -> Self {
        self.y_axis = on;
        self
    }

    pub fn grid(mut self, on: bool) -> Self {
        self.grid = on;
        self
    }

    pub fn smooth(mut self, on: bool) -> Self {
        self.smooth = on;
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

    fn series(&self) -> &'a [Series<'a>] {
        &self.series[..self.series.len().min(MOST)]
    }

    fn lay(&self, area: Rect) -> Option<Lay> {
        let (inner, _) = self.chrome.heading(area);
        if inner.width < 4 || inner.height < 1 || self.series().iter().all(Series::is_empty) {
            return None;
        }
        let n = self
            .series()
            .iter()
            .map(|s| s.values.len())
            .max()
            .unwrap_or(0);
        let ticks = ticks_for(inner.height);
        let scale = match self.range {
            Some((lo, hi)) => Scale::fixed(lo, hi, ticks),
            None => {
                let mut lo = 0.0f64;
                let mut hi = f64::MIN;
                for v in self
                    .series()
                    .iter()
                    .flat_map(|s| s.values)
                    .filter_map(|v| known(*v))
                {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                Scale::nice(lo, hi, ticks)
            }
        };
        let left = if self.y_axis {
            gutter(&scale, self.format)
        } else {
            0
        };
        let ends = self
            .series()
            .iter()
            .map(|s| text::cells(s.end))
            .max()
            .unwrap_or(0) as u16;
        let right = if ends > 0 { ends + 1 } else { 0 };
        let axes = axes(inner, left, right, !self.labels.is_empty());
        if axes.plot.width < 2 || axes.plot.height < 1 {
            return None;
        }
        let right = inner.right() - axes.plot.right();
        Some(Lay {
            inner,
            axes,
            scale,
            n,
            right,
        })
    }

    pub fn plot(&self, area: Rect) -> Option<Rect> {
        self.lay(area).map(|l| l.axes.plot)
    }

    pub fn index_at(&self, area: Rect, x: u16) -> Option<usize> {
        let lay = self.lay(area)?;
        let plot = lay.axes.plot;
        if x < plot.x || x >= plot.right() || lay.n == 0 {
            return None;
        }
        let dw = usize::from(plot.width) * 2;
        if lay.n == 1 {
            return Some(0);
        }
        let dot = usize::from(x - plot.x) * 2;
        Some(((dot * (lay.n - 1) + (dw - 1) / 2) / (dw - 1)).min(lay.n - 1))
    }

    fn dots(&self, lay: &Lay, values: &'a [Option<f64>]) -> Dots<'a> {
        Dots {
            scale: lay.scale,
            n: lay.n,
            dw: usize::from(lay.axes.plot.width) * 2,
            dh: usize::from(lay.axes.plot.height) * 4,
            smooth: self.smooth,
            values,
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
        let series = self.series();
        let mut all: [Option<Dots<'a>>; MOST] = Default::default();
        for (slot, s) in all.iter_mut().zip(series) {
            *slot = Some(self.dots(&lay, s.values));
        }
        let probe = self.dots(&lay, &[]);
        let stride = x_stride(
            &self.labels[..self.labels.len().min(lay.n)],
            if lay.n > 1 {
                (probe.dw - 1) as f64 / (lay.n - 1) as f64 / 2.0
            } else {
                f64::from(plot.width)
            },
        );
        let marked = |x: usize| {
            self.grid
                && !self.labels.is_empty()
                && (0..lay.n.min(self.labels.len()))
                    .rev()
                    .step_by(stride.max(1))
                    .any(|i| probe.x_of(i) == x && !self.labels[i].is_empty())
        };
        let tick_row = |r: usize| self.grid && lay.scale.ticks().any(|v| probe.row(v) == r);
        for cx in 0..cols {
            let mark = [marked(cx * 2), marked(cx * 2 + 1)];
            let mut spans = [[None; 2]; MOST];
            let mut rows_at = [[None; 2]; MOST];
            for (k, dots) in all.iter().enumerate() {
                let Some(dots) = dots else { continue };
                for dx in 0..2 {
                    let x = cx * 2 + dx;
                    rows_at[k][dx] = dots.at(x);
                    if series[k].dashed && x % 6 >= 4 {
                        continue;
                    }
                    spans[k][dx] = dots.span(x);
                }
            }
            for cy in 0..rows {
                let mut line = [0u8; MOST];
                let mut fill = 0u8;
                let mut fill_of = None;
                for k in 0..series.len() {
                    for dx in 0..2 {
                        if let Some((a, b)) = spans[k][dx] {
                            line[k] |= bits(dx, a, b, cy);
                        }
                        if series[k].fill
                            && let Some(y) = rows_at[k][dx]
                        {
                            for dy in 0..4 {
                                let r = cy * 4 + dy;
                                if r <= y {
                                    continue;
                                }
                                let depth = (r - y) as f64 / (probe.dh - 1 - y).max(1) as f64;
                                let density = DENSE + (SPARSE - DENSE) * depth;
                                let x = cx * 2 + dx;
                                let threshold = (f64::from(LATTICE[r % 4][x % 4]) + 0.5) / 16.0;
                                if r == y + 1 || threshold < density {
                                    fill |= bit(dx, dy);
                                    fill_of.get_or_insert(k);
                                }
                            }
                        }
                    }
                }
                let mut above = 0u8;
                let mut below = 0u8;
                let mut band_of = None;
                for (b, band) in self.bands.iter().enumerate() {
                    let (Some(first), Some(second)) = (
                        rows_at
                            .get(band.first)
                            .filter(|_| band.first < series.len()),
                        rows_at
                            .get(band.second)
                            .filter(|_| band.second < series.len()),
                    ) else {
                        continue;
                    };
                    for dx in 0..2 {
                        let (Some(ya), Some(yb)) = (first[dx], second[dx]) else {
                            continue;
                        };
                        if ya.abs_diff(yb) < 2 {
                            continue;
                        }
                        let mask = bits(dx, ya.min(yb) + 1, ya.max(yb) - 1, cy);
                        if mask != 0 {
                            band_of.get_or_insert(b);
                        }
                        if ya < yb {
                            above |= mask;
                        } else {
                            below |= mask;
                        }
                    }
                }
                let lines = line.iter().fold(0u8, |a, m| a | m);
                let mut grid = 0u8;
                if lines | above | below | fill == 0 {
                    for (dx, marked) in mark.iter().enumerate() {
                        let x = cx * 2 + dx;
                        for dy in 0..4 {
                            let r = cy * 4 + dy;
                            if (tick_row(r) && x % 2 == 0) || (*marked && r % 2 == 0) {
                                grid |= bit(dx, dy);
                            }
                        }
                    }
                }
                let mask = if lines != 0 {
                    lines
                } else {
                    above | below | fill | grid
                };
                if mask == 0 {
                    continue;
                }
                let at = 1.0 - (cy as f64 + 0.5) / rows as f64;
                let style = if lines != 0 {
                    let k = (0..series.len())
                        .max_by_key(|k| (line[*k].count_ones(), usize::MAX - k))
                        .unwrap_or(0);
                    series[k].paint.colour(palette, at)
                } else if above | below != 0 {
                    let band = &self.bands[band_of.unwrap_or(0)];
                    let paint = if above.count_ones() >= below.count_ones() {
                        band.above
                    } else {
                        band.below
                    };
                    fade(paint.colour(palette, at), 0.3)
                } else if fill != 0 {
                    let depth = (cy as f64 + 0.5) / rows as f64;
                    fade(
                        series[fill_of.unwrap_or(0)].paint.colour(palette, at),
                        0.45 + 0.35 * depth,
                    )
                } else {
                    palette.line
                };
                let mut glyph = [0u8; 4];
                let symbol = char::from_u32(0x2800 + u32::from(mask))
                    .unwrap_or(' ')
                    .encode_utf8(&mut glyph);
                put(buf, plot.x + cx as u16, plot.y + cy as u16, symbol, style);
            }
        }
        y_labels(
            buf,
            &lay.axes,
            &lay.scale,
            self.format,
            |v| (probe.row(v) / 4) as u16,
            palette,
        );
        if let Some(y) = lay.axes.foot {
            let shown = &self.labels[..self.labels.len().min(lay.n)];
            x_labels(
                buf,
                lay.inner,
                y,
                shown,
                |i| plot.x + (probe.x_of(i) / 2) as u16,
                stride,
                palette,
            );
        }
        self.ends(buf, &lay, &all, palette);
    }

    fn ends(&self, buf: &mut Buffer, lay: &Lay, all: &[Option<Dots<'a>>; MOST], palette: &Palette) {
        if lay.right < 2 {
            return;
        }
        let plot = lay.axes.plot;
        let rows = plot.height;
        let mut taken = [u16::MAX; MOST];
        for (k, s) in self.series().iter().enumerate() {
            if s.end.is_empty() {
                continue;
            }
            let Some(dots) = &all[k] else { continue };
            let Some(last) = (0..dots.n).rev().find_map(|i| dots.get(i)) else {
                continue;
            };
            let want = (dots.row(last) / 4) as u16;
            let Some(row) = (0..rows)
                .flat_map(|d| [want.checked_sub(d), Some(want + d)])
                .flatten()
                .find(|r| *r < rows && !taken.contains(r))
            else {
                continue;
            };
            taken[k] = row;
            let at = 1.0 - (f64::from(row) + 0.5) / f64::from(rows);
            buf.set_stringn(
                plot.right() + 1,
                plot.y + row,
                s.end,
                usize::from(lay.right - 1),
                s.paint.colour(palette, at),
            );
        }
    }
}

impl Widget for LineChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &LineChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
