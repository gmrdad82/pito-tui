use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::Widget;

use super::{Chrome, chrome_setters, ink_on, put};
use crate::Palette;
use crate::text;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile<'a> {
    pub lines: &'a [&'a str],
    pub weight: f64,
    pub colour: Color,
    pub parts: &'a [Tile<'a>],
}

impl<'a> Tile<'a> {
    pub const fn new(lines: &'a [&'a str], weight: f64, colour: Color) -> Self {
        Tile {
            lines,
            weight,
            colour,
            parts: &[],
        }
    }

    pub const fn parts(mut self, parts: &'a [Tile<'a>]) -> Self {
        self.parts = parts;
        self
    }
}

#[derive(Clone, Copy)]
pub struct Treemap<'a> {
    chrome: Chrome<'a>,
    tiles: &'a [Tile<'a>],
    gap: u16,
    tall: u16,
    palette: Palette,
}

fn weight(tile: &Tile<'_>) -> f64 {
    if tile.weight.is_finite() && tile.weight > 0.0 {
        tile.weight
    } else {
        0.0
    }
}

fn slices(tiles: &[Tile<'_>], length: u16, gap: u16, mut each: impl FnMut(usize, u16, u16)) {
    let live = tiles.iter().filter(|t| weight(t) > 0.0).count() as u16;
    if live == 0 || length == 0 {
        return;
    }
    let gap = if length > gap * (live - 1) + live {
        gap
    } else {
        0
    };
    let room = f64::from(length - gap * (live - 1));
    let total: f64 = tiles.iter().map(weight).sum();
    let mut before = 0.0;
    let mut seen = 0u16;
    for (index, tile) in tiles.iter().enumerate() {
        let w = weight(tile);
        if w <= 0.0 {
            continue;
        }
        let start = (room * before / total).round() as u16;
        before += w;
        let end = (room * before / total).round() as u16;
        if end > start {
            each(index, start + seen * gap, end - start);
        }
        seen += 1;
    }
}

fn split(tiles: &[Tile<'_>], area: Rect, gap: u16, tall: u16, mut each: impl FnMut(usize, Rect)) {
    let across = area.width >= area.height * tall;
    let length = if across { area.width } else { area.height };
    slices(tiles, length, gap, |index, start, len| {
        let rect = if across {
            Rect::new(area.x + start, area.y, len, area.height)
        } else {
            Rect::new(area.x, area.y + start, area.width, len)
        };
        each(index, rect);
    });
}

const SEPARATORS: [&str; 7] = [" · ", " | ", " — ", " – ", " - ", " / ", " ("];

const READABLE: usize = 3;

fn short(line: &str, room: usize) -> &str {
    let mut kept = line;
    while text::cells(kept) > room {
        match SEPARATORS.iter().filter_map(|s| kept.rfind(s)).max() {
            Some(at) if at > 0 => kept = kept[..at].trim_end(),
            _ => break,
        }
    }
    kept
}

fn figure(line: &str) -> bool {
    line.chars()
        .find(|c| c.is_alphanumeric())
        .is_some_and(char::is_numeric)
}

impl<'a> Treemap<'a> {
    pub fn new(tiles: &'a [Tile<'a>], palette: &Palette) -> Self {
        Treemap {
            chrome: Chrome::default(),
            tiles,
            gap: 1,
            tall: 2,
            palette: *palette,
        }
    }

    chrome_setters!();

    pub fn gap(mut self, gap: u16) -> Self {
        self.gap = gap;
        self
    }

    pub fn tall(mut self, tall: u16) -> Self {
        self.tall = tall.max(1);
        self
    }

    fn each(&self, area: Rect, mut visit: impl FnMut(usize, Option<usize>, Rect)) {
        let (inner, _) = self.chrome.heading(area);
        split(self.tiles, inner, self.gap, self.tall, |g, rect| {
            let group = &self.tiles[g];
            if group.parts.iter().any(|p| weight(p) > 0.0) {
                split(group.parts, rect, 0, self.tall, |p, part| {
                    visit(g, Some(p), part);
                });
            } else {
                visit(g, None, rect);
            }
        });
    }

    pub fn tile_at(&self, area: Rect, x: u16, y: u16) -> Option<(usize, Option<usize>)> {
        let mut hit = None;
        self.each(area, |g, p, rect| {
            if rect.contains((x, y).into()) {
                hit = Some((g, p));
            }
        });
        hit
    }

    pub fn draw(&self, buf: &mut Buffer, area: Rect) {
        let palette = self.palette;
        let inner = self.chrome.draw(buf, area, &palette);
        if self.tiles.iter().all(|t| weight(t) <= 0.0) {
            self.chrome.say_empty(buf, inner, &palette);
            return;
        }
        self.each(area, |g, p, rect| {
            let tile = match p {
                Some(p) => &self.tiles[g].parts[p],
                None => &self.tiles[g],
            };
            let style = if palette.mono {
                Style::new().add_modifier(Modifier::REVERSED)
            } else {
                Style::new().bg(tile.colour).fg(ink_on(tile.colour))
            };
            for y in rect.top()..rect.bottom() {
                for x in rect.left()..rect.right() {
                    put(buf, x, y, " ", style);
                }
            }
            if rect.width < 3 {
                return;
            }
            let width = usize::from(rect.width);
            let flush = tile
                .lines
                .first()
                .is_some_and(|name| text::cells(short(name, width - 2)) == width);
            let pad = u16::from(!flush);
            let room = width - 2 * usize::from(pad);
            let spare = width - usize::from(pad);
            for (i, line) in tile.lines.iter().take(usize::from(rect.height)).enumerate() {
                let ink = if i == 0 {
                    style.add_modifier(Modifier::BOLD)
                } else {
                    style
                };
                let (x, y) = (rect.x + pad, rect.y + i as u16);
                let line = if text::cells(line) <= room {
                    line
                } else {
                    short(line, room)
                };
                if text::cells(line) <= spare {
                    buf.set_stringn(x, y, line, spare, ink);
                    continue;
                }
                let cut = (!figure(line))
                    .then(|| text::cut(line, spare - 1))
                    .flatten()
                    .filter(|kept| text::cells(kept) >= READABLE);
                if let Some(kept) = cut {
                    let (end, _) = buf.set_stringn(x, y, kept, spare - 1, ink);
                    buf.set_stringn(end, y, "…", 1, ink);
                } else if i == 0 {
                    break;
                }
            }
        });
    }
}

impl Widget for Treemap<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}

impl Widget for &Treemap<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        self.draw(buf, area);
    }
}
