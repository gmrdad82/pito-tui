use std::cell::RefCell;
use std::rc::Rc;

use pito_tui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use pito_tui::header::Section;
use pito_tui::ratatui::{Frame, layout::Rect, style::Color, style::Style, widgets::Paragraph};
use pito_tui::{Cx, Head, Palette, Pick, Row, Screen, Tui, dump};

const SIZE: (u16, u16) = (100, 24);
const TABS: [&str; 2] = ["Cards", "Board"];

type Clicks = Rc<RefCell<Vec<&'static str>>>;

struct Probe {
    name: &'static str,
    status: Option<&'static str>,
    clicks: Clicks,
}

impl Screen<()> for Probe {
    fn draw(&mut self, frame: &mut Frame, area: Rect, _palette: &Palette) {
        frame.render_widget(Paragraph::new("body"), area);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
        if key.code == KeyCode::Char('p') {
            cx.pick(Pick::new("Choose", ["alpha", "beta"]));
        }
    }

    fn status(&self) -> Option<(String, Style)> {
        self.status.map(|text| (text.to_string(), Style::new()))
    }

    fn status_clicked(&mut self, _cx: &mut Cx<'_, ()>) {
        self.clicks.borrow_mut().push(self.name);
    }
}

fn app(stacked: bool, app_status: Option<&'static str>) -> (Tui<()>, Clicks) {
    let clicks = Clicks::default();
    let probe = |name, status| Probe {
        name,
        status,
        clicks: Rc::clone(&clicks),
    };
    let tui = Tui::<()>::new("probe", "1.0.0", Color::Blue);
    let tui = if stacked {
        tui.head(Head::new([Row::Title, Row::Sections]))
    } else {
        tui
    };
    let tui = match app_status {
        Some(text) => tui.app(probe("App", Some(text))),
        None => tui,
    };
    let mut tui = tui
        .screen(Section::new("Cards"), probe("Cards", Some("all cards")))
        .screen(Section::new("Board"), probe("Board", Some("whole board")));
    tui.start();
    (tui, clicks)
}

fn click((column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn find(tui: &mut Tui<()>, word: &str) -> (u16, u16) {
    let text = dump::text(&tui.frame(SIZE.0, SIZE.1));
    text.lines()
        .enumerate()
        .find_map(|(row, line)| {
            let byte = line.find(word)?;
            let column = line[..byte].chars().count();
            Some((u16::try_from(column).ok()?, u16::try_from(row).ok()?))
        })
        .unwrap_or_else(|| panic!("no {word} in\n{text}"))
}

fn words(tui: &mut Tui<()>, word: &str) -> [(u16, u16); 2] {
    let (column, row) = find(tui, word);
    let last = column + u16::try_from(word.chars().count()).unwrap() - 1;
    [(column, row), (last, row)]
}

#[test]
fn a_click_on_the_status_words_reaches_the_screen_that_gave_them_from_each_tab() {
    for stacked in [false, true] {
        for (index, name) in TABS.iter().enumerate() {
            let (mut tui, clicks) = app(stacked, None);
            tui.go(index);
            let word = if index == 0 {
                "all cards"
            } else {
                "whole board"
            };
            for spot in words(&mut tui, word) {
                tui.mouse(click(spot));
            }
            assert_eq!(*clicks.borrow(), [*name, *name], "stacked {stacked}");
            assert_eq!(tui.current(), Some(index));
        }
    }
}

#[test]
fn the_app_screen_hears_the_click_when_its_words_are_shown() {
    for stacked in [false, true] {
        let (mut tui, clicks) = app(stacked, Some("all spaces"));
        tui.go(1);
        let [first, _] = words(&mut tui, "all spaces");
        tui.mouse(click(first));
        assert_eq!(*clicks.borrow(), ["App"], "stacked {stacked}");
    }
}

#[test]
fn a_click_beside_the_status_words_or_on_a_tab_does_not_call_it() {
    for stacked in [false, true] {
        let (mut tui, clicks) = app(stacked, None);
        let [(first, row), (last, _)] = words(&mut tui, "all cards");
        tui.mouse(click((first - 1, row)));
        tui.mouse(click((first - 3, row)));
        tui.mouse(click((last + 1, row)));
        tui.mouse(click((last + 2, row)));
        let board = find(&mut tui, "Board");
        tui.mouse(click(board));
        assert_eq!(tui.current(), Some(1), "stacked {stacked}");
        let cards = find(&mut tui, "Cards");
        tui.mouse(click(cards));
        assert_eq!(tui.current(), Some(0), "stacked {stacked}");
        assert!(clicks.borrow().is_empty(), "stacked {stacked}");
    }
}

#[test]
fn a_click_on_the_status_words_while_a_pick_is_open_does_not_call_it() {
    for stacked in [false, true] {
        let (mut tui, clicks) = app(stacked, None);
        let [first, _] = words(&mut tui, "all cards");
        tui.key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
        assert!(dump::text(&tui.frame(SIZE.0, SIZE.1)).contains("alpha"));
        tui.mouse(click(first));
        assert!(clicks.borrow().is_empty(), "stacked {stacked}");
        assert!(dump::text(&tui.frame(SIZE.0, SIZE.1)).contains("alpha"));
    }
}
