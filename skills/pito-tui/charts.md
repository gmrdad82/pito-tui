# Charts

`pito_tui::chart` draws charts into any `Rect` a screen gets: a pane, a list
section, a band. Build the chart in `draw` from the app's own data; it borrows
slices and allocates nothing in a steady frame. The full page with pictures is
`docs/pages/charts/index.md`.

## Pick a chart

| Want | Use |
|---|---|
| A trend in one row or a few | `Sparkline::new(&values, &palette)` |
| Two series over days, the gap between them shaded | `LineChart` with `Series` and `Between` |
| Parts of a total over time | `AreaChart` with several `Series` (stacked) |
| A number per name, two side by side | `BarChart::new(&groups, &palette).horizontal(true)` |
| Parts per day, end to end | `BarChart` with `.stacked(true)` |
| Shares of a whole, with parts inside each | `Treemap` with `Tile::new(..).parts(&tiles)` |
| One big number with a label | `Stat` |
| A setting on a scale of stops | `Track` |

## Rules

- A reading is `Option<f64>`: `None` is unknown and drawn as a gap; never turn
  it into `0.0`. A known zero draws a floor.
- The chart has no words: the title, legend words, end labels, x labels and
  the `.empty(...)` words all come from the app. Without `.empty` an empty
  chart draws nothing.
- Colours: `Paint::Accent` (the default, the palette's accent), any `Style` or
  `Color`, or a `Ramp` for a gradient along the value (`Ramp::accent(&palette)`,
  `Ramp::load()`). Legend keys are `Swatch::new(word).mark(glyph).paint(..)`;
  for `BarChart`, `.keys(&swatches)` sets each bar index's paint and the legend.
- Numbers on axes and bars: plain by default; pass `.format(&|v, out| write!(out, "${v:.0}"))`
  for money or units.
- Mouse: `LineChart::index_at`, `AreaChart::index_at`, `BarChart::bar_at`,
  `Treemap::tile_at` map a cell to the reading under it.

## Check it headless

```sh
cargo run --example demo -- --dump 120x40 --keys "4"
```

Draw a chart into a `Buffer` in a test and read it with `dump::text(&buf)`;
check it at a phone size, a desktop size and a 4K size. A gap test keeps a
`None` blank, and an `_allocation` test draws a chart twice and counts zero
allocations on the second.
