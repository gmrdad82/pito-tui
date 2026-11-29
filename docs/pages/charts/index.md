---
title: Charts
description: "Sparklines, line, area and bar charts, a treemap, stat tiles and a track, drawn in block eighths and braille, sized to any pane, with no allocation in a steady frame."
sidebar:
  order: 0
---

![The demo's Charts screen: three stat tiles, sparklines and a load track, a braille line chart of spent against a usual cost with the band between them, a stacked area, stacked upright bars, paired horizontal bars and a treemap of models and efforts](../images/charts/charts.png)

`pito_tui::chart` draws charts into any `Rect` a screen gives them: a pane, a
list section, a band. Each chart borrows the app's numbers, so building one in
`draw` is free, and a steady frame allocates nothing. Bars and areas use block
eighths (`▁▂▃▄▅▆▇█`, `▏▎▍▌▋▊▉`), lines use braille (two by four dots a
cell), so a chart reads finer than its cells.

Every chart has an optional title, legend, rounded border and axes, takes its
colours from the palette (the accent by default, or any `Ramp` as a
gradient), and draws only what fits: the legend drops keys before it touches
a title too long drops its trailing phrases and then ends on a whole word and `…`, keys that do not fit beside the title move to the bottom border when more of them fit there, x labels skip until two cells stay between them, and y labels keep
a row each. Like the rest of the shell it has no words of its own.

- **A reading is `Option<f64>`.** `None` (or NaN) is unknown and drawn as a
  gap; a known zero is drawn as a floor (`▁` or a dot on the bottom row).
- **An empty chart says so** in the words the app passes to `.empty(...)`,
  and draws nothing when it passes none.
- **Sized by the cells it gets**, from a 36-column phone to a 4K terminal.

## The charts

| Chart | What it draws |
| --- | --- |
| `Sparkline` | One series in lower eighths, the newest readings when there are more than columns; one row or many, an inline title on one row, a low and high label on `.y_axis(true)` |
| `LineChart` | Up to eight braille series, smooth or straight, each solid or `.dashed`, with `.fill` under it and an `.end` label beside its last reading; `Between` shades the band between two series in one paint where the first is above and another where it is below; `.grid`, `.x_labels`, `.range`, `.format` |
| `AreaChart` | Up to eight series stacked in lower eighths, the cell where one series meets the next drawn in both colours |
| `BarChart` | Upright or `.horizontal`, grouped or `.stacked`, a `Swatch` per bar index for its paint and legend, `.values` labels with the swatch word on `.words`; upright bars widen and spread across the whole plot |
| `Treemap` | Weighted tiles, each with optional parts, laid along the longer side, with lines of text inside each tile in an ink that reads on it. A line too wide for its tile first drops its trailing parts (`Opus · high` to `Opus`), then ends in `…` after at least three letters, and a tile with no room for that shows no label. A name that only fits without the side padding is drawn edge to edge; a line that is a figure is drawn whole or not at all |
| `Stat` | A boxed number with a label and a foot, each given as words from longest to shortest so the longest that fits is drawn. A foot too long for the bottom border moves under the value when a free row there holds it whole, and is dropped otherwise |
| `Track` | A row of stops with the current one marked: a limit or a setting. In fewer cells than stops it scales to the width, the mark still in its place |

## A line chart

```rust
use std::fmt::Write;

use pito_tui::chart::{Between, LineChart, Series, Swatch};
use pito_tui::ratatui::{buffer::Buffer, layout::Rect, style::Color};
use pito_tui::Palette;

fn draw(buf: &mut Buffer, area: Rect, palette: &Palette, spent: &[Option<f64>], usual: &[Option<f64>], days: &[&str]) {
    let series = [
        Series::new(spent).fill(true).end("spent"),
        Series::new(usual).paint(Color::Gray).dashed(true).end("usual"),
    ];
    let bands = [Between::new(0, 1).above(Color::Magenta).below(Color::Green)];
    let keys = [
        Swatch::new("spent").mark("━"),
        Swatch::new("usual").mark("┅").paint(Color::Gray),
        Swatch::new("saved").mark("⣿").paint(Color::Green),
    ];
    let money = &|v: f64, out: &mut dyn Write| write!(out, "${v:.0}");
    LineChart::new(&series, palette)
        .title("Spent against your usual model")
        .legend(&keys)
        .border(true)
        .bands(&bands)
        .grid(true)
        .x_labels(days)
        .format(money)
        .empty("Nothing in this period")
        .draw(buf, area);
}
```

Every chart is also a ratatui `Widget`, by value and by reference, so
`frame.render_widget(chart, area)` works too.

## Bars, stacked or paired

```rust
use pito_tui::chart::{BarChart, Group, Swatch};
use pito_tui::ratatui::{buffer::Buffer, layout::Rect};
use pito_tui::Palette;

fn draw(buf: &mut Buffer, area: Rect, palette: &Palette) {
    let values = [[Some(43.0), Some(12.0)], [Some(23.0), None]];
    let groups = [Group::new("engine", &values[0]), Group::new("site", &values[1])];
    let keys = [Swatch::new("spent"), Swatch::new("saved").paint(palette.good)];
    BarChart::new(&groups, palette)
        .title("Per project")
        .keys(&keys)
        .horizontal(true)
        .values(true)
        .words(true)
        .border(true)
        .draw(buf, area);
}
```

A `None` bar is left out with its label; `.stacked(true)` puts a group's
readings end to end with one total.

## Pointing at a reading

The charts answer where a cell lands, for tooltips and clicks:
`LineChart::index_at(area, x)` and `AreaChart::index_at(area, x)` give the
reading under a column, `BarChart::bar_at(area, x, y)` the group and bar, and
`Treemap::tile_at(area, x, y)` the tile and part. `LineChart::plot(area)` and
`AreaChart::plot(area)` give the rectangle the data is drawn in.

## Try it

`cargo run --example demo`, then `4` opens the Charts screen. Headless:
`cargo run --example demo -- --dump 120x40 --keys "4"`.
