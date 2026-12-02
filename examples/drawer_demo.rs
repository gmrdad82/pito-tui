use std::env;
use std::process::ExitCode;
use std::time::Duration;

use pito_tui::crossterm::event::{KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use pito_tui::footer::Hint;
use pito_tui::header::NavKeys;
use pito_tui::layer::Event;
use pito_tui::list::{Column, Key, List, Row};
use pito_tui::ratatui::{Frame, layout::Rect, style::Color, text::Line};
use pito_tui::{Choice, Cx, Modal, Modes, Palette, Screen, Side, Toast, Tui, Words, dump};

const NAME: &str = "drawer_demo";
const JOBS: Modalid = Modalid(1);
const NOTES: Modalid = Modalid(2);
const SKY: [&str; 4] = [
    "   ·    ✦        ·         ·      ✧       ·        ✦     ·",
    " ✧         ·  ☾       ✦         ·       ·     ✧        ·",
    "      /\\        ·      /\\/\\         ·        /\\     ✦",
    "   __/  \\___/\\_______/    \\___/\\_____/\\_____/  \\______",
];
const NAMES: [&str; 30] = [
    "deploy api",
    "build docs",
    "rotate logs",
    "renew certs",
    "warm caches",
    "sync mirrors",
    "prune images",
    "index search",
    "send digests",
    "check backups",
    "scan uploads",
    "compact tables",
    "refresh tokens",
    "ship metrics",
    "clean temp",
    "verify dns",
    "reload proxy",
    "snapshot disks",
    "rebuild thumbs",
    "expire sessions",
    "audit access",
    "tune queues",
    "rotate keys",
    "age out drafts",
    "merge reports",
    "balance shards",
    "vacuum db",
    "trim caches",
    "probe hosts",
    "close the day",
];

#[derive(Clone, Copy)]
struct Modalid(u64);

struct Desk {
    list: List,
    picked: Option<usize>,
}

impl Desk {
    fn new() -> Self {
        let rows = NAMES.iter().take(6).map(|name| Row::new([*name, "ops"]));
        Desk {
            list: List::new().with_rows(rows),
            picked: None,
        }
    }
}

fn jobs() -> Modal {
    Modal::drawer(JOBS.0, "Jobs")
        .text([Line::from("Pick one to run it.")])
        .list((0..120).map(|at| Choice::new(format!("{} {:03}", NAMES[at % NAMES.len()], at + 1))))
        .hints([
            Hint::new("↑↓", "move"),
            Hint::new("enter", "run"),
            Hint::new("esc", "close"),
        ])
}

fn notes() -> Modal {
    let lines = (1..=60)
        .map(|at| {
            Line::from(format!(
                "{at:02} the night shift wrote this note about rack {at}"
            ))
        })
        .collect::<Vec<_>>();
    Modal::drawer(NOTES.0, "Notes")
        .side(Side::Bottom)
        .share(50)
        .text(lines)
        .hints([Hint::new("↑↓", "scroll"), Hint::new("esc", "close")])
}

impl Screen<()> for Desk {
    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        let sky = u16::try_from(SKY.len()).unwrap_or(0).min(area.height);
        for (y, line) in (area.y..area.y + sky).zip(SKY) {
            frame
                .buffer_mut()
                .set_stringn(area.x, y, line, usize::from(area.width), palette.muted);
        }
        let top = area.y + sky + 1;
        let body = Rect::new(area.x, top, area.width, area.bottom().saturating_sub(top));
        let columns = [
            Column::new("Job", 8, 16).pinned(),
            Column::new("Owner", 5, 0),
        ];
        frame.render_widget(palette.view(&mut self.list, &columns).header(false), body);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, ()>) {
        match key.code {
            pito_tui::crossterm::event::KeyCode::Char('d') => cx.open(jobs()),
            pito_tui::crossterm::event::KeyCode::Char('n') => cx.open(notes()),
            _ => {
                self.list.key(Key::from(key));
            }
        }
    }

    fn layer(&mut self, id: u64, event: Event, cx: &mut Cx<'_, ()>) {
        if let Event::Chosen { choice, .. } = event
            && id == JOBS.0
        {
            self.picked = Some(choice);
            cx.toast(Toast::new(format!(
                "Running {}",
                NAMES[choice % NAMES.len()]
            )));
            cx.close(id);
        }
    }

    fn hints(&self) -> Vec<Hint<'_>> {
        vec![Hint::new("d", "jobs"), Hint::new("n", "notes")]
    }
}

fn tui() -> Tui<()> {
    Tui::new(
        "drawer demo",
        env!("CARGO_PKG_VERSION"),
        Color::Rgb(0xc8, 0x8c, 0xff),
    )
    .words(Words::new().again("ctrl+c again quits"))
    .nav_keys(NavKeys::NONE)
    .modes(Modes::new().mouse(true))
    .screen("Desk", Desk::new())
}

fn point(word: &str) -> Option<(u16, u16)> {
    let (column, row) = word.split_once(',')?;
    Some((column.parse().ok()?, row.parse().ok()?))
}

fn mouse(tui: &mut Tui<()>, kind: MouseEventKind, (column, row): (u16, u16)) {
    tui.mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn shot(width: u16, height: u16, script: &[String]) -> Result<String, String> {
    let mut tui = tui();
    tui.start();
    tui.settle();
    tui.frame(width, height);
    let mut words = script.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "advance" => {
                let ms = words.next().and_then(|ms| ms.parse().ok());
                tui.advance(Duration::from_millis(
                    ms.ok_or("advance takes milliseconds")?,
                ));
            }
            "click" | "up" | "down" => {
                let at = words.next().and_then(|at| point(at));
                let at = at.ok_or("a mouse word takes a cell such as 100,20")?;
                let kind = match word.as_str() {
                    "click" => MouseEventKind::Down(MouseButton::Left),
                    "up" => MouseEventKind::ScrollUp,
                    _ => MouseEventKind::ScrollDown,
                };
                mouse(&mut tui, kind, at);
            }
            _ => {
                for key in dump::keys(word).map_err(|word| format!("can't read the key {word}"))? {
                    tui.key(key);
                }
            }
        }
        tui.frame(width, height);
    }
    Ok(dump::text(&tui.frame(width, height)))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--dump") {
        let Some((width, height)) = args.get(1).and_then(|size| dump::size(size)) else {
            eprintln!(
                "{NAME}: --dump takes a size such as 120x40, then keys, advance MS, click X,Y"
            );
            return ExitCode::from(2);
        };
        return match shot(width, height, &args[2..]) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{NAME}: {error}");
                ExitCode::from(2)
            }
        };
    }
    match tui().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{NAME}: {error}");
            ExitCode::FAILURE
        }
    }
}
