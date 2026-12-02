use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use pito_tui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use pito_tui::layer::Event;
use pito_tui::ratatui::{Frame, layout::Rect, widgets::Paragraph};
use pito_tui::{Choice, Cx, Modal, Palette, Screen, Side, Tui, dump};

const SIZES: [(u16, u16); 2] = [(120, 40), (220, 60)];
const LIST: u64 = 1;
const TEXT: u64 = 2;
const CLOSER: u64 = 3;

type Heard = Rc<RefCell<Vec<(u64, Event)>>>;

struct Desk {
    heard: Heard,
}

impl Screen<()> for Desk {
    fn draw(&mut self, frame: &mut Frame, area: Rect, _palette: &Palette) {
        frame.render_widget(Paragraph::new("the desk behind"), area);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
        match key.code {
            KeyCode::Char('d') => cx.open(
                Modal::drawer(LIST, "Jobs")
                    .text([pito_tui::ratatui::text::Line::from("Pick one.")])
                    .list((0..90).map(|at| Choice::new(format!("job {at:02}")))),
            ),
            KeyCode::Char('n') => cx.open(Modal::drawer(TEXT, "Notes").side(Side::Bottom).text(
                (0..90).map(|at| pito_tui::ratatui::text::Line::from(format!("note line {at:02}"))),
            )),
            KeyCode::Char('l') => cx.open(
                Modal::drawer(LIST, "Left")
                    .side(Side::Left)
                    .list([Choice::new("only")]),
            ),
            KeyCode::Char('c') => {
                cx.open(Modal::drawer(CLOSER, "Closer").list([Choice::new("done")]))
            }
            _ => {}
        }
    }

    fn layer(&mut self, id: u64, event: Event, cx: &mut Cx<'_, ()>) {
        if id == CLOSER && matches!(event, Event::Chosen { .. }) {
            cx.close(id);
        }
        self.heard.borrow_mut().push((id, event));
    }
}

fn app() -> (Tui<()>, Heard) {
    let heard = Heard::default();
    let mut tui = Tui::new("drawers", "0.0.0", pito_tui::ratatui::style::Color::Blue).screen(
        "Desk",
        Desk {
            heard: heard.clone(),
        },
    );
    tui.start();
    tui.settle();
    (tui, heard)
}

fn key(tui: &mut Tui<()>, code: KeyCode) {
    tui.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn mouse(tui: &mut Tui<()>, kind: MouseEventKind, column: u16, row: u16) {
    tui.mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn click(tui: &mut Tui<()>, column: u16, row: u16) {
    mouse(tui, MouseEventKind::Down(MouseButton::Left), column, row);
}

fn text(tui: &mut Tui<()>, size: (u16, u16)) -> String {
    dump::text(&tui.frame(size.0, size.1))
}

fn settle(tui: &mut Tui<()>, size: (u16, u16)) -> String {
    tui.advance(Duration::from_millis(400));
    text(tui, size);
    text(tui, size)
}

fn find(shown: &str, needle: &str) -> Option<(u16, u16)> {
    shown.lines().enumerate().find_map(|(row, line)| {
        line.find(needle).map(|byte| {
            (
                u16::try_from(line[..byte].chars().count()).unwrap_or(0),
                u16::try_from(row).unwrap_or(0),
            )
        })
    })
}

fn panel_left(shown: &str) -> Option<u16> {
    find(shown, "╭ Jobs").map(|at| at.0)
}

#[test]
fn a_drawer_slides_in_from_the_side_and_rests_at_its_share() {
    for size in SIZES {
        let (mut tui, _) = app();
        assert!(!text(&mut tui, size).contains("Jobs"));
        key(&mut tui, KeyCode::Char('d'));
        let start = text(&mut tui, size);
        tui.advance(Duration::from_millis(60));
        let middle = text(&mut tui, size);
        let rest = settle(&mut tui, size);
        let (a, b, c) = (
            panel_left(&start),
            panel_left(&middle),
            panel_left(&rest).expect("the drawer rests"),
        );
        assert!(a.is_none_or(|a| a >= b.unwrap_or(0)), "{size:?}");
        assert!(b.is_none_or(|b| b > c), "{size:?}: eased, still moving");
        let width = size.0 - c;
        assert!(
            (width as i32 - i32::from(size.0) * 40 / 100).abs() <= 2,
            "{size:?}: {width} wide"
        );
        assert!(
            rest.contains("the desk behind"),
            "{size:?}: desk still shows"
        );
        assert!(rest.contains("job 00") && rest.contains("Pick one."));
    }
}

#[test]
fn keys_scroll_the_list_pick_a_row_and_esc_closes() {
    for size in SIZES {
        let (mut tui, heard) = app();
        key(&mut tui, KeyCode::Char('d'));
        settle(&mut tui, size);
        for _ in 0..85 {
            key(&mut tui, KeyCode::Down);
        }
        let shown = settle(&mut tui, size);
        assert!(shown.contains("job 85"), "{size:?}: scrolled to the row");
        assert!(!shown.contains("job 00"), "{size:?}: the top scrolled off");
        key(&mut tui, KeyCode::Enter);
        assert!(
            heard
                .borrow()
                .iter()
                .any(|(id, e)| *id == LIST && matches!(e, Event::Chosen { choice: 85, .. }))
        );
        heard.borrow_mut().clear();
        key(&mut tui, KeyCode::Esc);
        assert_eq!(heard.borrow().as_slice(), [(LIST, Event::Closed)]);
        let leaving = text(&mut tui, size);
        assert!(leaving.contains("Jobs"), "{size:?}: eased out, not cut");
        let gone = settle(&mut tui, size);
        assert!(!gone.contains("Jobs"), "{size:?}: gone after the slide");
        assert!(gone.contains("the desk behind"));
    }
}

#[test]
fn the_wheel_scrolls_a_click_picks_and_a_click_outside_closes() {
    for size in SIZES {
        let (mut tui, heard) = app();
        key(&mut tui, KeyCode::Char('d'));
        let shown = settle(&mut tui, size);
        let (x, row) = find(&shown, "job 00").expect("first row");
        for _ in 0..20 {
            mouse(&mut tui, MouseEventKind::ScrollDown, x + 2, row + 3);
        }
        let scrolled = settle(&mut tui, size);
        assert!(!scrolled.contains("job 00"), "{size:?}: the wheel scrolled");
        let moved = heard
            .borrow()
            .iter()
            .filter(|(_, e)| matches!(e, Event::Moved { .. }))
            .count();
        assert!(moved > 0);
        let (px, py) = find(&scrolled, "job 5")
            .or(find(&scrolled, "job 4"))
            .expect("a row");
        click(&mut tui, px + 1, py);
        let picked = heard
            .borrow()
            .iter()
            .any(|(_, e)| matches!(e, Event::Chosen { .. }));
        assert!(picked, "{size:?}: a click on a row picks it");
        heard.borrow_mut().clear();
        click(&mut tui, 1, size.1 / 2);
        assert_eq!(heard.borrow().as_slice(), [(LIST, Event::Closed)]);
        assert!(!settle(&mut tui, size).contains("Jobs"));
    }
}

#[test]
fn a_click_inside_the_drawer_off_a_row_keeps_it_open() {
    let size = SIZES[0];
    let (mut tui, heard) = app();
    key(&mut tui, KeyCode::Char('d'));
    let shown = settle(&mut tui, size);
    let (x, y) = find(&shown, "Pick one.").expect("the text");
    click(&mut tui, x + 1, y);
    assert!(heard.borrow().is_empty());
    assert!(settle(&mut tui, size).contains("Jobs"));
}

#[test]
fn a_bottom_drawer_of_text_scrolls_by_keys_and_wheel_and_a_left_one_opens_left() {
    for size in SIZES {
        let (mut tui, _) = app();
        key(&mut tui, KeyCode::Char('n'));
        let shown = settle(&mut tui, size);
        let (_, top) = find(&shown, "╭ Notes").expect("a bottom drawer");
        assert!(
            (i32::from(size.1) - i32::from(top) - i32::from(size.1) / 2).abs() <= 6,
            "{size:?}: about half the height"
        );
        assert!(shown.contains("note line 00") && !shown.contains("note line 60"));
        key(&mut tui, KeyCode::PageDown);
        key(&mut tui, KeyCode::Down);
        let down = settle(&mut tui, size);
        assert!(!down.contains("note line 00"), "{size:?}: keys scrolled");
        key(&mut tui, KeyCode::End);
        let end = settle(&mut tui, size);
        assert!(
            end.contains("note line 89"),
            "{size:?}: the end is reachable"
        );
        for _ in 0..40 {
            mouse(&mut tui, MouseEventKind::ScrollUp, 5, top + 3);
        }
        assert!(settle(&mut tui, size).contains("note line 00"));
        key(&mut tui, KeyCode::Esc);
        assert!(!settle(&mut tui, size).contains("Notes"));
        key(&mut tui, KeyCode::Char('l'));
        let left = settle(&mut tui, size);
        assert!(find(&left, "╭ Left").is_some_and(|at| at.0 <= 3));
    }
}

#[test]
fn the_app_can_close_a_drawer_and_it_still_eases_out() {
    let size = SIZES[0];
    let (mut tui, _) = app();
    key(&mut tui, KeyCode::Char('c'));
    settle(&mut tui, size);
    key(&mut tui, KeyCode::Enter);
    tui.advance(Duration::from_millis(60));
    assert!(text(&mut tui, size).contains("Closer"));
    assert!(!settle(&mut tui, size).contains("Closer"));
    key(&mut tui, KeyCode::Char('d'));
    assert!(
        settle(&mut tui, size).contains("Jobs"),
        "keys reach the desk again"
    );
}
