use std::cell::RefCell;
use std::rc::Rc;

use pito_tui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use pito_tui::footer::{Hint, Key};
use pito_tui::header::Section;
use pito_tui::ratatui::{Frame, layout::Rect, style::Color, widgets::Paragraph};
use pito_tui::{Cx, Head, Palette, Pick, Row, Screen, Tui, dump};

const SIZE: (u16, u16) = (100, 24);
const TABS: [&str; 4] = ["Cards", "Board", "Codes", "Settings"];
const HELP: &[Key] = &[Key::Char('o')];

type Heard = Rc<RefCell<Vec<(&'static str, MouseEventKind)>>>;
type Picked = Rc<RefCell<Vec<Option<usize>>>>;

struct Probe {
    name: &'static str,
    takes: bool,
    heard: Heard,
    picked: Picked,
}

impl Screen<()> for Probe {
    fn draw(&mut self, frame: &mut Frame, area: Rect, _palette: &Palette) {
        let body = format!("body of {}", self.name.to_lowercase());
        frame.render_widget(Paragraph::new(body), area);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
        if key.code == KeyCode::Char('p') {
            cx.pick(Pick::new("Choose", ["alpha", "beta", "gamma"]));
        }
    }

    fn mouse(&mut self, mouse: MouseEvent, _area: Rect, _cx: &mut Cx<'_, ()>) {
        if self.takes {
            self.heard.borrow_mut().push((self.name, mouse.kind));
        }
    }

    fn drags(&self) -> bool {
        self.takes
    }

    fn picked(&mut self, choice: Option<usize>, _cx: &mut Cx<'_, ()>) {
        self.picked.borrow_mut().push(choice);
    }

    fn hints(&self) -> Vec<Hint<'_>> {
        vec![Hint::new("p", "pick")]
    }
}

struct App {
    tui: Tui<()>,
    heard: Heard,
    picked: Picked,
}

fn app(stacked: bool) -> App {
    let heard = Heard::default();
    let picked = Picked::default();
    let probe = |name, takes| Probe {
        name,
        takes,
        heard: Rc::clone(&heard),
        picked: Rc::clone(&picked),
    };
    let tui = Tui::<()>::new("probe", "1.0.0", Color::Blue);
    let tui = if stacked {
        tui.head(Head::new([Row::Title, Row::Sections]))
    } else {
        tui
    };
    let mut tui = tui
        .screen(Section::new("Cards"), probe("Cards", true))
        .screen(Section::new("Board"), probe("Board", true))
        .screen(Section::new("Codes"), probe("Codes", false))
        .screen(Section::new("Settings"), probe("Settings", false))
        .overlay(Section::new("Help"), HELP, probe("Help", true));
    tui.start();
    App { tui, heard, picked }
}

fn at(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(spot: (u16, u16)) -> MouseEvent {
    at(MouseEventKind::Down(MouseButton::Left), spot)
}

fn ch(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
}

fn find(text: &str, word: &str, below: usize) -> Option<(u16, u16)> {
    text.lines()
        .enumerate()
        .skip(below)
        .find_map(|(row, line)| {
            let byte = line.find(word)?;
            let column = line[..byte].chars().count() + word.len() / 2;
            Some((u16::try_from(column).ok()?, u16::try_from(row).ok()?))
        })
}

fn tab(app: &mut App, name: &str) -> (u16, u16) {
    let text = dump::text(&app.tui.frame(SIZE.0, SIZE.1));
    find(&text, name, 0)
        .filter(|(_, row)| {
            text.lines()
                .nth(usize::from(*row))
                .is_some_and(|line| !line.contains("body of"))
        })
        .unwrap_or_else(|| panic!("no tab {name} in\n{text}"))
}

fn body(app: &mut App, name: &str) -> (u16, u16) {
    let text = dump::text(&app.tui.frame(SIZE.0, SIZE.1));
    let word = format!("body of {}", name.to_lowercase());
    find(&text, &word, 0).unwrap_or_else(|| panic!("no {word} in\n{text}"))
}

fn footer(app: &mut App) -> (u16, u16) {
    let text = dump::text(&app.tui.frame(SIZE.0, SIZE.1));
    let last = text.lines().count().saturating_sub(1);
    let row = (0..=last)
        .rev()
        .find(|row| {
            text.lines()
                .nth(*row)
                .is_some_and(|line| line.contains("pick"))
        })
        .unwrap_or_else(|| panic!("no footer in\n{text}"));
    find(&text, "pick", row).unwrap()
}

fn on(app: &App) -> Option<usize> {
    app.tui.current()
}

fn heard(app: &App) -> usize {
    app.heard.borrow().len()
}

#[test]
fn a_click_on_each_tab_switches_to_it_from_every_screen_in_both_headers() {
    for stacked in [false, true] {
        for from in 0..TABS.len() {
            for (to, name) in TABS.iter().enumerate() {
                let mut app = app(stacked);
                app.tui.go(from);
                let spot = tab(&mut app, name);
                app.tui.mouse(click(spot));
                assert_eq!(
                    on(&app),
                    Some(to),
                    "stacked {stacked}: {} to {name}",
                    TABS[from]
                );
                assert_eq!(heard(&app), 0, "the screen heard a header click");
            }
        }
    }
}

#[test]
fn a_click_on_a_tab_leaves_an_open_overlay_for_that_tab() {
    for stacked in [false, true] {
        for (to, name) in TABS.iter().enumerate() {
            let mut app = app(stacked);
            let spot = tab(&mut app, name);
            app.tui.key(ch('o'));
            assert!(
                dump::text(&app.tui.frame(SIZE.0, SIZE.1)).contains("body of help"),
                "the overlay did not open"
            );
            app.tui.mouse(click(spot));
            assert_eq!(on(&app), Some(to), "stacked {stacked}: help to {name}");
            assert!(
                dump::text(&app.tui.frame(SIZE.0, SIZE.1))
                    .contains(&format!("body of {}", name.to_lowercase()))
            );
            assert_eq!(heard(&app), 0);
        }
    }
}

#[test]
fn hovers_and_wheels_on_the_header_and_footer_never_reach_a_screen_that_takes_the_mouse() {
    for stacked in [false, true] {
        let mut app = app(stacked);
        let header = tab(&mut app, "Codes");
        let foot = footer(&mut app);
        for spot in [header, foot] {
            for kind in [
                MouseEventKind::Moved,
                MouseEventKind::ScrollDown,
                MouseEventKind::ScrollUp,
                MouseEventKind::Down(MouseButton::Left),
            ] {
                app.tui.mouse(at(kind, spot));
            }
        }
        assert_eq!(on(&app), Some(2), "stacked {stacked}");
        app.tui.go(0);
        for spot in [tab(&mut app, "Board"), footer(&mut app)] {
            app.tui.mouse(at(MouseEventKind::Moved, spot));
            app.tui.mouse(at(MouseEventKind::ScrollDown, spot));
        }
        let foot = footer(&mut app);
        app.tui.mouse(click(foot));
        assert_eq!(on(&app), Some(0));
        assert_eq!(heard(&app), 0, "stacked {stacked}");
        let inside = body(&mut app, "Cards");
        app.tui.mouse(at(MouseEventKind::ScrollDown, inside));
        app.tui.mouse(click(inside));
        assert_eq!(
            *app.heard.borrow(),
            [
                ("Cards", MouseEventKind::ScrollDown),
                ("Cards", MouseEventKind::Down(MouseButton::Left)),
            ]
        );
    }
}

#[test]
fn a_pick_takes_a_click_on_its_row_and_nothing_under_it_moves() {
    let mut app = app(false);
    let header = tab(&mut app, "Settings");
    app.tui.key(ch('p'));
    let text = dump::text(&app.tui.frame(SIZE.0, SIZE.1));
    let gamma = find(&text, "gamma", 0).unwrap();
    app.tui.mouse(click(header));
    app.tui.mouse(at(MouseEventKind::ScrollDown, gamma));
    assert_eq!(on(&app), Some(0));
    assert!(app.picked.borrow().is_empty());
    app.tui.mouse(click(gamma));
    assert_eq!(*app.picked.borrow(), [Some(2)]);
    assert!(!dump::text(&app.tui.frame(SIZE.0, SIZE.1)).contains("gamma"));
    assert_eq!(heard(&app), 0);
}
