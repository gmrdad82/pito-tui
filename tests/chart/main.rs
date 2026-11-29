mod dumps;
mod gaps;
mod hits;
mod labels;

use pito_tui::Palette;
use pito_tui::dump;
use pito_tui::ratatui::buffer::Buffer;
use pito_tui::ratatui::layout::Rect;
use pito_tui::ratatui::style::Color;

pub const SIZES: [(u16, u16); 3] = [(36, 12), (100, 24), (300, 80)];

pub fn palette() -> Palette {
    Palette::new(Color::Rgb(0x5b, 0x8c, 0xff))
}

pub fn shot(width: u16, height: u16, draw: impl FnOnce(&mut Buffer, Rect)) -> Vec<String> {
    let area = Rect::new(0, 0, width, height);
    let mut buf = Buffer::empty(area);
    draw(&mut buf, area);
    let mut lines: Vec<String> = dump::text(&buf).lines().map(str::to_string).collect();
    lines.resize(usize::from(height), String::new());
    lines
}

pub fn cells(line: &str) -> Vec<char> {
    line.chars().collect()
}

pub fn braille(c: char) -> bool {
    ('\u{2801}'..='\u{28ff}').contains(&c)
}

pub fn blocks(c: char) -> bool {
    ('\u{2581}'..='\u{2588}').contains(&c) || ('\u{2589}'..='\u{258f}').contains(&c)
}

pub fn days(n: usize) -> Vec<String> {
    (1..=n).map(|d| format!("D{d}")).collect()
}

pub fn wave(n: usize) -> Vec<Option<f64>> {
    (0..n)
        .map(|i| Some(10.0 + 8.0 * (i as f64 / 3.0).sin()))
        .collect()
}
