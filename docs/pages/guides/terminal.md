---
title: Give the terminal back, always
description: How the shell restores the terminal on quit, error, panic and signals, how an app's own panic hook fits in, and the paced loop underneath.
sidebar:
  order: 100
---

## What the shell turns on, and off again

`Tui::run` enters the terminal through `Term`: raw mode, the alternate screen,
bracketed paste and focus reporting, plus mouse capture only when the app
asks with `Tui::modes(Modes::new().mouse(true))`; with mouse capture on, a
drag selects and copies text through the shell instead of the terminal
([Select and copy text](../selection/)). `Term` remembers each one it turned
on, and turns exactly those off again:

- on quit, and when `run` returns an error;
- on a panic on the UI thread, before the panic message prints;
- on Unix, on `SIGHUP` (the terminal going away: a closed tmux pane or
  window), `SIGTERM` and `SIGINT` while the loop runs. These end the loop as a
  quit does, without asking: every command the shell started gets stopped,
  the terminal is given back, and then the process ends by that same signal,
  as it would have without the shell. Before the loop and after it, those
  signals keep their default action;
- on Unix, on a suspend (`SIGTSTP`) while the loop runs. The app stops once
  the terminal is given back; on `SIGCONT` the shell turns the same modes on
  again, repaints the whole screen and counts the terminal as focused. In raw
  mode `ctrl+z` is an ordinary key, so it suspends nothing by itself.

A panic on a worker thread leaves the running app alone.

With mouse capture on, the shell reads every mouse event before a screen
does. A click on a header tab or group goes there from every screen, an open
overlay included. A left click on the status words at the right of the title
rule calls `Screen::status_clicked` on the screen that gave them, the app
screen when its words are the ones shown. A click, hover or wheel turn on the header or the footer
never reaches `Screen::mouse`, so a screen that takes the mouse for its own
rows gets only what lands in its area (a drag or release that started there
still follows it out). While a `Pick` is open, a click on one of its rows
picks it and nothing under it moves; while a modal, a confirm or the quit
guard is open, nothing under it hears the mouse. Leave capture on for the
whole run: an app that turns it off on some screens loses header clicks
there.

On the alternate screen (not on Windows), `Term` also pushes the keyboard
event-type flags and turns off the terminal's alternate scroll, and undoes
both before it leaves that screen. Where the terminal honours alternate
scroll, the wheel then sends no arrows at all. In kitty, with the mouse not
captured, each wheel step still arrives as an arrow press and its release a
few milliseconds later; the shell drops those pairs, so the wheel doesn't move
a list like arrow keys. Real arrows and held keys are unchanged.

`Modes::new().wheel_keys(true)` keeps alternate scroll on while the flags are
pushed. With the mouse not captured, each wheel step then arrives as an arrow
press, kitty's pairs too, and moves a list like the arrow keys, while a drag
still selects text in the terminal. On exit alternate scroll is given back as
before. With `mouse(true)` the terminal reports the wheel as mouse events, and
`wheel_keys` changes nothing.

## An app's own panic hook

A hook the app installs before `run` still runs, after the shell has given
the terminal back on a UI-thread panic. A hook that ends the process calls
`pito_tui::restore()` first, so a panic on a worker thread gives the terminal
back too:

```rust
std::panic::set_hook(Box::new(|info| {
    pito_tui::restore();
    eprintln!("{info}");
    std::process::exit(101);
}));
```

Any thread may call `restore()`: the first call gives the terminal back and
waits for a frame being drawn to finish, later calls do nothing, and the
shell draws nothing after it.

## The loop underneath

The loop draws at most one frame every 8.333 ms (120 fps), batches every wake
that came in since, and draws nothing while nothing changes. An input thread
and the app's workers wake one channel; otherwise the loop sleeps until the
next wake or deadline. Each frame is a synchronized update, so the terminal
never shows half of one.

While the terminal is unfocused the loop draws at most one frame every
33.333 ms (30 fps), and regaining focus brings 120 back at once. A change of
focus by itself draws nothing, and a terminal that never reports focus counts
as focused. `Cx::terminal_focused()` tells a callback which it is.
`Modes::new().focus(false)` leaves focus reporting off, and the loop then
stays at 120. Inside tmux, the reports arrive with `focus-events` on.

An app that keeps its own loop uses the same parts: `Term::enter(Modes)`,
`listen(sender)` for the input thread, `Waker` for its workers, `Pace` and
`wait_until(now, dirty, &pace, deadlines)` for the pacing (`pace.focus(false)`
on `Event::FocusLost` and `pace.focus(true)` on `Event::FocusGained`), and
`Tui::run_in(&mut term)` to run the shell inside a terminal it already
holds. It reads input through `listen`, never `crossterm::event::read()`
directly: under the keyboard flags kitty also reports key releases and
repeats, and `listen` drops the releases and the wheel's pairs and hands a
repeat on as a press.

Next: [Move an existing app onto the shell](../adopting/).
