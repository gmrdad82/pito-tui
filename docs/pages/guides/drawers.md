---
title: Drawers
description: A panel that eases in from the side or the bottom with its own list or text, keys and mouse, and closes on esc or a click outside.
sidebar:
  order: 140
---

A drawer is a `Modal` that docks to an edge of the content instead of floating
in the middle. It takes the same parts (`text`, `list`, `field`), the same
`hints`, and tells the screen what happens through the same
`layer(id, Event, cx)`.

```rust
const JOBS: u64 = 1;

fn jobs() -> Modal {
    Modal::drawer(JOBS, "Jobs")
        .text([Line::from("Pick one to run it.")])
        .list(NAMES.map(Choice::new))
        .hints([Hint::new("↑↓", "move"), Hint::new("enter", "run"), Hint::new("esc", "close")])
}

fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
    if key.code == KeyCode::Char('d') {
        cx.open(jobs());
    }
}

fn layer(&mut self, id: u64, event: Event, cx: &mut Cx<'_, ()>) {
    if let (JOBS, Event::Chosen { choice, .. }) = (id, event) {
        cx.close(JOBS);
        self.run(choice);
    }
}
```

- `Modal::drawer(id, title)` docks to the right; `.side(Side::Left)`,
  `.side(Side::Right)` or `.side(Side::Bottom)` picks the edge.
- `.share(percent)` sets how much of the content it takes (40 by default,
  50 is typical for the bottom); `.width(cells)` sets a fixed width instead.
  A side drawer is never narrower than 30 cells.
- The list fills the drawer's height and scrolls inside it. A drawer of
  text alone scrolls instead.

## Keys

- `↑` `↓` `pgup` `pgdn` move through the list, or scroll the text; `home` and
  `end` jump to its ends. Over a list `enter` picks the row (`Chosen`).
- `esc` closes it (`Closed`), and so do the `cancel_keys` and `close_keys` an
  app sets.
- While it is open it takes every key, like any modal.

## Mouse

- The wheel over the drawer scrolls its list or text.
- A left click on a row picks it, the same as `enter`.
- A left click anywhere outside the drawer closes it (`Closed`); a click
  inside that lands on no row does nothing.

## Motion

The drawer eases in over 180 ms and eases out the same way, on every close:
`esc`, a click outside, or `Cx::close(id)` from the app. `Closed` reaches the
screen as the close starts, and the drawer takes no more input while it
leaves; the loop draws every frame until it is gone.

## Headless

`Tui::advance(Duration)` moves the loop's moment, so a test or a dump sees the
drawer mid-slide or at rest. The `drawer_demo` example is a whole app that
opens a jobs drawer on `d` and a notes drawer on `n`:

```text
$ cargo run --example drawer_demo -- --dump 120x40 d advance 300
$ cargo run --example drawer_demo -- --dump 120x40 n advance 300 PageDown
$ cargo run --example drawer_demo -- --dump 220x60 d advance 300 click 4,20
```

Its words are keys, `advance MS`, `click X,Y`, `up X,Y` and `down X,Y` (the
wheel).
