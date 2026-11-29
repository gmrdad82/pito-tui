use std::borrow::Cow;
use std::cmp::Ordering;
use std::env;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pito_tui::activity::State;
use pito_tui::capture::{self, Script, Walk};
use pito_tui::chart::{
    AreaChart, BarChart, Between, Group, LineChart, Series, Sparkline, Stat, Swatch, Tile, Track,
    Treemap,
};
use pito_tui::clock::{self, Units};
use pito_tui::command::Heard;
use pito_tui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use pito_tui::footer::{Edit, Hint, Input, InputBar, Key, Tone};
use pito_tui::header::Section;
use pito_tui::layer::Event;
use pito_tui::list::{Bar, Cell, Column, Count, Row};
use pito_tui::progress::{Ramp, meter};
use pito_tui::ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph},
};
use pito_tui::text::{shimmer, shimmer_line};
use pito_tui::{
    Activities, Activity, Band, Choice, Cx, FRAME, Field, Filter, Focus, Head, Job, Label, Log,
    Modal, Numbers, Palette, Phase, Pick, Row as Stack, Screen, Spot, Takeover, Toast, Tone as Ink,
    Tui, Turn, Words, dump, log, matches, message,
};

const NAME: &str = "demo";
const METERS: [(&str, f64); 4] = [("cpu", 0.12), ("ram", 0.41), ("disk", 0.73), ("gpu", 0.97)];
const VERSION: &str = env!("CARGO_PKG_VERSION");
const ACCENTS: [Color; 3] = [
    Color::Rgb(0x5b, 0x8c, 0xff),
    Color::Rgb(0xff, 0xcf, 0x5c),
    Color::Rgb(0xd1, 0x3c, 0x9c),
];
const LOAD: Duration = Duration::from_millis(900);
const SIZE: (u16, u16) = (120, 34);
const JOB: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(100);
const STAGES: [&str; 5] = ["fetch", "compile", "link", "test", "package"];
const LINES: usize = 20_000;
const PROGRESS: &str = "--progress-demo";
const STEP: Duration = Duration::from_millis(200);
const SWITCH: Duration = Duration::from_millis(1600);
const PAUSE: Duration = Duration::from_secs(10);
const ACCENT_NAMES: [&str; 3] = ["Blue", "Amber", "Pink"];
const TWO: Color = Color::Rgb(0x8c, 0xe6, 0xb4);
const STACK: &str = "--stack";
const MONO: &str = "--mono";
const GO: u64 = 1;
const SWITCHING: u64 = 2;
const ABOUT: u64 = 3;
const PLACES: [&str; 4] = ["Home", "What to do next", "Log", "Jobs"];
const LAYERS: [&str; 5] = [
    "Lock the demo",
    "Switch workspace",
    "Pause for ten seconds",
    "About this demo",
    "Forget every job",
];

const STEPS: [Step; 5] = [
    Step::new(
        "Replace this screen",
        "Home and Next are two Screen types; swap them for your own",
    ),
    Step::new(
        "Set your accent",
        "Tui::new takes one colour, or Palette sets every token",
    ),
    Step::new(
        "Add your first command",
        "a key in Screen::key, its work in Cx::detach",
    ),
    Step::new(
        "Load real data",
        "Screen::load returns the read; Screen::loaded gets its answer",
    ),
    Step::new(
        "Wire the headless flags",
        "--dump, --keys, --at, --bench, --capture and --compare, as main does here",
    ),
];

const COLUMNS: [Column; 2] = [
    Column::new("Step", 16, 26).pinned(),
    Column::new("How", 12, 0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Step {
    title: &'static str,
    how: &'static str,
}

impl Step {
    const fn new(title: &'static str, how: &'static str) -> Self {
        Step { title, how }
    }
}

enum Msg {
    Steps(Vec<Step>),
    Switched,
}

fn palette(accent: usize) -> Palette {
    Palette::new(ACCENTS[accent])
        .bar(Some(Bar::LINE))
        .count(Some(Count::new("–", " of ").group(",")))
}

#[derive(Default)]
struct Home {
    runs: Vec<(u64, Instant)>,
    made: u64,
    due: Option<Instant>,
    last: Option<Instant>,
    now: Option<Instant>,
    born: Option<Instant>,
    accent: usize,
    command: Option<u64>,
    stack: bool,
}

impl Home {
    fn accent(&mut self, accent: usize, cx: &mut Cx<'_, Msg>) {
        self.accent = accent;
        cx.palette(palette(accent));
    }
}

fn units() -> Units {
    Units::new("s", "m", "h", "d")
}

fn build(id: u64, started: Instant, now: Instant) -> Activity {
    let label = format!("build #{id}");
    let gone = now.saturating_duration_since(started);
    let fraction = (gone.as_secs_f64() / JOB.as_secs_f64()).min(1.0);
    let at = ((fraction * STAGES.len() as f64) as usize).min(STAGES.len());
    let detail = STAGES.iter().enumerate().map(|(index, stage)| {
        let sign = match index.cmp(&at) {
            Ordering::Less => "✓",
            Ordering::Equal => "›",
            Ordering::Greater => "·",
        };
        Line::from(format!("{sign} {stage}"))
    });
    let activity = Activity::new(id, label, started).detail(detail);
    if at == STAGES.len() {
        return activity
            .state(State::Done)
            .ended(started + JOB)
            .status("built");
    }
    let status = format!("{} · {} of {}", STAGES[at], at + 1, STAGES.len());
    activity.progress(fraction).estimate(at == 0).status(status)
}

impl Screen<Msg> for Home {
    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        let gone = self
            .now
            .zip(self.born)
            .map_or(Duration::ZERO, |(now, born)| {
                now.saturating_duration_since(born)
            });
        let ramp = Ramp::load();
        let mut lines = vec![
            Line::styled(NAME, palette.selected),
            Line::styled(format!("v{VERSION}"), palette.muted),
            Line::default(),
        ];
        for (name, fraction) in METERS {
            let mut line = meter(fraction, 24, &ramp, palette.muted);
            line.spans
                .insert(0, Span::styled(format!("{name:<5}"), palette.ink));
            lines.push(line);
        }
        lines.push(Line::default());
        lines.push(shimmer(
            "Building the thing for you…",
            gone,
            palette.ink,
            Color::White,
        ));
        lines.push(Line::default());
        let row = Line::from(vec![
            Span::styled("render  ", Style::new().fg(Color::Rgb(70, 80, 125))),
            Span::styled("intro.mov  ", Style::new().fg(Color::Rgb(110, 120, 170))),
            Span::styled("running  ", Style::new().fg(Color::Rgb(50, 140, 100))),
            Span::styled("3 of 8", Style::new().fg(Color::Rgb(170, 125, 45))),
        ]);
        lines.push(shimmer_line(row, 26, gone, Color::Rgb(255, 255, 255)));
        message(frame, area, lines);
    }

    fn moment(&mut self, now: Instant) {
        self.born.get_or_insert(now);
        self.now = Some(now);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, Msg>) {
        match key.code {
            KeyCode::Char('j') => {
                self.made += 1;
                let now = cx.now();
                self.runs.push((self.made, now));
                self.last = Some(now);
                self.due = Some(now + TICK);
                cx.activity(build(self.made, now, now));
            }
            KeyCode::Char('c') => {
                self.made += 1;
                self.last = Some(cx.now());
                let program = env::current_exe().unwrap_or_else(|_| NAME.into());
                let mut command = Command::new(program);
                command.arg(PROGRESS);
                cx.run(self.made, format!("check #{}", self.made), command);
                self.command = Some(self.made);
            }
            KeyCode::Char('x') => {
                if let Some(id) = self.command.take() {
                    cx.stop(id);
                }
            }
            KeyCode::Left | KeyCode::Right if cx.focus() == Focus::Slot => {
                let step = if key.code == KeyCode::Left { 2 } else { 1 };
                self.accent((self.accent + step) % ACCENTS.len(), cx);
            }
            KeyCode::Char('p') => {
                let pick = Pick::new("Accent", ["Blue", "Amber", "Pink"])
                    .selected(self.accent)
                    .hints([
                        Hint::new("↑↓", "move"),
                        Hint::new("enter", "choose"),
                        Hint::new("esc", "cancel"),
                    ]);
                cx.pick(pick);
            }
            _ => {}
        }
    }

    fn picked(&mut self, choice: Option<usize>, cx: &mut Cx<'_, Msg>) {
        if let Some(accent) = choice {
            self.accent(accent, cx);
        }
    }

    fn heard(&mut self, id: u64, heard: Heard, _cx: &mut Cx<'_, Msg>) {
        if matches!(heard, Heard::Exit(_)) && self.command == Some(id) {
            self.command = None;
        }
    }

    fn after_tabs(&self) -> Vec<(String, Style)> {
        if !self.stack {
            return Vec::new();
        }
        vec![(format!("‹ {} ›", ACCENT_NAMES[self.accent]), Style::new())]
    }

    fn deadline(&self) -> Option<Instant> {
        let label = self
            .last
            .zip(self.now)
            .map(|(last, now)| clock::next_age(last, now));
        let frame = self.now.map(|now| now + FRAME);
        [self.due, label, frame].into_iter().flatten().min()
    }

    fn tick(&mut self, cx: &mut Cx<'_, Msg>) {
        if self.runs.is_empty() {
            return;
        }
        let now = cx.now();
        for (id, started) in &self.runs {
            cx.activity(build(*id, *started, now));
        }
        self.runs
            .retain(|(_, started)| now.saturating_duration_since(*started) < JOB);
        self.due = (!self.runs.is_empty()).then(|| now + TICK);
    }

    fn busy(&self) -> usize {
        self.runs.len()
    }

    fn facts(&self) -> Vec<(String, Style)> {
        let (Some(last), Some(now)) = (self.last, self.now) else {
            return Vec::new();
        };
        let ago = clock::age(now.saturating_duration_since(last), &units());
        vec![(format!("last started {ago} ago"), Style::new())]
    }

    fn hints(&self) -> Vec<Hint<'_>> {
        let mut hints = vec![
            if self.stack {
                Hint::new("tab", "focus the header")
            } else {
                Hint::new("tab", "next screen")
            },
            Hint::new("j", "start a job").rank(1),
            Hint::new("c", "run a command").rank(2),
            Hint::new("p", "pick an accent").rank(3),
        ];
        if self.command.is_some() {
            hints.insert(1, Hint::new("x", "stop the command").rank(1));
        }
        hints
    }
}

struct App {
    paused: Arc<Mutex<Option<Instant>>>,
    workspace: u8,
    switching: bool,
}

fn go_to() -> Modal {
    let heading = |text: &str| {
        Choice::spans([(text.to_string(), Style::new().add_modifier(Modifier::BOLD))]).skip()
    };
    let mut choices = vec![heading("Screens")];
    choices.extend(PLACES.iter().map(|place| Choice::new(*place)));
    choices.push(heading("Layers"));
    choices.extend(LAYERS.iter().map(|layer| {
        let choice = Choice::new(*layer);
        if *layer == "Forget every job" {
            choice.confirm("enter again forgets every job")
        } else {
            choice
        }
    }));
    Modal::new(GO, "Go to")
        .field(Field::new("Find").placeholder("type to narrow the list"))
        .list(choices)
        .filter(0, 1)
        .status("enter goes · esc closes", Ink::Muted)
        .hints([
            Hint::new("↑↓", "move"),
            Hint::new("enter", "go"),
            Hint::new("esc", "close"),
        ])
}

impl App {
    fn act(&mut self, choice: usize, cx: &mut Cx<'_, Msg>) {
        cx.close(GO);
        let layers = PLACES.len() + 2;
        if (1..=PLACES.len()).contains(&choice) {
            cx.go(choice - 1);
            return;
        }
        match choice.checked_sub(layers) {
            Some(0) => {
                cx.gate(true);
                cx.title_spans([
                    ("demo", Style::new()),
                    (" · locked", Style::new().add_modifier(Modifier::DIM)),
                ]);
            }
            Some(1) => {
                self.switching = true;
                let next = if self.workspace == 1 { "two" } else { "one" };
                let takeover = Takeover::new(SWITCHING, format!("demo · workspace {next}"))
                    .label(format!("Switching to workspace {next}..."))
                    .cancel(&[Key::Esc]);
                cx.takeover(takeover);
                cx.detach(|| {
                    thread::sleep(SWITCH);
                    Msg::Switched
                });
            }
            Some(2) => {
                if let Ok(mut paused) = self.paused.lock() {
                    *paused = Some(cx.now() + PAUSE);
                }
                cx.toast(Toast::new("Paused for ten seconds").tone(Ink::Warn));
            }
            Some(3) => {
                let lines = [
                    Line::from("Every layer here is a pito-tui building block:"),
                    Line::from("this modal, the gate, the takeover, the toasts"),
                    Line::from("and the paused band."),
                ];
                let alert = Modal::alert(ABOUT, "About this demo", lines)
                    .hints([Hint::new("esc", "close"), Hint::new("enter", "close")]);
                cx.open(alert);
            }
            Some(4) => {
                cx.activities(Vec::new());
                cx.toast(Toast::new("Forgot every job").tone(Ink::Good));
            }
            _ => {}
        }
    }

    fn switched(&mut self, cx: &mut Cx<'_, Msg>) {
        self.switching = false;
        self.workspace = 3 - self.workspace;
        cx.end_takeover();
        cx.epoch();
        let (role, name) = if self.workspace == 2 {
            (Some(Cow::Borrowed("two")), "two")
        } else {
            (None, "one")
        };
        cx.role(role);
        let toast = Toast::new(format!("Now in workspace {name}"))
            .tone(Ink::Good)
            .at(Spot::BOTTOM_RIGHT);
        cx.toast(toast);
    }
}

impl Screen<Msg> for App {
    fn draw(&mut self, _frame: &mut Frame, _area: Rect, _palette: &Palette) {}

    fn claim(&mut self, key: KeyEvent, cx: &mut Cx<'_, Msg>) -> bool {
        if key.code != KeyCode::Char('k') || !key.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        cx.open(go_to());
        true
    }

    fn layer(&mut self, id: u64, event: Event, cx: &mut Cx<'_, Msg>) {
        match (id, event) {
            (GO, Event::Chosen { choice, .. }) => self.act(choice, cx),
            (SWITCHING, Event::Closed) => {
                self.switching = false;
                cx.toast(Toast::new("Stayed in this workspace").tone(Ink::Muted));
            }
            _ => {}
        }
    }

    fn event(&mut self, event: Msg, cx: &mut Cx<'_, Msg>) {
        if matches!(event, Msg::Switched) && self.switching {
            self.switched(cx);
        }
    }

    fn status_parts(&self, _room: u16) -> Vec<(String, Style)> {
        let name = if self.workspace == 1 { "one" } else { "two" };
        vec![(
            format!("workspace {name}"),
            Style::new().add_modifier(Modifier::DIM),
        )]
    }
}

#[derive(Default)]
struct Lock {
    input: Input,
}

impl Screen<Msg> for Lock {
    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        let place = Spot::THIRD.place(area, 40, 5);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(palette.rule);
        let inner = block.inner(place);
        frame.render_widget(block, place);
        let lines = vec![
            Line::styled("The demo is locked", palette.selected),
            Line::default(),
            Line::styled("type demo, then enter", palette.muted),
        ];
        let text = Paragraph::new(lines).alignment(Alignment::Center);
        frame.render_widget(text, inner);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, Msg>) {
        if let Edit::Submit(value) = self.input.key(key.into()) {
            self.input.clear();
            if value == "demo" {
                cx.gate(false);
                cx.title("demo");
                cx.toast(Toast::new("Welcome back").tone(Ink::Good));
            } else {
                cx.say("That isn't it.", Tone::Alert);
            }
        }
    }

    fn paste(&mut self, text: &str, _cx: &mut Cx<'_, Msg>) {
        self.input.paste(text);
    }

    fn typing(&self) -> bool {
        true
    }

    fn input(&self) -> Option<InputBar<'_>> {
        Some(InputBar::new("Unlock", &self.input).placeholder("demo"))
    }
}

struct Paused {
    until: Arc<Mutex<Option<Instant>>>,
    style: Style,
}

impl Paused {
    fn left(&self, now: Instant) -> Option<Duration> {
        let until = (*self.until.lock().ok()?)?;
        let left = until.saturating_duration_since(now);
        (!left.is_zero()).then_some(left)
    }
}

impl Band for Paused {
    fn height(&self, _room: u16, now: Instant) -> u16 {
        u16::from(self.left(now).is_some())
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette, now: Instant) {
        let Some(left) = self.left(now) else {
            return;
        };
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        let text = format!("Paused · read-only for {seconds} s");
        let style = palette.warn.patch(self.style);
        let line = Line::styled(text, style).alignment(Alignment::Center);
        frame.render_widget(Paragraph::new(line), area);
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        let left = self.left(now)?;
        let part = Duration::from_nanos(u64::from(left.subsec_nanos()));
        let next = if part.is_zero() {
            Duration::from_secs(1)
        } else {
            part
        };
        Some(now + next)
    }
}

struct Journal {
    log: Log,
}

impl Journal {
    fn new() -> Self {
        let verbs = ["fetched", "compiled", "linked", "tested", "packed"];
        let lines: Vec<Line<'static>> = (1..=LINES)
            .map(|number| {
                let stage = STAGES[number % STAGES.len()];
                let verb = verbs[number % verbs.len()];
                let text = format!("{number:05}  {stage:<8}  {verb} part {number} of {LINES}");
                if number % 1000 == 0 {
                    Line::styled(text, Style::new().add_modifier(Modifier::BOLD))
                } else {
                    Line::from(text)
                }
            })
            .collect();
        let mut log = Log::new("Find")
            .placeholder("type to find in the log")
            .hint("enter keeps it · esc clears it · n and N step through");
        log.set_lines(Arc::new(lines));
        Journal { log }
    }
}

impl Screen<Msg> for Journal {
    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        self.log.draw(frame, area, palette);
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, Msg>) {
        if let log::Turn::Copy(text) = self.log.key(key) {
            if cx.copy(text) {
                cx.say("Copied.", Tone::Good);
            } else {
                cx.say("Too long to copy; y copies the page.", Tone::Alert);
            }
        }
    }

    fn paste(&mut self, text: &str, _cx: &mut Cx<'_, Msg>) {
        self.log.paste(text);
    }

    fn typing(&self) -> bool {
        self.log.typing()
    }

    fn input(&self) -> Option<InputBar<'_>> {
        self.log.bar()
    }

    fn facts(&self) -> Vec<(String, Style)> {
        let line = format!("line {} of {}", self.log.top() + 1, self.log.len());
        let mut facts = vec![(line, Style::new())];
        if !self.log.query().is_empty() {
            let at = self.log.hit().map_or(0, |hit| hit + 1);
            facts.push((format!("{at} of {} found", self.log.hits()), Style::new()));
        }
        facts
    }

    fn hints(&self) -> Vec<Hint<'_>> {
        vec![
            Hint::new("↑↓", "scroll"),
            Hint::new("g/G", "ends").rank(2),
            Hint::new("/", "find").rank(1),
            Hint::new("n/N", "next").rank(3),
            Hint::new("y", "copy the page").rank(4),
        ]
    }
}

struct Next {
    steps: Option<Vec<Step>>,
    stopped: bool,
    filter: Filter,
    open: Option<usize>,
}

impl Next {
    fn new() -> Self {
        Next {
            steps: None,
            stopped: false,
            filter: Filter::new("Filter")
                .placeholder("type to filter the steps")
                .hint("enter keeps the filter · esc clears it"),
            open: None,
        }
    }

    fn opened(&self) -> Option<&Step> {
        self.steps.as_ref()?.get(self.open?)
    }

    fn sift(&mut self) {
        let steps = self.steps.as_deref().unwrap_or_default();
        self.filter.sift(
            steps,
            |step, query| matches(&format!("{} {}", step.title, step.how), query),
            |step| Row::new([Cell::new(step.title), Cell::new(step.how).faint()]),
        );
    }
}

impl Screen<Msg> for Next {
    fn phase(&self) -> Phase<'_> {
        match (&self.steps, self.stopped) {
            (Some(_), _) => Phase::Ready,
            (None, false) => Phase::Loading("Finding what to do next...".into()),
            (None, true) => Phase::Trouble(
                vec![
                    Line::from("Stopped waiting for the steps."),
                    Line::from("r reads them again."),
                ]
                .into(),
            ),
        }
    }

    fn load(&mut self) -> Option<Job<Msg>> {
        self.steps = None;
        self.stopped = false;
        self.open = None;
        Some(Box::new(|| {
            thread::sleep(LOAD);
            Msg::Steps(STEPS.to_vec())
        }))
    }

    fn loaded(&mut self, event: Msg, _cx: &mut Cx<'_, Msg>) {
        let Msg::Steps(steps) = event else {
            return;
        };
        self.steps = Some(steps);
        self.sift();
    }

    fn cancel(&mut self) {
        self.stopped = true;
    }

    fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, Msg>) {
        if let Some(step) = self.opened() {
            if key.code == KeyCode::Char('y') {
                let text = format!("{}: {}", step.title, step.how);
                if cx.copy(text) {
                    cx.say("Copied the step.", Tone::Good);
                }
            }
            return;
        }
        match self.filter.key(key) {
            Turn::Filtered => self.sift(),
            Turn::Open(index) => self.open = Some(index),
            Turn::Pass if key.code == KeyCode::Char('r') => cx.reload(),
            _ => {}
        }
    }

    fn back(&mut self, _cx: &mut Cx<'_, Msg>) {
        self.open = None;
    }

    fn crumb(&self) -> Option<String> {
        self.opened().map(|step| step.title.to_string())
    }

    fn selected(&self) -> usize {
        self.filter.list().selected().unwrap_or(0)
    }

    fn paste(&mut self, text: &str, _cx: &mut Cx<'_, Msg>) {
        if self.filter.paste(text) == Turn::Filtered {
            self.sift();
        }
    }

    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        if let Some(step) = self.opened() {
            let lines = vec![
                Line::styled(step.title, palette.selected),
                Line::default(),
                Line::styled(step.how, palette.ink),
            ];
            message(frame, area, lines);
            return;
        }
        let view = self
            .filter
            .view(&COLUMNS, palette)
            .header(true)
            .empty(Some("Nothing matches the filter."));
        frame.render_widget(view, area);
    }

    fn typing(&self) -> bool {
        self.open.is_none() && self.filter.typing()
    }

    fn input(&self) -> Option<InputBar<'_>> {
        self.open.is_none().then(|| self.filter.bar()).flatten()
    }

    fn hints(&self) -> Vec<Hint<'_>> {
        if self.steps.is_none() {
            return vec![Hint::new("r", "read again")];
        }
        if self.open.is_some() {
            return vec![Hint::new("esc", "back"), Hint::new("y", "copy").rank(1)];
        }
        let mut hints = vec![
            Hint::new("↑↓", "move"),
            Hint::new("enter", "open").rank(1),
            Hint::new("/", "filter").rank(2),
            Hint::new("r", "read again").rank(3),
        ];
        if self.filter.active() {
            hints.push(Hint::new("esc", "clear filter"));
        }
        hints
    }

    fn facts(&self) -> Vec<(String, Style)> {
        let Some(steps) = &self.steps else {
            return Vec::new();
        };
        let shown = self.filter.shown().len();
        let count = if self.filter.active() {
            format!("{shown} of {} steps", steps.len())
        } else {
            format!("{} steps", steps.len())
        };
        vec![(count, Style::new())]
    }
}

const MODELS: [(&str, f64, Color); 3] = [
    ("Opus", 61.0, Color::Rgb(0xd9, 0x77, 0x57)),
    ("Sonnet", 27.0, Color::Rgb(0x5b, 0x8c, 0xff)),
    ("Haiku", 12.0, Color::Rgb(0x4a, 0xc2, 0x9a)),
];
const EFFORTS: [&str; 3] = ["high", "medium", "low"];
const PROJECTS: [&str; 5] = ["engine", "site", "recorder", "editor", "board"];
const LANES: [&str; 6] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const SAVING: Color = Color::Rgb(0x8c, 0xe6, 0xb4);
const COST: Color = Color::Rgb(0xff, 0x6e, 0xc7);
const QUIET: Color = Color::Rgb(0x8a, 0x8f, 0xa8);

struct Charts {
    dates: Vec<&'static str>,
    spent: Vec<Option<f64>>,
    usual: Vec<Option<f64>>,
    reads: Vec<Option<f64>>,
    writes: Vec<Option<f64>>,
    load: Vec<Option<f64>>,
    projects: Vec<[Option<f64>; 2]>,
    lanes: Vec<[Option<f64>; 2]>,
    lines: Vec<[String; 2]>,
}

fn wave(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*seed >> 33) % 1000) as f64 / 1000.0
}

impl Charts {
    fn new() -> Self {
        let mut seed = 7;
        let dates = (1..=30)
            .map(|day| &*Box::leak(format!("Nov {day}").into_boxed_str()))
            .collect();
        let spent: Vec<Option<f64>> = (0..30)
            .map(|day| {
                let v = 6.0 + 4.0 * (f64::from(day) / 4.0).sin() + 5.0 * wave(&mut seed);
                (day != 12 && day != 13).then_some(v)
            })
            .collect();
        let usual = spent
            .iter()
            .enumerate()
            .map(|(day, v)| v.map(|v| v * (1.25 + 0.5 * ((day as f64) / 3.0).cos())))
            .collect();
        let reads = (0..48)
            .map(|i| Some(20.0 + 14.0 * (f64::from(i) / 6.0).sin().abs() + 8.0 * wave(&mut seed)))
            .collect();
        let writes = (0..48)
            .map(|i| Some(6.0 + 6.0 * (f64::from(i) / 9.0).cos().abs() + 4.0 * wave(&mut seed)))
            .collect();
        let load = (0..120)
            .map(|i| {
                (!(70..76).contains(&i))
                    .then(|| 30.0 + 50.0 * wave(&mut seed) * (f64::from(i) / 20.0).sin().abs())
            })
            .collect();
        let projects = PROJECTS
            .iter()
            .enumerate()
            .map(|(i, _)| {
                [
                    Some(40.0 / (i as f64 + 1.0) + 3.0),
                    Some(18.0 / (i as f64 + 1.5)),
                ]
            })
            .collect();
        let lanes = LANES
            .iter()
            .enumerate()
            .map(|(i, _)| {
                [
                    Some(4.0 + (i % 3) as f64 * 3.0),
                    (i != 4).then_some(2.0 + (i % 2) as f64 * 2.0),
                ]
            })
            .collect();
        let lines = MODELS
            .iter()
            .flat_map(|(name, share, _)| {
                EFFORTS.iter().enumerate().map(move |(e, effort)| {
                    let part = share * [0.6, 0.3, 0.1][e];
                    [format!("{name} · {effort}"), format!("${part:.2}")]
                })
            })
            .collect();
        Charts {
            dates,
            spent,
            usual,
            reads,
            writes,
            load,
            projects,
            lanes,
            lines,
        }
    }
}

fn key(word: &str) -> Swatch<'_> {
    Swatch::new(word).mark("■")
}

fn split_rows(area: Rect, heights: &[u16]) -> Vec<Rect> {
    let mut y = area.y;
    heights
        .iter()
        .map(|h| {
            let rect = Rect::new(
                area.x,
                y,
                area.width,
                (*h).min(area.bottom().saturating_sub(y)),
            );
            y += h;
            rect
        })
        .collect()
}

fn halves(area: Rect) -> (Rect, Rect) {
    let left = area.width / 2;
    (
        Rect {
            width: left.saturating_sub(1),
            ..area
        },
        Rect {
            x: area.x + left,
            width: area.width - left,
            ..area
        },
    )
}

impl Screen<Msg> for Charts {
    fn draw(&mut self, frame: &mut Frame, area: Rect, palette: &Palette) {
        let buf = frame.buffer_mut();
        let money: &dyn Fn(f64, &mut dyn std::fmt::Write) -> std::fmt::Result =
            &|v, out| write!(out, "${v:.0}");
        let cents: &dyn Fn(f64, &mut dyn std::fmt::Write) -> std::fmt::Result =
            &|v, out| write!(out, "${v:.2}");
        let wide = area.width >= 100;
        let stats = area.height >= 30;
        let spark = 3;
        let rest = area
            .height
            .saturating_sub(spark + if stats { 5 } else { 0 });
        let rows = if wide { 3 } else { (rest / 7).clamp(1, 5) };
        let each = rest / rows;
        let mut heights = Vec::new();
        if stats {
            heights.push(5);
        }
        heights.push(spark);
        heights.extend(std::iter::repeat_n(each, rows as usize));
        let last = heights.len() - 1;
        heights[last] += rest - each * rows;
        let mut at = split_rows(area, &heights).into_iter();
        if stats {
            let row = at.next().unwrap_or_default();
            let third = row.width / 3;
            let tiles = [
                Stat::new(
                    &["Saved this month", "Saved"],
                    &["$128.40", "$128"],
                    palette,
                )
                .foot(&["vs your usual model", "vs your usual"])
                .style(Style::new().fg(SAVING)),
                Stat::new(
                    &["Spent this month", "Spent"],
                    &["$214.07", "$214"],
                    palette,
                ),
                Stat::new(
                    &["Good first time", "First try", "1st try"],
                    &["82%"],
                    palette,
                ),
            ];
            for (k, tile) in tiles.iter().enumerate() {
                let x = row.x + third * k as u16;
                let width = if k == 2 {
                    row.width - third * 2
                } else {
                    third.saturating_sub(1)
                };
                tile.draw(buf, Rect { x, width, ..row });
            }
        }
        let line = at.next().unwrap_or_default();
        let (left, right) = halves(line);
        Sparkline::new(&self.load, palette)
            .title("Load")
            .paint(Ramp::load())
            .range(0.0, 100.0)
            .y_axis(true)
            .border(false)
            .draw(
                buf,
                Rect {
                    height: line.height.min(3),
                    ..left
                },
            );
        let knob = Rect { height: 1, ..right };
        buf.set_stringn(knob.x, knob.y, "Load limit", 12, palette.title);
        Track::new(16, Some(9), palette).draw(
            buf,
            Rect {
                x: knob.x + 12,
                width: knob.width.saturating_sub(12),
                ..knob
            },
        );
        Sparkline::new(&self.reads, palette).title("Reads").draw(
            buf,
            Rect {
                y: knob.y + 1,
                height: 1,
                ..right
            },
        );
        Sparkline::new(&self.writes, palette)
            .title("Writes")
            .paint(SAVING)
            .draw(
                buf,
                Rect {
                    y: knob.y + 2,
                    height: 1,
                    ..right
                },
            );
        let keys_days = [
            Swatch::new("spent").mark("━"),
            Swatch::new("usual").mark("┅").paint(QUIET),
            Swatch::new("saved").mark("⣿").paint(SAVING),
            Swatch::new("cost more").mark("⣿").paint(COST),
        ];
        let series = [
            Series::new(&self.spent).fill(true).end("spent"),
            Series::new(&self.usual)
                .paint(QUIET)
                .dashed(true)
                .end("usual"),
        ];
        let bands = [Between::new(0, 1).above(COST).below(SAVING)];
        let days = LineChart::new(&series, palette)
            .title("Spent against your usual model, per day")
            .legend(&keys_days)
            .border(true)
            .bands(&bands)
            .grid(true)
            .x_labels(&self.dates)
            .format(money)
            .empty("Nothing in this period");
        let stacked = [
            Series::new(&self.reads).paint(Ramp::accent(palette)),
            Series::new(&self.writes).paint(Ramp::new(&[Color::Rgb(0x2f, 0x6b, 0x55), SAVING])),
        ];
        let keys_area = [key("reads"), key("writes").paint(SAVING)];
        let area_chart = AreaChart::new(&stacked, palette)
            .title("Reads and writes, per hour")
            .legend(&keys_area)
            .border(true);
        let pairs: Vec<Group> = PROJECTS
            .iter()
            .zip(&self.projects)
            .map(|(name, v)| Group::new(name, v))
            .collect();
        let keys_projects = [
            key("spent").paint(Ramp::accent(palette)),
            key("saved").paint(SAVING),
        ];
        let projects = BarChart::new(&pairs, palette)
            .title("Per project")
            .keys(&keys_projects)
            .horizontal(true)
            .values(true)
            .words(true)
            .format(cents)
            .border(true);
        let lanes: Vec<Group> = LANES
            .iter()
            .zip(&self.lanes)
            .map(|(name, v)| Group::new(name, v))
            .collect();
        let keys_lanes = [key("good").paint(palette.good), key("landed")];
        let first = BarChart::new(&lanes, palette)
            .title("Good first time, per day")
            .keys(&keys_lanes)
            .stacked(true)
            .values(true)
            .border(true);
        let labels: Vec<[&str; 2]> = self
            .lines
            .iter()
            .map(|[a, b]| [a.as_str(), b.as_str()])
            .collect();
        let parts: Vec<Vec<Tile>> = MODELS
            .iter()
            .enumerate()
            .map(|(m, (_, share, colour))| {
                EFFORTS
                    .iter()
                    .enumerate()
                    .map(|(e, _)| {
                        let shade =
                            pito_tui::progress::Ramp::new(&[*colour, Color::Rgb(0x20, 0x20, 0x28)])
                                .at(e as f64 * 0.28);
                        Tile::new(&labels[m * 3 + e], share * [0.6, 0.3, 0.1][e], shade)
                    })
                    .collect()
            })
            .collect();
        let tiles: Vec<Tile> = MODELS
            .iter()
            .zip(&parts)
            .map(|((_, share, colour), parts)| Tile::new(&[], *share, *colour).parts(parts))
            .collect();
        let keys_models = [
            key("Opus").paint(MODELS[0].2),
            key("Sonnet").paint(MODELS[1].2),
            key("Haiku").paint(MODELS[2].2),
        ];
        let models = Treemap::new(&tiles, palette)
            .title("Per model")
            .legend(&keys_models)
            .border(true);
        let mut next = || at.next().unwrap_or_default();
        if wide {
            days.draw(buf, next());
            let (a, b) = halves(next());
            area_chart.draw(buf, a);
            first.draw(buf, b);
            let (a, b) = halves(next());
            projects.draw(buf, a);
            models.draw(buf, b);
        } else {
            days.draw(buf, next());
            if rows > 1 {
                first.draw(buf, next());
            }
            if rows > 2 {
                projects.draw(buf, next());
            }
            if rows > 3 {
                models.draw(buf, next());
            }
            if rows > 4 {
                area_chart.draw(buf, next());
            }
        }
    }
}

fn words() -> Words {
    Words::new()
        .help("? help")
        .again("ctrl+c again to quit")
        .busy(|running| format!("{running} still running. Quit anyway?"))
        .yes("Yes")
        .no("No")
        .choose("y/n choose · enter accept · esc cancel")
        .too_small("Make the window at least 36 × 12")
        .waiting("esc stops waiting")
}

fn elapsed(took: Duration) -> String {
    clock::span(took, &units())
}

fn jobs() -> Activities {
    Activities::new(Section::new("Jobs"))
        .keys(&[Key::Char('o')])
        .hints([
            Hint::new("↑↓", "move"),
            Hint::new("enter", "open").rank(1),
            Hint::new("esc", "back"),
        ])
        .detail_hints([
            Hint::new("↑↓", "scroll"),
            Hint::new("/", "find").rank(1),
            Hint::new("y", "copy").rank(2),
            Hint::new("esc", "back"),
        ])
        .log(
            Log::new("Find")
                .placeholder("type to find in the steps")
                .hint("enter keeps it · esc clears it"),
        )
        .empty("No jobs yet. j on Home starts one.")
        .more(|hidden| format!("+{hidden} more · o shows them all"))
        .elapsed(elapsed)
        .facts(|jobs| {
            let running = jobs.iter().filter(|job| !job.state.finished()).count();
            let mut facts = vec![(format!("{} started", jobs.len()), Style::new())];
            if running > 0 {
                facts.push((format!("{running} running"), Style::new()));
            }
            facts
        })
}

fn tui() -> Tui<Msg> {
    assemble(false)
}

fn stacked() -> Tui<Msg> {
    assemble(true)
}

fn accelerated(first: &'static str, rest: &'static str) -> Label {
    let key = Style::new().add_modifier(Modifier::UNDERLINED);
    Label::spans([(first, key), (rest, Style::new())])
}

fn assemble(stack: bool) -> Tui<Msg> {
    let mut accent = 0;
    let paused = Arc::new(Mutex::new(None));
    let home = Home {
        stack,
        ..Home::default()
    };
    let tui = Tui::new(NAME, VERSION, ACCENTS[accent])
        .palette(palette(accent))
        .words(words())
        .hints([
            Hint::new("o", "jobs").rank(3),
            Hint::new("ctrl+k", "go to").rank(2),
            Hint::new("a", "accent").rank(5),
            Hint::new("?", "help").rank(4),
            Hint::new("ctrl+c", "twice quit").pinned(),
        ])
        .footer_look(|footer, _| footer.separator(" · "))
        .hourglass_timing(Duration::from_millis(150), Duration::from_millis(500))
        .min_size(36, 12)
        .version_fit(true)
        .role("two", Style::new().fg(TWO).add_modifier(Modifier::BOLD))
        .on_key(move |key, cx| {
            if key.code != KeyCode::Char('a') {
                return false;
            }
            accent = (accent + 1) % ACCENTS.len();
            cx.palette(palette(accent));
            true
        });
    let tui = if stack {
        let head = Head::new([
            Stack::Title,
            Stack::Groups,
            Stack::Caption,
            Stack::Sections,
            Stack::Facts,
            Stack::Crumbs,
        ])
        .numbers(Numbers::InGroup)
        .lone(true);
        tui.head(head)
            .focus_keys(&[Key::Tab], &[Key::BackTab])
            .group(accelerated("W", "ork"))
            .group_keys(&[Key::Char('w')])
            .screen(Section::new("Home"), home)
            .screen(Section::new("What to do next").short("Next"), Next::new())
            .group(accelerated("T", "ools"))
            .group_keys(&[Key::Char('t')])
            .screen(Section::new("Log"), Journal::new())
            .screen(Section::new("Charts"), Charts::new())
    } else {
        tui.screen(Section::new("Home"), home)
            .screen(Section::new("What to do next").short("Next"), Next::new())
            .screen(Section::new("Log"), Journal::new())
            .screen(Section::new("Charts"), Charts::new())
    };
    let band = Paused {
        until: Arc::clone(&paused),
        style: Style::new().add_modifier(Modifier::BOLD),
    };
    tui.activities(jobs())
        .top_band(band)
        .app(App {
            paused,
            workspace: 1,
            switching: false,
        })
        .gate(Lock::default(), false)
}

fn walk() -> Walk {
    let script = |name: &str, keys: &str| Script::new(name, dump::keys(keys).unwrap_or_default());
    Walk::new()
        .script(script("filter", "tab / load"))
        .script(script("drill-in", "tab enter"))
        .script(script("copied", "tab enter y"))
        .script(script("quit guard", "ctrl+c"))
        .script(script("jobs", "j j").at(Duration::from_millis(2500)))
        .script(script("job detail", "j o enter").at(Duration::from_millis(2500)))
        .script(script("picker", "p down"))
        .script(script("command", "c"))
        .script(script("log find", "3 / 1999 enter n"))
        .script(script("go to", "ctrl+k"))
        .script(script("go to narrowed", "ctrl+k f o r g"))
        .script(script("go to confirm", "ctrl+k f o r g enter"))
        .script(script("about", "ctrl+k a b o u t enter"))
        .script(script("locked", "ctrl+k l o c k enter"))
        .script(script("switching", "ctrl+k s w i t c h enter").loading())
        .script(script("paused", "ctrl+k p a u s e enter"))
        .script(
            script("hourglass", "tab")
                .loading()
                .at(Duration::from_millis(500)),
        )
}

fn progress() -> ExitCode {
    let stages = ["resolve", "fetch", "build", "check"];
    let steps = 4;
    let total = (stages.len() * steps) as f64;
    let at = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |gone| gone.as_millis())
    };
    let say = |stage: &str, state: &str, fraction: Option<f64>, message: Option<String>| {
        let fraction = fraction.map_or("null".to_string(), |fraction| format!("{fraction:.3}"));
        let message = message.map_or("null".to_string(), |message| format!("\"{message}\""));
        let at = at();
        println!(
            "{{\"v\":1,\"op\":\"check\",\"app\":\"{NAME}\",\"ref\":null,\"stage\":\"{stage}\",\"state\":\"{state}\",\"fraction\":{fraction},\"msg\":{message},\"at\":{at}}}"
        );
    };
    for (index, stage) in stages.iter().enumerate() {
        say(stage, "start", None, Some(format!("{stage} starting")));
        let mut done = 0.0;
        for step in 1..=steps {
            thread::sleep(STEP);
            done = (index * steps + step) as f64 / total;
            say(
                stage,
                "progress",
                Some(done),
                Some(format!("{stage} {step} of {steps}")),
            );
        }
        say(stage, "done", Some(done), None);
    }
    let at = at();
    println!(
        "{{\"v\":1,\"op\":\"check\",\"app\":\"{NAME}\",\"ref\":null,\"state\":\"end\",\"ok\":true,\"msg\":\"every check passed\",\"at\":{at}}}"
    );
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == PROGRESS) {
        return progress();
    }
    let value = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|at| args.get(at + 1))
            .map(String::as_str)
    };
    let on = |name: &str| args.iter().any(|arg| arg == name);
    let (stack, mono) = (on(STACK), on(MONO));
    let tui = move || {
        let tui = if stack { stacked() } else { tui() };
        tui.monochrome(mono)
    };
    let size = match value("--dump").map(dump::size) {
        Some(None) => {
            eprintln!("{NAME}: --dump takes a size such as 120x34");
            return ExitCode::from(2);
        }
        Some(Some(size)) => Some(size),
        None => None,
    };
    if let Some(dir) = value("--capture") {
        return match capture::capture(Path::new(dir), &walk(), tui) {
            Ok(frames) => {
                println!("{NAME}: {frames} frames captured in {dir}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{NAME}: {dir}: {error}");
                ExitCode::from(2)
            }
        };
    }
    if let Some(dir) = value("--compare") {
        return match capture::compare(Path::new(dir), &walk(), tui) {
            Ok(differences) if differences.is_empty() => {
                println!("{NAME}: every frame matches {dir}");
                ExitCode::SUCCESS
            }
            Ok(differences) => {
                for difference in &differences {
                    println!("{difference}");
                }
                eprintln!("{NAME}: {} differences from {dir}", differences.len());
                ExitCode::FAILURE
            }
            Err(error) => {
                eprintln!("{NAME}: {dir}: {error}");
                ExitCode::from(2)
            }
        };
    }
    if let Some(frames) = value("--bench") {
        let Ok(frames) = frames.parse::<usize>() else {
            eprintln!("{NAME}: --bench takes a number of frames");
            return ExitCode::from(2);
        };
        let (width, height) = size.unwrap_or(SIZE);
        for bench in tui().bench(width, height, frames) {
            println!(
                "{NAME} --bench: {frames} frames of the {} screen at {width}x{height}: average {:.3} ms, worst {:.3} ms",
                bench.screen,
                bench.average.as_secs_f64() * 1000.0,
                bench.worst.as_secs_f64() * 1000.0,
            );
        }
        return ExitCode::SUCCESS;
    }
    if let Some((width, height)) = size {
        let keys = match dump::keys(value("--keys").unwrap_or_default()) {
            Ok(keys) => keys,
            Err(word) => {
                eprintln!("{NAME}: --keys can't read {word}");
                return ExitCode::from(2);
            }
        };
        let mut tui = tui();
        let mut buffer = tui.shot(width, height, &keys, !on("--loading"));
        if let Some(at) = value("--at") {
            let Ok(at) = at.parse::<u64>() else {
                eprintln!("{NAME}: --at takes milliseconds");
                return ExitCode::from(2);
            };
            tui.advance(Duration::from_millis(at));
            buffer = tui.frame(width, height);
        }
        if on("--ansi") {
            print!("{}", dump::ansi(&buffer));
        } else {
            println!("{}", dump::text(&buffer));
        }
        return ExitCode::SUCCESS;
    }
    match tui().run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{NAME}: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTHS: [u16; 3] = [36, 50, 80];
    const FEET: [&str; 2] = ["vs your usual model", "vs your usual"];

    fn charts(width: u16) -> Vec<String> {
        let keys = dump::keys("4").unwrap_or_default();
        let buffer = tui().shot(width, 60, &keys, true);
        dump::text(&buffer).lines().map(str::to_string).collect()
    }

    fn pane<'a>(lines: &'a [String], title: &str) -> &'a [String] {
        let from = lines.iter().position(|l| l.contains(title)).unwrap();
        let rows = lines[from..].iter().position(|l| l.contains('╰')).unwrap();
        &lines[from..=from + rows]
    }

    #[test]
    fn no_tile_subtitle_is_a_fragment() {
        for width in WIDTHS {
            let lines = charts(width);
            let tiles = pane(&lines, "╭ Saved");
            let end = tiles[0].chars().position(|c| c == '╮').unwrap();
            let words: Vec<String> = tiles[1..]
                .iter()
                .map(|l| l.chars().take(end + 1).collect::<String>())
                .map(|l| l.trim_matches([' ', '│', '╰', '╯', '─']).to_string())
                .filter(|l| !l.is_empty() && !l.starts_with('$'))
                .collect();
            for word in &words {
                assert!(FEET.contains(&word.as_str()), "{width}: {word:?}");
            }
            assert_eq!(words.len(), usize::from(width >= 80), "{width}: {words:?}");
        }
    }

    #[test]
    fn narrow_charts_keep_their_legends_and_the_load_knob() {
        for width in WIDTHS {
            let lines = charts(width);
            let body = lines.join("\n");
            for word in ["■ good", "■ landed", "■ reads", "■ writes"] {
                assert!(body.contains(word), "{width} {word}\n{body}");
            }
            let knob = lines.iter().find(|l| l.contains("Load limit")).unwrap();
            assert!(knob.contains("━●─"), "{width}: {knob}");
        }
    }

    #[test]
    fn date_ticks_never_touch() {
        for width in WIDTHS {
            let lines = charts(width);
            let chart = pane(&lines, "╭ Spent against");
            let foot = chart[chart.len() - 2].trim_matches([' ', '│']);
            let ticks: Vec<&str> = foot.split("  ").map(str::trim).collect();
            let ticks: Vec<&str> = ticks.into_iter().filter(|t| !t.is_empty()).collect();
            assert!(ticks.len() >= 2, "{width}: {foot}");
            for tick in ticks {
                let day = tick.strip_prefix("Nov ").unwrap_or_default();
                assert!(day.parse::<u8>().is_ok(), "{width}: {tick:?} in {foot}");
            }
        }
    }

    #[test]
    fn treemap_labels_prefer_the_short_form() {
        for width in WIDTHS {
            let lines = charts(width);
            let map = pane(&lines, "╭ Per model");
            let body = map[1..map.len() - 1].join("\n");
            for name in ["Opus", "Sonnet"] {
                assert!(body.contains(name), "{width}\n{body}");
            }
            for cut in ["Opus…", "Opu…", "Sonnet…", "Haiku…", "·…", "$…", " …"] {
                assert!(!body.contains(cut), "{width} {cut}\n{body}");
            }
            for word in body.split_whitespace().filter(|w| w.starts_with('$')) {
                assert!(!word.contains('…'), "{width}: {word}");
            }
        }
    }
}
