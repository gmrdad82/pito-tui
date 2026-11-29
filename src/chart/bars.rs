use std::fmt::Write;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Widget;

use super::{
    Axes, Chrome, Format, LEFT, LOWER, Paint, Scale, Small, Swatch, axes, chrome_setters, gutter,
    known, put, ticks_for, written, y_labels,
};
use crate::Palette;
use crate::text;

const MOST: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group<'a> {
    pub name: &'a str,
    pub values: &'a [Option<f64>],
}

impl<'a> Group<'a> {
    pub const fn new(name: &'a str, values: &'a [Option<f64>]) -> Self {
        Group { name, values }
    }
}

#[derive(Clone, Copy)]
pub struct BarChart<'a> {
    chrome: Chrome<'a>,
    groups: &'a [Group<'a>],
    keys: &'a [Swatch<'a>],
    horizontal: bool,
    stacked: bool,
    values: bool,
    words: bool,
    y_axis: bool,
    most: Option<f64>,
    format: Option<Format<'a>>,
    palette: Palette,
}

#[derive(Debug, Clone, Copy)]
struct Across {
    inner: Rect,
    named: u16,
    start: u16,
    room: u16,
    slot: u16,
    thick: u16,
    fits: usize,
    labels: bool,
    most: f64,
}

#[derive(Debug, Clone, Copy)]
struct Upright {
    axes: Axes,
    scale: Scale,
    thick: u16,
    width: u16,
    fits: usize,
    left: u16,
    span: u16,
}

impl Upright {
    fn left_of(&self, group: usize) -> u16 {
        if self.fits < 2 {
            return self.left;
        }
        let last = self.fits as u32 - 1;
        self.left + ((group as u32 * u32::from(self.span) + last / 2) / last) as u16
    }

    fn group_at(&self, x: u16) -> Option<usize> {
        (0..self.fits).find(|g| (self.left_of(*g)..self.left_of(*g) + self.width).contains(&x))
    }
}

impl<'a> BarChart<'a> {
    pub fn new(groups: &'a [Group<'a>], palette: &Palette) -> Self {
        BarChart {
            chrome: Chrome::default(),
            groups,
            keys: &[],
            horizontal: false,
            stacked: false,
            values: false,
            words: false,
            y_axis: true,
            most: None,
            format: None,
            palette: *palette,
        }
    }

    chrome_setters!();

    pub fn keys(mut self, keys: &'a [Swatch<'a>]) -> Self {
        self.keys = keys;
        if self.chrome.legend.is_empty() {
            self.chrome.legend = keys;
        }
        self
    }

    pub fn horizontal(mut self, on: bool) -> Self {
        self.horizontal = on;
        self
    }

    pub fn stacked(mut self, on: bool) -> Self {
        self.stacked = on;
        self
    }

    pub fn values(mut self, on: bool) -> Self {
        self.values = on;
        self
    }

    pub fn words(mut self, on: bool) -> Self {
        self.words = on;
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

    fn paint(&self, index: usize) -> Paint {
        self.keys.get(index).map_or(Paint::Accent, |k| k.paint)
    }

    fn per(&self) -> usize {
        if self.stacked {
            1
        } else {
            self.groups
                .iter()
                .map(|g| g.values.len().min(MOST))
                .max()
                .unwrap_or(1)
                .max(1)
        }
    }

    fn total(group: &Group<'_>) -> Option<f64> {
        let mut any = false;
        let sum = group
            .values
            .iter()
            .take(MOST)
            .filter_map(|v| known(*v))
            .inspect(|_| any = true)
            .map(|v| v.max(0.0))
            .sum();
        any.then_some(sum)
    }

    fn top(&self) -> Option<f64> {
        let mut top = None::<f64>;
        for g in self.groups {
            let v = if self.stacked {
                Self::total(g)
            } else {
                g.values
                    .iter()
                    .take(MOST)
                    .filter_map(|v| known(*v))
                    .map(|v| v.max(0.0))
                    .reduce(f64::max)
            };
            if let Some(v) = v {
                top = Some(top.map_or(v, |t| t.max(v)));
            }
        }
        top.map(|t| self.most.unwrap_or(t))
    }

    fn label(&self, value: f64, index: usize, step: f64) -> Small {
        let mut out = written(value, step, self.format);
        if self.words
            && let Some(key) = self.keys.get(index)
        {
            let _ = write!(out, " {}", key.word);
        }
        out
    }

    fn step(&self, _most: f64) -> f64 {
        0.0
    }

    fn across(&self, area: Rect) -> Option<Across> {
        let (inner, _) = self.chrome.heading(area);
        let n = self.groups.len();
        let most = self.top()?;
        if n == 0 || inner.width < 4 || inner.height < 1 {
            return None;
        }
        let k = self.per() as u16;
        let h = inner.height;
        let slot = (h / n as u16).clamp(k, k * 3 + 1);
        let gap = u16::from(slot > k && n > 1);
        let thick = ((slot - gap) / k).max(1);
        let fits = usize::from(h / slot).min(n);
        if fits == 0 {
            return None;
        }
        let width = inner.width;
        let longest = self.groups[..fits]
            .iter()
            .map(|g| text::cells(g.name))
            .max()
            .unwrap_or(0) as u16;
        let named = longest.min(width * 2 / 5);
        let start = inner.x + named + u16::from(named > 0);
        let step = self.step(most);
        let widest = if self.values {
            self.groups[..fits]
                .iter()
                .flat_map(|g| {
                    let total = Self::total(g);
                    g.values
                        .iter()
                        .take(MOST)
                        .enumerate()
                        .filter_map(move |(i, v)| {
                            let v = if self.stacked { total } else { known(*v) };
                            v.map(|v| (v, i))
                        })
                })
                .map(|(v, i)| text::cells(self.label(v, i, step).as_str()))
                .max()
                .unwrap_or(0) as u16
        } else {
            0
        };
        let free = inner.right().saturating_sub(start);
        let (room, labels) = if widest > 0 && free > widest + 3 {
            (free - widest - 1, true)
        } else {
            (free, false)
        };
        if room < 1 {
            return None;
        }
        Some(Across {
            inner,
            named,
            start,
            room,
            slot,
            thick,
            fits,
            labels,
            most,
        })
    }

    fn upright(&self, area: Rect) -> Option<Upright> {
        let (inner, _) = self.chrome.heading(area);
        let n = self.groups.len();
        let most = self.top()?;
        if n == 0 || inner.width < 2 || inner.height < 2 {
            return None;
        }
        let ticks = ticks_for(inner.height);
        let rows = f64::from(inner.height.saturating_sub(1).max(2));
        let room = if self.values {
            rows / (rows - 1.0)
        } else {
            1.0
        };
        let scale = match self.most {
            Some(m) => Scale::fixed(0.0, m, ticks),
            None => Scale::nice(0.0, most * room, ticks),
        };
        let left = if self.y_axis {
            gutter(&scale, self.format)
        } else {
            0
        };
        let names = self.groups.iter().any(|g| !g.name.is_empty());
        let axes = axes(inner, left, 0, names);
        let plot = axes.plot;
        if plot.width < 1 || plot.height < 1 {
            return None;
        }
        let k = self.per() as u16;
        let fits = usize::from(plot.width / k).min(n);
        if fits == 0 {
            return None;
        }
        let count = fits as u16;
        let margin = u16::from(plot.width / count > k + 1);
        let room = plot.width - margin * 2;
        let rough = room / count;
        let gap = if rough > k && n > 1 {
            (rough / 6).max(1)
        } else {
            0
        };
        let slot = (room + gap) / count;
        let width = ((slot - gap) / k).max(1) * k;
        let even = slot * (count - 1) + width;
        let (left, span) = if fits == 1 {
            (plot.x + (plot.width - width) / 2, 0)
        } else if even <= plot.width && plot.width - even <= gap + 5 {
            (plot.x + (plot.width - even) / 2, slot * (count - 1))
        } else {
            (plot.x + margin, room - width)
        };
        Some(Upright {
            axes,
            scale,
            thick: width / k,
            width,
            fits,
            left,
            span,
        })
    }

    pub fn bar_at(&self, area: Rect, x: u16, y: u16) -> Option<(usize, usize)> {
        if self.horizontal {
            let a = self.across(area)?;
            if y < a.inner.y || x < a.inner.x || x >= a.inner.right() {
                return None;
            }
            let row = y - a.inner.y;
            let group = usize::from(row / a.slot);
            if group >= a.fits {
                return None;
            }
            let bar = if self.stacked {
                self.layer_at(group, x.checked_sub(a.start)?, a.room, a.most)?
            } else {
                usize::from((row % a.slot) / a.thick)
            };
            (bar < self.groups[group].values.len()).then_some((group, bar))
        } else {
            let u = self.upright(area)?;
            let plot = u.axes.plot;
            if x < u.left || x >= plot.right() || y < plot.y || y >= plot.bottom() {
                return None;
            }
            let group = u.group_at(x)?;
            let within = x - u.left_of(group);
            let bar = if self.stacked {
                let rows = usize::from(plot.height);
                let from = usize::from(plot.bottom() - 1 - y);
                let eighth = from * 8 + 4;
                let g = &self.groups[group];
                let mut sum = 0.0;
                let mut hit = None;
                for (i, v) in g.values.iter().take(MOST).enumerate() {
                    let Some(v) = known(*v) else { break };
                    sum += v.max(0.0);
                    if eighth < (u.scale.share(sum) * (rows * 8) as f64).round() as usize {
                        hit = Some(i);
                        break;
                    }
                }
                hit?
            } else {
                usize::from(within / u.thick)
            };
            (bar < self.groups[group].values.len()).then_some((group, bar))
        }
    }

    fn layer_at(&self, group: usize, cell: u16, room: u16, most: f64) -> Option<usize> {
        let eighth = usize::from(cell) * 8 + 4;
        let mut sum = 0.0;
        for (i, v) in self.groups[group].values.iter().take(MOST).enumerate() {
            let v = known(*v)?;
            sum += v.max(0.0);
            if eighth < eighths(sum, most, room) {
                return Some(i);
            }
        }
        None
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let palette = self.palette;
        let inner = self.chrome.draw(buf, area, &palette);
        if self.horizontal {
            match self.across(area) {
                Some(a) => self.draw_across(buf, &a, &palette),
                None => self.chrome.say_empty(buf, inner, &palette),
            }
        } else {
            match self.upright(area) {
                Some(u) => self.draw_upright(buf, &u, &palette),
                None => self.chrome.say_empty(buf, inner, &palette),
            }
        }
    }

    fn draw_across(&self, buf: &mut Buffer, a: &Across, palette: &Palette) {
        let step = self.step(a.most);
        for (g, group) in self.groups[..a.fits].iter().enumerate() {
            let top = a.inner.y + g as u16 * a.slot;
            if a.named > 0 {
                let (kept, _) = text::split(group.name, usize::from(a.named));
                buf.set_stringn(a.inner.x, top, kept, usize::from(a.named), palette.ink);
            }
            if self.stacked {
                let mut bounds = [0usize; MOST];
                let mut count = 0;
                let mut sum = 0.0;
                for v in group.values.iter().take(MOST) {
                    let Some(v) = known(*v) else { break };
                    sum += v.max(0.0);
                    bounds[count] = eighths(sum, a.most, a.room);
                    count += 1;
                }
                if count == 0 {
                    continue;
                }
                let end = bounds[count - 1];
                if end == 0 {
                    put(buf, a.start, top + (a.thick - 1) / 2, LEFT[1], palette.line);
                }
                for r in top..top + a.thick {
                    for c in 0..end.div_ceil(8) {
                        let from = c * 8;
                        let layer = |e: usize| (0..count).find(|k| e < bounds[*k]);
                        let Some(low) = layer(from) else { continue };
                        let at = (c as f64 + 0.5) / f64::from(a.room);
                        let filled = (bounds[low] - from).min(8);
                        let mut style = self.paint(low).colour(palette, at);
                        if filled < 8
                            && let Some(high) = layer(from + 7)
                            && !palette.mono
                        {
                            style = Style::new()
                                .fg(self.paint(low).fg(palette, at).unwrap_or_default());
                            if let Some(bg) = self.paint(high).fg(palette, at) {
                                style = style.bg(bg);
                            }
                        }
                        put(buf, a.start + c as u16, r, LEFT[filled], style);
                    }
                }
                if a.labels {
                    let label = self.label(sum, 0, step);
                    let x = a.start + end.div_ceil(8) as u16 + 1;
                    buf.set_stringn(
                        x,
                        top + (a.thick - 1) / 2,
                        label.as_str(),
                        usize::from(a.inner.right().saturating_sub(x)),
                        palette.ink,
                    );
                }
                continue;
            }
            for (j, value) in group.values.iter().take(MOST).enumerate() {
                let Some(v) = known(*value) else { continue };
                let row = top + j as u16 * a.thick;
                let length = eighths(v.max(0.0), a.most, a.room);
                if length == 0 {
                    put(buf, a.start, row + (a.thick - 1) / 2, LEFT[1], palette.line);
                }
                let paint = self.paint(j);
                for r in row..row + a.thick {
                    for c in 0..length.div_ceil(8) {
                        let filled = (length - c * 8).min(8);
                        let at = (c as f64 + 0.5) / f64::from(a.room);
                        put(
                            buf,
                            a.start + c as u16,
                            r,
                            LEFT[filled],
                            paint.colour(palette, at),
                        );
                    }
                }
                if a.labels {
                    let label = self.label(v, j, step);
                    let x = a.start + length.div_ceil(8) as u16 + 1;
                    buf.set_stringn(
                        x,
                        row + (a.thick - 1) / 2,
                        label.as_str(),
                        usize::from(a.inner.right().saturating_sub(x)),
                        palette.ink,
                    );
                }
            }
        }
    }

    fn draw_upright(&self, buf: &mut Buffer, u: &Upright, palette: &Palette) {
        let plot = u.axes.plot;
        let rows = usize::from(plot.height);
        let total = rows * 8;
        let step = self.step(u.scale.hi);
        let height = |v: f64| {
            if v <= 0.0 {
                0
            } else {
                ((u.scale.share(v) * total as f64).round() as usize).clamp(1, total)
            }
        };
        for (g, group) in self.groups[..u.fits].iter().enumerate() {
            let left = u.left_of(g);
            let width = u.width;
            if self.stacked {
                let mut bounds = [0usize; MOST];
                let mut count = 0;
                let mut sum = 0.0;
                for v in group.values.iter().take(MOST) {
                    let Some(v) = known(*v) else { break };
                    sum += v.max(0.0);
                    bounds[count] = height(sum);
                    count += 1;
                }
                if count == 0 {
                    continue;
                }
                for x in left..left + width {
                    self.upright_column(buf, plot, x, &bounds[..count], palette);
                }
                if self.values {
                    self.top_label(
                        buf,
                        plot,
                        left,
                        width,
                        bounds[count - 1],
                        sum,
                        0,
                        step,
                        palette,
                    );
                }
            } else {
                for (j, value) in group.values.iter().take(MOST).enumerate() {
                    let Some(v) = known(*value) else { continue };
                    let x0 = left + j as u16 * u.thick;
                    let bound = [height(v.max(0.0))];
                    for x in x0..(x0 + u.thick).min(left + width) {
                        self.upright_column_one(buf, plot, x, bound[0], j, palette);
                    }
                    if self.values {
                        self.top_label(buf, plot, x0, u.thick, bound[0], v, j, step, palette);
                    }
                }
            }
            if let Some(y) = u.axes.foot
                && !group.name.is_empty()
            {
                let (kept, _) = text::split(group.name, usize::from(width));
                let w = text::cells(kept) as u16;
                buf.set_string(left + (width - w) / 2, y, kept, palette.muted);
            }
        }
        y_labels(
            buf,
            &u.axes,
            &u.scale,
            self.format,
            |v| {
                let r = ((1.0 - u.scale.share(v)) * (rows as f64 - 0.5)).floor() as usize;
                r.min(rows - 1) as u16
            },
            palette,
        );
    }

    fn upright_column_one(
        &self,
        buf: &mut Buffer,
        plot: Rect,
        x: u16,
        bound: usize,
        index: usize,
        palette: &Palette,
    ) {
        let rows = usize::from(plot.height);
        let total = rows * 8;
        let paint = self.paint(index);
        if bound == 0 {
            put(buf, x, plot.bottom() - 1, LOWER[1], palette.line);
        }
        for cy in 0..rows {
            let from = (rows - 1 - cy) * 8;
            if bound <= from {
                continue;
            }
            let filled = (bound - from).min(8);
            let at = (from as f64 + 4.0) / total as f64;
            put(
                buf,
                x,
                plot.y + cy as u16,
                LOWER[filled],
                paint.colour(palette, at),
            );
        }
    }

    fn upright_column(
        &self,
        buf: &mut Buffer,
        plot: Rect,
        x: u16,
        bounds: &[usize],
        palette: &Palette,
    ) {
        let rows = usize::from(plot.height);
        let total = rows * 8;
        if bounds.last().is_some_and(|b| *b == 0) {
            put(buf, x, plot.bottom() - 1, LOWER[1], palette.line);
        }
        let layer = |e: usize| (0..bounds.len()).find(|k| e < bounds[*k]);
        for cy in 0..rows {
            let from = (rows - 1 - cy) * 8;
            let Some(low) = layer(from) else { continue };
            let at = (from as f64 + 4.0) / total as f64;
            let filled = (bounds[low] - from).min(8);
            let mut style = self.paint(low).colour(palette, at);
            if filled < 8
                && let Some(high) = layer(from + 7)
                && !palette.mono
            {
                style = Style::new().fg(self.paint(low).fg(palette, at).unwrap_or_default());
                if let Some(bg) = self.paint(high).fg(palette, at) {
                    style = style.bg(bg);
                }
            }
            put(buf, x, plot.y + cy as u16, LOWER[filled], style);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn top_label(
        &self,
        buf: &mut Buffer,
        plot: Rect,
        x: u16,
        width: u16,
        bound: usize,
        value: f64,
        index: usize,
        step: f64,
        palette: &Palette,
    ) {
        let rows = plot.height;
        let filled_rows = bound.div_ceil(8) as u16;
        if filled_rows >= rows {
            return;
        }
        let label = self.label(value, index, step);
        let label = label.as_str();
        let w = text::cells(label) as u16;
        if w > width {
            return;
        }
        let y = plot.y + rows - 1 - filled_rows;
        buf.set_string(x + (width - w) / 2, y, label, palette.ink);
    }
}

fn eighths(value: f64, most: f64, room: u16) -> usize {
    if value <= 0.0 || most <= 0.0 {
        return 0;
    }
    let total = usize::from(room) * 8;
    (((value / most).min(1.0) * total as f64).round() as usize).clamp(1, total)
}

impl Widget for BarChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &BarChart<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
