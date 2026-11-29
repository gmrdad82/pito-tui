use std::fmt::{self, Write};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, BorderType, Widget};

use crate::Palette;
use crate::progress::Ramp;
use crate::text;

mod area;
mod bars;
mod line;
mod spark;
mod stat;
mod tiles;
mod track;

pub use area::AreaChart;
pub use bars::{BarChart, Group};
pub use line::{Between, LineChart, Series};
pub use spark::Sparkline;
pub use stat::Stat;
pub use tiles::{Tile, Treemap};
pub use track::Track;

pub type Format<'a> = &'a dyn Fn(f64, &mut dyn Write) -> fmt::Result;

pub const LOWER: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
pub const LEFT: [&str; 9] = [" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Paint {
    #[default]
    Accent,
    Style(Style),
    Ramp(Ramp),
}

impl Paint {
    pub fn colour(&self, palette: &Palette, at: f64) -> Style {
        if palette.mono {
            return match self {
                Paint::Style(style) => Palette::mono_style(*style),
                _ => palette.ink,
            };
        }
        match self {
            Paint::Accent => match palette.accent.fg {
                Some(colour) => Style::new().fg(colour),
                None => palette.accent,
            },
            Paint::Style(style) => *style,
            Paint::Ramp(ramp) => Style::new().fg(ramp.at(at)),
        }
    }

    pub(crate) fn fg(&self, palette: &Palette, at: f64) -> Option<Color> {
        self.colour(palette, at).fg
    }
}

impl From<Style> for Paint {
    fn from(style: Style) -> Self {
        Paint::Style(style)
    }
}

impl From<Color> for Paint {
    fn from(colour: Color) -> Self {
        Paint::Style(Style::new().fg(colour))
    }
}

impl From<Ramp> for Paint {
    fn from(ramp: Ramp) -> Self {
        Paint::Ramp(ramp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swatch<'a> {
    pub word: &'a str,
    pub mark: &'a str,
    pub paint: Paint,
}

impl<'a> Swatch<'a> {
    pub const fn new(word: &'a str) -> Self {
        Swatch {
            word,
            mark: "█",
            paint: Paint::Accent,
        }
    }

    pub const fn mark(mut self, mark: &'a str) -> Self {
        self.mark = mark;
        self
    }

    pub fn paint(mut self, paint: impl Into<Paint>) -> Self {
        self.paint = paint.into();
        self
    }

    fn cells(&self) -> usize {
        text::cells(self.mark) + 1 + text::cells(self.word)
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Chrome<'a> {
    pub title: &'a str,
    pub legend: &'a [Swatch<'a>],
    pub border: bool,
    pub empty: &'a str,
}

pub(crate) const LEGEND_GAP: usize = 2;
const LABEL_GAP: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Heading {
    pub title: (u16, u16),
    pub legend: (u16, u16),
    pub keys: usize,
}

impl Chrome<'_> {
    pub fn heading(&self, area: Rect) -> (Rect, Option<(u16, u16)>) {
        if area.width == 0 || area.height == 0 {
            return (Rect::default(), None);
        }
        if self.border {
            if area.width < 2 || area.height < 2 {
                return (Rect::default(), None);
            }
            let inner = Block::bordered().inner(area);
            let row = (area.x + 1, area.width.saturating_sub(2));
            return (inner, Some(row));
        }
        if self.title.is_empty() && self.legend.is_empty() {
            return (area, None);
        }
        let below = Rect {
            y: area.y + 1,
            height: area.height - 1,
            ..area
        };
        (below, Some((area.x, area.width)))
    }

    pub fn fit(&self, room: u16) -> Heading {
        let room = usize::from(room);
        let pad = usize::from(self.border);
        let title = text::cells(self.title);
        let title_cells = if title == 0 {
            0
        } else {
            (title + pad * 2).min(room)
        };
        let mut used = 0;
        let mut keys = 0;
        for key in self.legend {
            let next = used + if keys == 0 { 0 } else { LEGEND_GAP } + key.cells();
            let gap = if title_cells == 0 { 0 } else { LEGEND_GAP };
            if title_cells + gap + next + pad * 2 > room {
                break;
            }
            used = next;
            keys += 1;
        }
        let legend_cells = if keys == 0 { 0 } else { used + pad * 2 };
        let legend_at = room - legend_cells;
        Heading {
            title: (0, title_cells as u16),
            legend: (legend_at as u16, legend_cells as u16),
            keys,
        }
    }

    fn keys(&self, buf: &mut Buffer, x: u16, y: u16, fit: Heading, palette: &Palette) {
        let mut at = x + fit.legend.0;
        if fit.keys > 0 && self.border {
            buf.set_string(at, y, " ", palette.muted);
            at += 1;
        }
        for (index, key) in self.legend.iter().take(fit.keys).enumerate() {
            if index > 0 {
                buf.set_string(at, y, "  ", palette.muted);
                at += LEGEND_GAP as u16;
            }
            let (end, _) =
                buf.set_stringn(at, y, key.mark, usize::MAX, key.paint.colour(palette, 0.7));
            buf.set_string(end, y, " ", palette.muted);
            let (end, _) = buf.set_stringn(end + 1, y, key.word, usize::MAX, palette.muted);
            at = end;
        }
        if fit.keys > 0 && self.border {
            buf.set_string(at, y, " ", palette.muted);
        }
    }

    fn foot(&self, room: u16, on_top: usize) -> Option<Heading> {
        if !self.border || on_top >= self.legend.len() {
            return None;
        }
        let fit = Chrome { title: "", ..*self }.fit(room);
        (fit.keys > on_top).then_some(fit)
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect, palette: &Palette) -> Rect {
        let area = area.intersection(buf.area);
        let (inner, row) = self.heading(area);
        if self.border && row.is_some() {
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(palette.rule)
                .render(area, buf);
        }
        let Some((x, room)) = row else { return inner };
        let y = area.y;
        let fit = self.fit(room);
        let pad = u16::from(self.border);
        if fit.title.1 > 0 {
            let width = fit.title.1.saturating_sub(pad * 2);
            let (kept, cut) = whole(self.title, usize::from(width));
            let mut at = x;
            if self.border {
                buf.set_string(at, y, " ", palette.title);
                at += 1;
            }
            let (mut end, _) = buf.set_stringn(at, y, kept, usize::from(width), palette.title);
            if cut {
                end = buf.set_stringn(end, y, "…", 1, palette.title).0;
            }
            if self.border {
                buf.set_string(end, y, " ", palette.title);
            }
        }
        match self.foot(room, fit.keys) {
            Some(foot) => self.keys(buf, x, area.bottom() - 1, foot, palette),
            None => self.keys(buf, x, y, fit, palette),
        }
        inner
    }

    pub fn say_empty(&self, buf: &mut Buffer, inner: Rect, palette: &Palette) {
        if self.empty.is_empty() || inner.width == 0 || inner.height == 0 {
            return;
        }
        let (kept, _) = text::split(self.empty, usize::from(inner.width));
        let width = text::cells(kept) as u16;
        let x = inner.x + (inner.width - width) / 2;
        buf.set_stringn(
            x,
            inner.y + inner.height.saturating_sub(1) / 2,
            kept,
            usize::from(inner.width),
            palette.muted,
        );
    }
}

macro_rules! chrome_setters {
    () => {
        pub fn title(mut self, title: &'a str) -> Self {
            self.chrome.title = title;
            self
        }

        pub fn legend(mut self, legend: &'a [crate::chart::Swatch<'a>]) -> Self {
            self.chrome.legend = legend;
            self
        }

        pub fn border(mut self, border: bool) -> Self {
            self.chrome.border = border;
            self
        }

        pub fn empty(mut self, words: &'a str) -> Self {
            self.chrome.empty = words;
            self
        }
    };
}
pub(crate) use chrome_setters;

const PHRASES: [&str; 6] = [", ", " · ", " — ", " – ", " - ", " ("];

fn whole(title: &str, width: usize) -> (&str, bool) {
    let mut phrases = title;
    while text::cells(phrases) > width {
        match PHRASES.iter().filter_map(|s| phrases.rfind(s)).max() {
            Some(at) if at > 0 => phrases = phrases[..at].trim_end(),
            _ => break,
        }
    }
    if text::cells(phrases) <= width {
        return (phrases, false);
    }
    let (head, _) = text::split(title, width.saturating_sub(1));
    let ends_a_word = title[head.len()..].starts_with(' ');
    let head = match head.rfind(' ') {
        Some(at) if !ends_a_word => &head[..at],
        _ => head,
    };
    let head = head.trim_end_matches([' ', ',', ':', ';', '·', '-']);
    (head, width > 0)
}

pub(crate) struct Small {
    bytes: [u8; 48],
    len: usize,
}

impl Small {
    pub fn new() -> Self {
        Small {
            bytes: [0; 48],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl Write for Small {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut end = s.len().min(self.bytes.len() - self.len);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.bytes[self.len..self.len + end].copy_from_slice(&s.as_bytes()[..end]);
        self.len += end;
        Ok(())
    }
}

pub(crate) fn written(value: f64, step: f64, format: Option<Format<'_>>) -> Small {
    let mut out = Small::new();
    match format {
        Some(format) => {
            let _ = format(value, &mut out);
        }
        None if step <= 0.0 => {
            let mut digits = 2;
            while digits > 0
                && ((value * 10f64.powi(digits - 1)).round() - value * 10f64.powi(digits - 1)).abs()
                    < 1e-6
            {
                digits -= 1;
            }
            let digits = digits as usize;
            let _ = write!(out, "{value:.digits$}");
        }
        None => {
            let digits = (0..6)
                .find(|d| {
                    let scaled = step * 10f64.powi(*d);
                    (scaled - scaled.round()).abs() < 1e-6
                })
                .unwrap_or(6) as usize;
            let value = if value.abs() < step * 1e-6 {
                0.0
            } else {
                value
            };
            let _ = write!(out, "{value:.digits$}");
        }
    }
    out
}

pub(crate) fn known(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scale {
    pub lo: f64,
    pub hi: f64,
    pub step: f64,
}

impl Scale {
    pub fn nice(lo: f64, hi: f64, ticks: usize) -> Scale {
        let (lo, hi) = if hi > lo {
            (lo, hi)
        } else if lo == 0.0 {
            (0.0, 1.0)
        } else {
            (lo.min(0.0), lo.max(0.0))
        };
        let most = (ticks.max(1) + 1).max(3);
        let raw = (hi - lo) / ticks.max(1) as f64;
        let power = 10f64.powf(raw.log10().floor());
        let mut best: Option<Scale> = None;
        for scale in [0.1, 1.0, 10.0] {
            for m in [1.0, 2.0, 2.5, 5.0] {
                let step = m * power * scale;
                let (a, b) = ((lo / step).floor() * step, (hi / step).ceil() * step);
                let count = ((b - a) / step).round() as usize;
                if count == 0 || count > most {
                    continue;
                }
                let want = ticks.max(1);
                let better = best.is_none_or(|s| {
                    let (span, old) = (b - a, s.hi - s.lo);
                    let near = count.abs_diff(want);
                    let was = (((s.hi - s.lo) / s.step).round() as usize).abs_diff(want);
                    let same = (span - old).abs() <= old * 1e-9;
                    span < old * (1.0 - 1e-9)
                        || (same && near < was)
                        || (same && near == was && step > s.step)
                });
                if better {
                    best = Some(Scale { lo: a, hi: b, step });
                }
            }
        }
        if let Some(best) = best {
            return best;
        }
        let step = 10.0 * power;
        let lo = (lo / step).floor() * step;
        let hi = (hi / step).ceil() * step;
        Scale { lo, hi, step }
    }

    pub fn fixed(lo: f64, hi: f64, ticks: usize) -> Scale {
        let hi = if hi > lo { hi } else { lo + 1.0 };
        let span = hi - lo;
        let nice = Scale::nice(0.0, span, ticks);
        Scale {
            lo,
            hi,
            step: nice.step,
        }
    }

    pub fn ticks(&self) -> impl Iterator<Item = f64> + '_ {
        let count = ((self.hi - self.lo) / self.step).round() as usize;
        (0..=count)
            .map(move |k| self.lo + k as f64 * self.step)
            .filter(|v| *v <= self.hi + self.step * 1e-9)
    }

    pub fn share(&self, value: f64) -> f64 {
        ((value - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0)
    }
}

pub(crate) fn ticks_for(rows: u16) -> usize {
    usize::from(rows.saturating_sub(1) / 3).clamp(1, 10)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Axes {
    pub plot: Rect,
    pub gutter: u16,
    pub foot: Option<u16>,
}

pub(crate) fn gutter(scale: &Scale, format: Option<Format<'_>>) -> u16 {
    scale
        .ticks()
        .map(|v| text::cells(written(v, scale.step, format).as_str()))
        .max()
        .unwrap_or(0) as u16
        + 1
}

pub(crate) fn axes(inner: Rect, gutter: u16, right: u16, foot: bool) -> Axes {
    let foot = foot && inner.height >= 3;
    let height = inner.height - u16::from(foot);
    let gutter = if inner.width > gutter + right + 4 {
        gutter
    } else {
        0
    };
    let right = if inner.width > gutter + right + 4 {
        right
    } else {
        0
    };
    let plot = Rect::new(
        inner.x + gutter,
        inner.y,
        inner.width.saturating_sub(gutter + right),
        height,
    );
    Axes {
        plot,
        gutter,
        foot: foot.then(|| inner.y + height),
    }
}

pub(crate) fn y_labels(
    buf: &mut Buffer,
    axes: &Axes,
    scale: &Scale,
    format: Option<Format<'_>>,
    row_of: impl Fn(f64) -> u16,
    palette: &Palette,
) {
    if axes.gutter == 0 {
        return;
    }
    let mut last: Option<u16> = None;
    for value in scale.ticks() {
        let row = row_of(value);
        if last.is_some_and(|l| l.abs_diff(row) < 1) {
            continue;
        }
        let label = written(value, scale.step, format);
        let label = label.as_str();
        let width = text::cells(label) as u16;
        let x = axes.plot.x - 1 - width.min(axes.gutter - 1);
        buf.set_stringn(
            x,
            axes.plot.y + row,
            label,
            usize::from(axes.gutter - 1),
            palette.muted,
        );
        last = Some(row);
    }
}

pub(crate) fn x_stride(labels: &[&str], spacing: f64) -> usize {
    let widest = labels.iter().map(|l| text::cells(l)).max().unwrap_or(0) as f64;
    if spacing <= 0.0 {
        return labels.len().max(1);
    }
    ((widest + LABEL_GAP as f64) / spacing).ceil().max(1.0) as usize
}

pub(crate) fn x_labels(
    buf: &mut Buffer,
    inner: Rect,
    y: u16,
    labels: &[&str],
    centre: impl Fn(usize) -> u16,
    stride: usize,
    palette: &Palette,
) {
    let mut edge = inner.right();
    let n = labels.len();
    for index in (0..n).rev().step_by(stride.max(1)) {
        let label = labels[index];
        let width = text::cells(label) as u16;
        if width == 0 || width > inner.width {
            continue;
        }
        let x = centre(index)
            .saturating_sub(width / 2)
            .max(inner.x)
            .min(inner.right() - width);
        if x + width > edge {
            continue;
        }
        buf.set_string(x, y, label, palette.muted);
        edge = x.saturating_sub(LABEL_GAP);
    }
}

pub(crate) fn put(buf: &mut Buffer, x: u16, y: u16, symbol: &str, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(symbol).set_style(style);
    }
}

pub(crate) fn fade(style: Style, amount: f64) -> Style {
    match style.fg {
        Some(colour @ Color::Rgb(..)) => {
            style.fg(crate::progress::mix(colour, Color::Rgb(0, 0, 0), amount))
        }
        _ => style.add_modifier(Modifier::DIM),
    }
}

pub(crate) fn ink_on(colour: Color) -> Color {
    match colour {
        Color::Rgb(r, g, b) => {
            let luma = 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
            if luma > 140.0 {
                Color::Rgb(0x14, 0x14, 0x18)
            } else {
                Color::Rgb(0xf4, 0xf4, 0xf6)
            }
        }
        _ => Color::Reset,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nice_scale_steps_by_one_two_or_five() {
        let s = Scale::nice(0.0, 87.0, 4);
        assert_eq!((s.lo, s.hi, s.step), (0.0, 100.0, 25.0));
        let s = Scale::nice(0.0, 0.37, 3);
        assert_eq!(s.step, 0.2);
        assert_eq!(s.hi, 0.4);
        let s = Scale::nice(0.0, 58.0, 2);
        assert_eq!((s.hi, s.step), (60.0, 20.0));
        let flat = Scale::nice(5.0, 5.0, 3);
        assert!(flat.hi > flat.lo);
    }

    #[test]
    fn plain_numbers_take_the_digits_the_step_needs() {
        assert_eq!(written(40.0, 10.0, None).as_str(), "40");
        assert_eq!(written(7.5, 2.5, None).as_str(), "7.5");
        assert_eq!(written(5.0, 2.5, None).as_str(), "5.0");
        assert_eq!(written(0.25, 0.05, None).as_str(), "0.25");
        assert_eq!(written(6.0, 0.0, None).as_str(), "6");
        assert_eq!(written(6.5, 0.0, None).as_str(), "6.5");
        assert_eq!(written(1.0 / 3.0, 0.0, None).as_str(), "0.33");
        let money: Format = &|v, out| write!(out, "${v:.0}");
        assert_eq!(written(12.0, 1.0, Some(money)).as_str(), "$12");
    }

    #[test]
    fn a_small_buffer_keeps_whole_characters_when_full() {
        let mut out = Small::new();
        let _ = out.write_str(&"é".repeat(40));
        assert_eq!(out.as_str().chars().count(), 24);
    }

    #[test]
    fn a_title_too_long_ends_on_a_whole_word() {
        let title = "Spent against your usual model, per day";
        assert_eq!(whole(title, 39), (title, false));
        assert_eq!(whole(title, 38), ("Spent against your usual model", false));
        assert_eq!(whole(title, 30), ("Spent against your usual model", false));
        assert_eq!(whole(title, 29), ("Spent against your usual", true));
        assert_eq!(whole("Reads", 4), ("Rea", true));
    }

    #[test]
    fn the_legend_drops_keys_before_it_touches_the_title() {
        let keys = [Swatch::new("spent"), Swatch::new("usual")];
        let chrome = Chrome {
            title: "Per day",
            legend: &keys,
            border: true,
            empty: "",
        };
        let wide = chrome.fit(60);
        assert_eq!(wide.keys, 2);
        assert!(wide.title.0 + wide.title.1 + 2 <= wide.legend.0);
        let narrow = chrome.fit(22);
        assert_eq!(narrow.keys, 1);
        let tiny = chrome.fit(10);
        assert_eq!(tiny.keys, 0);
        assert_eq!(tiny.title.1, 9);
    }
}
