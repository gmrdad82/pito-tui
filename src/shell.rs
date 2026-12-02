use std::any::Any;
use std::borrow::Cow;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::footer::{
    Answer, Footer, Guard, Help, Hint, Key, Mode, QuitGuard, Tone as Said, WINDOW, Wording,
};
use crate::header::{Action, Group, Header, Nav, NavKeys, Section, Step as Move};
use crate::keys::{self, Chord, Keymap, Map, Now, Panel, Sheet, When};
use crate::list::Step;
use crossterm::event::{Event, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};

use crate::activity::{Activities, Activity, Board, Change, State};
use crate::command::{self, Exit, Heard, Report, Run};
use crate::copy;
use crate::head::{Focus, Head, Numbers, Row};
use crate::label::{Label, Span};
use crate::layer::{Event as Layered, Outcome, Toast};
use crate::layout::Layout;
use crate::model::{Item, Model};
use crate::pace::{Pace, wait_until};
use crate::palette::Palette;
use crate::screen::{Band, Cx, Job, Outbox, Phase, Screen};
use crate::select::{self, Clip, Fed, Selection, System};
use crate::signal;
use crate::term::{Modes, Term, restore};
use crate::wake::{Wake, Waker, listen};
use crate::words::Words;

const SETTLE: usize = 64;
const QUIT: &[Key] = &[Key::Ctrl('c')];
const STOP: &[Key] = &[Key::Esc];

pub type HeaderLook = for<'a> fn(Header<'a>) -> Header<'a>;
pub type FooterLook = for<'a> fn(Footer<'a>, u16) -> Footer<'a>;

type KeyHook<E> = Box<dyn FnMut(KeyEvent, &mut Cx<'_, E>) -> bool>;
type DrawHook = Box<dyn FnMut(Duration)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Stay,
    Quit,
}

pub(crate) enum Role {
    Tab,
    Overlay(Nav, &'static [Key]),
    Gate,
    App,
}

pub(crate) struct Slot<E> {
    pub(crate) screen: Box<dyn Screen<E>>,
    pub(crate) role: Role,
    pub(crate) started: bool,
    pub(crate) stale: bool,
    pub(crate) generation: u64,
    pub(crate) reading: Option<u64>,
    pub(crate) since: Option<Instant>,
    pub(crate) glass: Option<Instant>,
    pub(crate) label: String,
    pub(crate) ticked: Option<Instant>,
}

impl<E> Slot<E> {
    fn new(screen: Box<dyn Screen<E>>, role: Role) -> Self {
        Slot {
            screen,
            role,
            started: false,
            stale: true,
            generation: 0,
            reading: None,
            since: None,
            glass: None,
            label: String::new(),
            ticked: None,
        }
    }
}

enum Digit {
    Nav,
    Pass,
    Done(Flow),
}

pub struct Tui<E> {
    pub(crate) name: Cow<'static, str>,
    pub(crate) version: Cow<'static, str>,
    pub(crate) title: Vec<Span>,
    pub(crate) palette: Palette,
    pub(crate) drawn: Palette,
    mono: bool,
    roles: Vec<(Cow<'static, str>, Style)>,
    role: Option<Cow<'static, str>>,
    pub(crate) words: Words,
    pub(crate) hints: Vec<Hint<'static>>,
    pub(crate) min: (u16, u16),
    pub(crate) model: Model,
    pub(crate) head: Option<Head>,
    pub(crate) layout: Layout,
    pub(crate) focus: Focus,
    focus_keys: (&'static [Key], &'static [Key]),
    pub(crate) screens: Vec<Slot<E>>,
    pub(crate) open: Option<usize>,
    moved: Option<Option<usize>>,
    pub(crate) board: Option<usize>,
    pub(crate) band: Option<Box<dyn Band>>,
    pub(crate) top_band: Option<Box<dyn Band>>,
    pub(crate) gated: bool,
    pressed: Option<KeyEvent>,
    through: &'static [Key],
    running: Arc<AtomicUsize>,
    commands: Vec<command::Handle>,
    pub(crate) help: Option<Help>,
    pub(crate) keymap: Option<&'static dyn Map>,
    pub(crate) panel: Panel<'static>,
    pub(crate) keys_mode: keys::Mode,
    pub(crate) keys_when: Vec<When>,
    pub(crate) quit: QuitGuard,
    mode: Mode,
    window: Duration,
    triggers: &'static [Key],
    stop: &'static [Key],
    sticky: bool,
    pub(crate) quit_tone: Said,
    pub(crate) quit_hints: bool,
    eager: bool,
    pub(crate) keep_facts: bool,
    pub(crate) groups_always: bool,
    pub(crate) lit_again: bool,
    pub(crate) out: Outbox<E>,
    pub(crate) inbox: Receiver<Wake<E>>,
    pub(crate) moment: Instant,
    pace: Pace,
    modes: Modes,
    pub(crate) header_look: Option<HeaderLook>,
    pub(crate) footer_look: Option<FooterLook>,
    on_key: Option<KeyHook<E>>,
    after: Option<DrawHook>,
    pub(crate) content: Rect,
    pub(crate) top: Rect,
    pub(crate) head_span: Rect,
    pub(crate) said: Option<(Rect, usize)>,
    pub(crate) foot: Rect,
    pub(crate) rows: Vec<(Row, Rect)>,
    pub(crate) right_parts: Vec<(String, Style)>,
    pub(crate) left_parts: Vec<(String, Style)>,
    pub(crate) fact_parts: Vec<(String, Style)>,
    pub(crate) title_line: String,
    pub(crate) hint_buf: Vec<Hint<'static>>,
    pub(crate) toasts: Vec<(Instant, Toast)>,
    pub(crate) taken: Option<Instant>,
    pub(crate) delay: Duration,
    pub(crate) least: Duration,
    pub(crate) version_fit: bool,
    select: bool,
    pub(crate) selection: Selection,
    clip: Box<dyn Clip>,
    pub(crate) clipped: Option<String>,
}

impl<E: Send + 'static> Tui<E> {
    pub fn new(
        name: impl Into<Cow<'static, str>>,
        version: impl Into<Cow<'static, str>>,
        accent: Color,
    ) -> Self {
        let (sender, inbox) = mpsc::channel();
        let words = Words::new();
        let name = name.into();
        let palette = Palette::new(accent);
        let mut tui = Tui {
            title: vec![(name.clone(), Style::new())],
            name,
            version: version.into(),
            palette,
            drawn: palette,
            mono: false,
            roles: Vec::new(),
            role: None,
            quit: QuitGuard::new(Wording::new(words.again.clone())),
            words,
            hints: Vec::new(),
            min: (40, 12),
            model: Model::new(),
            head: None,
            layout: Layout::new(),
            focus: Focus::Content,
            focus_keys: (&[], &[]),
            screens: Vec::new(),
            open: None,
            board: None,
            band: None,
            top_band: None,
            gated: false,
            pressed: None,
            through: &[],
            running: Arc::new(AtomicUsize::new(0)),
            commands: Vec::new(),
            help: Some(Help::new(true)),
            keymap: None,
            panel: Panel::new(),
            keys_mode: keys::Mode(""),
            keys_when: Vec::new(),
            mode: Mode::Ask,
            window: WINDOW,
            triggers: QUIT,
            stop: STOP,
            sticky: false,
            quit_tone: Said::Accent,
            quit_hints: true,
            eager: false,
            keep_facts: false,
            groups_always: false,
            lit_again: true,
            moved: None,
            out: Outbox::new(sender),
            inbox,
            moment: Instant::now(),
            pace: Pace::default(),
            modes: Modes::new(),
            header_look: None,
            footer_look: None,
            on_key: None,
            after: None,
            content: Rect::default(),
            top: Rect::default(),
            head_span: Rect::default(),
            said: None,
            foot: Rect::default(),
            rows: Vec::new(),
            right_parts: Vec::new(),
            left_parts: Vec::new(),
            fact_parts: Vec::new(),
            title_line: String::new(),
            hint_buf: Vec::new(),
            toasts: Vec::new(),
            taken: None,
            delay: Duration::ZERO,
            least: Duration::ZERO,
            version_fit: false,
            select: true,
            selection: Selection::new(),
            clip: Box::new(System::new()),
            clipped: None,
        };
        tui.rearm();
        tui
    }

    pub fn palette(mut self, palette: Palette) -> Self {
        self.set_palette(palette);
        self
    }

    pub fn words(mut self, words: Words) -> Self {
        self.set_words(words);
        self
    }

    pub fn hints(mut self, hints: impl IntoIterator<Item = Hint<'static>>) -> Self {
        self.hints = hints.into_iter().collect();
        self
    }

    pub fn min_size(mut self, width: u16, height: u16) -> Self {
        self.min = (width, height);
        self
    }

    pub fn title(mut self, text: impl Into<Cow<'static, str>>) -> Self {
        self.title = vec![(text.into(), Style::new())];
        self
    }

    pub fn title_spans<T: Into<Cow<'static, str>>>(
        mut self,
        spans: impl IntoIterator<Item = (T, Style)>,
    ) -> Self {
        self.title = spans
            .into_iter()
            .map(|(text, style)| (text.into(), style))
            .collect();
        self
    }

    pub fn layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    pub fn head(mut self, head: Head) -> Self {
        self.head = Some(head);
        self
    }

    pub fn role(mut self, name: impl Into<Cow<'static, str>>, style: Style) -> Self {
        let name = name.into();
        self.roles.retain(|(kept, _)| *kept != name);
        self.roles.push((name, style));
        self.repaint();
        self
    }

    pub fn monochrome(mut self, mono: bool) -> Self {
        self.mono = mono;
        self.repaint();
        self
    }

    pub fn group(mut self, label: impl Into<Label>) -> Self {
        self.model.add_group(label.into());
        self
    }

    pub fn group_keys(mut self, keys: &'static [Key]) -> Self {
        self.model.group_keys(keys);
        self
    }

    pub fn screen(mut self, label: impl Into<Label>, screen: impl Screen<E>) -> Self {
        let index = self.model.tabs.len();
        self.screens
            .insert(index, Slot::new(Box::new(screen), Role::Tab));
        if let Some(board) = self.board.as_mut() {
            *board += 1;
        }
        self.model.add_tab(label.into(), index);
        self
    }

    pub fn show(mut self, shown: impl Fn(Item) -> bool) -> Self {
        self.model.show(&shown);
        self
    }

    pub fn overlay(
        mut self,
        section: Section,
        keys: &'static [Key],
        screen: impl Screen<E>,
    ) -> Self {
        let role = Role::Overlay(lone(section), keys);
        let at = self.board.unwrap_or(self.screens.len());
        self.screens.insert(at, Slot::new(Box::new(screen), role));
        if let Some(board) = self.board.as_mut()
            && *board >= at
        {
            *board += 1;
        }
        self
    }

    pub fn app(mut self, screen: impl Screen<E>) -> Self {
        self.screens.retain(|slot| !matches!(slot.role, Role::App));
        self.reboard();
        self.screens.push(Slot::new(Box::new(screen), Role::App));
        self
    }

    pub fn gate(mut self, screen: impl Screen<E>, shut: bool) -> Self {
        self.screens.retain(|slot| !matches!(slot.role, Role::Gate));
        self.reboard();
        self.screens.push(Slot::new(Box::new(screen), Role::Gate));
        self.gated = shut;
        self
    }

    fn reboard(&mut self) {
        let board = self.screens.iter().position(|slot| {
            let any: &dyn Any = slot.screen.as_ref();
            any.is::<Board>()
        });
        if self.board.is_some() {
            self.board = board;
        }
    }

    pub fn activities(mut self, words: Activities) -> Self {
        let role = Role::Overlay(lone(words.section.clone()), words.keys);
        match self.board {
            Some(index) => {
                if let Some(board) = self.board_mut() {
                    board.words = words;
                }
                self.screens[index].role = role;
            }
            None => {
                self.board = Some(self.screens.len());
                let board = Board::new(words, self.moment);
                self.screens.push(Slot::new(Box::new(board), role));
            }
        }
        self
    }

    pub fn band(mut self, band: impl Band + 'static) -> Self {
        self.band = Some(Box::new(band));
        self
    }

    pub fn top_band(mut self, band: impl Band + 'static) -> Self {
        self.top_band = Some(Box::new(band));
        self
    }

    pub(crate) fn board(&self) -> Option<&Board> {
        let slot = self.screens.get(self.board?)?;
        let any: &dyn Any = slot.screen.as_ref();
        any.downcast_ref::<Board>()
    }

    fn board_mut(&mut self) -> Option<&mut Board> {
        let slot = self.screens.get_mut(self.board?)?;
        let any: &mut dyn Any = slot.screen.as_mut();
        any.downcast_mut::<Board>()
    }

    pub fn nav_keys(mut self, keys: NavKeys) -> Self {
        self.model.set_keys(keys);
        self
    }

    pub fn focus_keys(mut self, next: &'static [Key], previous: &'static [Key]) -> Self {
        self.focus_keys = (next, previous);
        self
    }

    pub fn help(mut self, help: Option<Help>) -> Self {
        self.help = help;
        self
    }

    pub fn keymap<A: 'static>(mut self, keymap: &'static Keymap<A>) -> Self {
        self.keymap = Some(keymap);
        self
    }

    pub fn keys_now(mut self, now: Now<'_>) -> Self {
        self.set_keys_now(now);
        self
    }

    pub fn set_keys_now(&mut self, now: Now<'_>) {
        self.keys_mode = now.mode;
        self.keys_when.clear();
        self.keys_when.extend_from_slice(now.when);
    }

    pub fn still_sheet(mut self, still: bool) -> Self {
        self.panel.set_still(still);
        self
    }

    pub fn sheet(&self) -> &Sheet {
        self.panel.sheet()
    }

    pub fn quit(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self.rearm();
        self
    }

    pub fn quit_window(mut self, window: Duration) -> Self {
        self.window = window;
        self.rearm();
        self
    }

    pub fn quit_keys(mut self, keys: &'static [Key]) -> Self {
        self.triggers = keys;
        self.rearm();
        self
    }

    pub fn quit_sticky(mut self, sticky: bool) -> Self {
        self.sticky = sticky;
        self
    }

    pub fn quit_tone(mut self, tone: Said) -> Self {
        self.quit_tone = tone;
        self
    }

    pub fn quit_hints(mut self, shown: bool) -> Self {
        self.quit_hints = shown;
        self
    }

    pub fn stop_keys(mut self, keys: &'static [Key]) -> Self {
        self.stop = keys;
        self
    }

    pub fn through_keys(mut self, keys: &'static [Key]) -> Self {
        self.through = keys;
        self
    }

    pub fn eager(mut self, eager: bool) -> Self {
        self.eager = eager;
        self
    }

    pub fn keep_facts(mut self, keep: bool) -> Self {
        self.keep_facts = keep;
        self
    }

    pub fn groups_always(mut self, always: bool) -> Self {
        self.groups_always = always;
        self
    }

    pub fn lit_again(mut self, lit: bool) -> Self {
        self.lit_again = lit;
        self
    }

    pub fn hourglass_timing(mut self, delay: Duration, least: Duration) -> Self {
        self.delay = delay;
        self.least = least;
        self
    }

    pub fn version_fit(mut self, fit: bool) -> Self {
        self.version_fit = fit;
        self
    }

    pub fn select(mut self, on: bool) -> Self {
        self.select = on;
        self.selection.clear();
        self
    }

    pub fn clipboard(mut self, sink: impl Clip + 'static) -> Self {
        self.clip = Box::new(sink);
        self
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn modes(mut self, modes: Modes) -> Self {
        self.modes = modes;
        self
    }

    pub fn header_look(mut self, look: HeaderLook) -> Self {
        self.header_look = Some(look);
        self
    }

    pub fn footer_look(mut self, look: FooterLook) -> Self {
        self.footer_look = Some(look);
        self
    }

    pub fn on_key(mut self, hook: impl FnMut(KeyEvent, &mut Cx<'_, E>) -> bool + 'static) -> Self {
        self.on_key = Some(Box::new(hook));
        self
    }

    pub fn after_draw(mut self, hook: impl FnMut(Duration) + 'static) -> Self {
        self.after = Some(Box::new(hook));
        self
    }

    fn rearm(&mut self) {
        self.quit = QuitGuard::new(Wording::new(self.words.again.clone()))
            .mode(self.mode)
            .window(self.window)
            .triggers(self.triggers);
    }

    fn repaint(&mut self) {
        let mut palette = self.palette;
        let role = self
            .role
            .as_ref()
            .and_then(|name| self.roles.iter().find(|(kept, _)| kept == name));
        if let Some((_, style)) = role {
            palette.title = *style;
            palette.glass = *style;
            palette.shimmer = *style;
        }
        self.drawn = if self.mono { palette.mono() } else { palette };
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.repaint();
    }

    pub fn set_words(&mut self, words: Words) {
        *self.quit.wording_mut() = Wording::new(words.again.clone());
        self.words = words;
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
    }

    pub fn current_palette(&self) -> &Palette {
        &self.palette
    }

    pub(crate) fn slot_of(&self, wanted: fn(&Role) -> bool) -> Option<usize> {
        self.screens.iter().position(|slot| wanted(&slot.role))
    }

    pub(crate) fn gate_slot(&self) -> Option<usize> {
        self.slot_of(|role| matches!(role, Role::Gate))
    }

    pub(crate) fn app_slot(&self) -> Option<usize> {
        self.slot_of(|role| matches!(role, Role::App))
    }

    pub fn current(&self) -> Option<usize> {
        if self.gated
            && let Some(gate) = self.gate_slot()
        {
            return Some(gate);
        }
        self.open.or_else(|| self.model.current_screen())
    }

    pub fn names(&self) -> Vec<&str> {
        self.screens
            .iter()
            .enumerate()
            .map(|(index, slot)| match &slot.role {
                Role::Tab => self
                    .model
                    .tabs
                    .iter()
                    .find(|tab| tab.screen == index)
                    .map_or("", |tab| tab.label.text()),
                Role::Overlay(nav, _) => nav.section().map_or("", Section::name),
                Role::Gate | Role::App => "",
            })
            .collect()
    }

    pub(crate) fn walkable(&self, index: usize) -> bool {
        self.screens
            .get(index)
            .is_some_and(|slot| matches!(slot.role, Role::Tab | Role::Overlay(..)))
    }

    pub fn find<T: Screen<E>>(&self) -> Option<&T> {
        self.screens.iter().find_map(|slot| {
            let any: &dyn Any = slot.screen.as_ref();
            any.downcast_ref::<T>()
        })
    }

    pub fn find_mut<T: Screen<E>>(&mut self) -> Option<&mut T> {
        self.screens.iter_mut().find_map(|slot| {
            let any: &mut dyn Any = slot.screen.as_mut();
            any.downcast_mut::<T>()
        })
    }

    pub fn sender(&self) -> Sender<Wake<E>> {
        self.out.sender.clone()
    }

    pub fn waker(&self, screen: usize) -> Waker<E> {
        Waker::new(self.out.sender.clone(), screen).epoch(Arc::clone(&self.out.epoch))
    }

    pub fn go(&mut self, screen: usize) -> bool {
        match self.screens.get(screen).map(|slot| &slot.role) {
            Some(Role::Tab) => {
                if !self.model.go_screen(screen) {
                    return false;
                }
                self.open = None;
            }
            Some(Role::Overlay(..)) => self.open = Some(screen),
            Some(Role::Gate | Role::App) | None => return false,
        }
        self.focus = Focus::Content;
        self.enter();
        true
    }

    pub(crate) fn reveal(&mut self) {
        self.gated = false;
    }

    pub fn changed(&mut self, source: &str) {
        for slot in &mut self.screens {
            if slot.screen.sources().contains(&source) {
                slot.stale = true;
            }
        }
    }

    pub fn start(&mut self) -> Flow {
        if let Some(app) = self.app_slot() {
            self.begin(app);
        }
        if let Some(index) = self.current() {
            self.begin(index);
        }
        self.follow();
        self.pending()
    }

    fn pending(&mut self) -> Flow {
        if std::mem::take(&mut self.out.quit) {
            return Flow::Quit;
        }
        Flow::Stay
    }

    pub fn busy(&self) -> usize {
        let screens: usize = self.screens.iter().map(|slot| slot.screen.busy()).sum();
        screens + self.running.load(Ordering::SeqCst)
    }

    pub fn key(&mut self, key: KeyEvent) -> Flow {
        if key.kind == KeyEventKind::Release {
            return Flow::Stay;
        }
        self.selection.clear();
        self.pressed = Some(key);
        let flow = self.route(key);
        self.pressed = None;
        flow
    }

    fn overlay_for(&self, key: Key) -> Option<usize> {
        self.screens
            .iter()
            .position(|slot| matches!(&slot.role, Role::Overlay(_, keys) if keys.contains(&key)))
    }

    pub(crate) fn typing_now(&self) -> bool {
        if let Some(top) = self.out.modals.last() {
            return top.modal.value(top.modal.focused()).is_some();
        }
        self.current()
            .and_then(|index| self.screens.get(index))
            .is_some_and(|slot| slot.screen.typing() || matches!(slot.role, Role::Gate))
    }

    pub(crate) fn helps(&self) -> bool {
        let reached =
            self.keymap.is_some() && self.quit.asking().is_none() && self.out.takeover.is_none();
        if !reached || self.panel.is_open() {
            return reached;
        }
        let through = self.through.contains(&Key::Char('?'));
        !self.gated
            && self.out.modals.is_empty()
            && (self.out.asking.is_none() || through)
            && self.out.picking.is_none()
            && self.current().is_some_and(|index| {
                !self.screens[index].screen.typing() || self.screens[index].screen.lets_help()
            })
    }

    fn lets_help(&self) -> bool {
        self.current()
            .and_then(|index| self.screens.get(index))
            .is_some_and(|slot| slot.screen.lets_help())
    }

    fn sheet_key(&mut self, key: KeyEvent) -> bool {
        self.keymap.is_some()
            && !self.panel.is_open()
            && Chord::from_crossterm(&key)
                .is_some_and(|chord| self.panel.key(chord, self.moment) == keys::Outcome::Took)
    }

    fn route(&mut self, key: KeyEvent) -> Flow {
        let busy = self.busy();
        let pressed: Key = key.into();
        let sticky = self.sticky
            && self.quit.armed()
            && self.quit.asking().is_none()
            && !self.triggers.contains(&pressed);
        if !sticky {
            match self.quit.key(pressed, self.moment, busy > 0) {
                Guard::Quit => return Flow::Quit,
                Guard::Held => {
                    self.word_quit();
                    return Flow::Stay;
                }
                _ => {}
            }
        }
        self.out.said = None;
        self.follow();
        if let Some((owner, takeover)) = self.out.takeover.as_ref() {
            if takeover.cancel.contains(&pressed) {
                let (owner, id) = (*owner, takeover.id);
                self.out.takeover = None;
                self.call(owner, |screen, cx| screen.layer(id, Layered::Closed, cx));
                return self.apply();
            }
            return Flow::Stay;
        }
        if self.panel.is_open()
            && let Some(chord) = Chord::from_crossterm(&key)
            && self.panel.key(chord, self.moment) == keys::Outcome::Took
        {
            return Flow::Stay;
        }
        if !self.out.modals.is_empty() {
            return self.modal_key(key);
        }
        let through = self.through.contains(&pressed);
        if let Some(asking) = self.out.asking.as_mut().filter(|_| !through) {
            if let Some(answer) = asking.confirm.key(pressed) {
                let screen = asking.screen;
                self.out.asking = None;
                let yes = matches!(answer, Answer::Yes);
                self.call(screen, |screen, cx| screen.answer(yes, cx));
            }
            return self.apply();
        }
        if let Some(picking) = self.out.picking.as_mut() {
            let choice = if picking.pick.cancel.contains(&pressed) {
                Some(None)
            } else if let Step::Open(index) = picking.pick.rows.key(key.into()) {
                Some(Some(index))
            } else {
                None
            };
            if let Some(choice) = choice {
                let screen = picking.screen;
                self.out.picking = None;
                self.call(screen, |screen, cx| screen.picked(choice, cx));
            }
            return self.apply();
        }
        if let Some(app) = self.app_slot()
            && self.call(app, |screen, cx| screen.claim(key, cx)) == Some(true)
        {
            return self.apply();
        }
        let Some(index) = self.current() else {
            return Flow::Stay;
        };
        if self.gated {
            self.call(index, |screen, cx| screen.key(key, cx));
            return self.apply();
        }
        if self.screens[index].screen.typing() {
            if !(self.screens[index].screen.lets_help() && self.sheet_key(key)) {
                self.call(index, |screen, cx| screen.key(key, cx));
            }
            return self.apply();
        }
        if self.keymap.is_some() {
            if self.sheet_key(key) {
                return Flow::Stay;
            }
        } else if self.help.as_mut().is_some_and(|help| help.key(pressed)) {
            return Flow::Stay;
        }
        if through && self.out.asking.is_some() {
            return self.press(index, key);
        }
        if let Some(flow) = self.focused(pressed) {
            return flow;
        }
        if let Some(overlay) = self.overlay_for(pressed) {
            if self.open == Some(overlay) {
                self.close();
            } else {
                self.go(overlay);
            }
            return self.apply();
        }
        if let Some(open) = self.open {
            if self.model.keys.back.contains(&key.into())
                && !(self.loading(open) && self.stop.contains(&pressed))
            {
                self.leave(open);
                return self.apply();
            }
        } else {
            if let Some(heading) = self.model.heading_for(pressed) {
                if self.model.go_heading(heading) {
                    self.enter();
                }
                return self.apply();
            }
            match self.digit(pressed) {
                Digit::Done(flow) => return flow,
                Digit::Pass => return self.press(index, key),
                Digit::Nav => {}
            }
            if let Some(action) = self.model.nav.action(key.into()) {
                self.navigate(action);
                return self.apply();
            }
        }
        if self.loading(index) && self.stop.contains(&pressed) {
            self.cancel(index);
            return Flow::Stay;
        }
        self.press(index, key)
    }

    fn digit(&mut self, key: Key) -> Digit {
        let Some(head) = self.head.as_ref() else {
            return Digit::Nav;
        };
        let Key::Char(digit @ '0'..='9') = key else {
            return Digit::Nav;
        };
        if !self.model.keys.digits {
            return Digit::Nav;
        }
        let digit = digit as usize - '0' as usize;
        let number = match digit {
            _ if self.model.keys.zero_first => digit + 1,
            0 => 10,
            _ => digit,
        };
        let lone = head.lone;
        let swallow = self.model.keys.swallow_digits;
        let missing = if swallow {
            Digit::Done(Flow::Stay)
        } else {
            Digit::Pass
        };
        match head.numbers {
            Numbers::Off => Digit::Pass,
            Numbers::Across => {
                let Some(tab) = self.model.visible.get(number - 1) else {
                    return Digit::Nav;
                };
                let heading = self.model.tabs[*tab].group;
                let group = self.model.groups.iter().position(|kept| *kept == heading);
                if lone && group.is_some_and(|group| self.model.lone(group)) {
                    return missing;
                }
                Digit::Nav
            }
            Numbers::InGroup => {
                let group = self.model.nav.place().group;
                let count = self.model.group_tabs().len();
                if (lone && count == 1) || number > count {
                    return missing;
                }
                if self.model.nav.go_to(group, number - 1).is_some() {
                    self.enter();
                }
                Digit::Done(self.apply())
            }
        }
    }

    pub(crate) fn ring(&self) -> Vec<Focus> {
        let mut ring = Vec::new();
        let Some(head) = self.head.as_ref() else {
            return ring;
        };
        if self.open.is_some() || self.gated {
            return ring;
        }
        let slot = self
            .current()
            .and_then(|index| self.screens.get(index))
            .is_some_and(|slot| !slot.screen.after_tabs().is_empty());
        for row in &head.rows {
            match row {
                Row::Groups if self.model.groups.len() > 1 => ring.push(Focus::Groups),
                Row::Sections if self.model.nav.count() > 0 => {
                    ring.push(Focus::Sections);
                    if slot {
                        ring.push(Focus::Slot);
                    }
                }
                _ => {}
            }
        }
        ring
    }

    fn focused(&mut self, key: Key) -> Option<Flow> {
        let ring = self.ring();
        if ring.is_empty() {
            self.focus = Focus::Content;
            return None;
        }
        let at = ring.iter().position(|focus| *focus == self.focus);
        if at.is_none() {
            self.focus = Focus::Content;
        }
        let stops = ring.len() + 1;
        let index = at.unwrap_or(ring.len());
        let step = |by: isize| {
            let next = (index as isize + by).rem_euclid(stops as isize) as usize;
            ring.get(next).copied().unwrap_or(Focus::Content)
        };
        let (next, previous) = self.focus_keys;
        if next.contains(&key) {
            self.focus = step(1);
            return Some(Flow::Stay);
        }
        if previous.contains(&key) {
            self.focus = step(-1);
            return Some(Flow::Stay);
        }
        let action = match (self.focus, key) {
            (Focus::Content, _) => return None,
            (_, Key::Esc | Key::Enter) => {
                self.focus = Focus::Content;
                return Some(Flow::Stay);
            }
            (_, Key::Up) => {
                if index > 0 {
                    self.focus = ring[index - 1];
                }
                return Some(Flow::Stay);
            }
            (_, Key::Down) => {
                self.focus = step(1);
                return Some(Flow::Stay);
            }
            (Focus::Groups, Key::Left) => Action::PrevGroup,
            (Focus::Groups, Key::Right) => Action::NextGroup,
            (Focus::Sections, Key::Left) => Action::PrevSection,
            (Focus::Sections, Key::Right) => Action::NextSection,
            _ => return None,
        };
        self.navigate(action);
        Some(self.apply())
    }

    fn modal_key(&mut self, key: KeyEvent) -> Flow {
        let Some(top) = self.out.modals.last_mut() else {
            return Flow::Stay;
        };
        let (owner, id) = (top.screen, top.modal.id);
        match top.modal.key(key) {
            Outcome::Stay => Flow::Stay,
            Outcome::Heard(event) => {
                self.call(owner, |screen, cx| screen.layer(id, event, cx));
                self.apply()
            }
            Outcome::Close => self.shut_top(owner, id),
        }
    }

    fn shut_top(&mut self, owner: usize, id: u64) -> Flow {
        if let Some(opened) = self.out.modals.pop() {
            let mut modal = opened.modal;
            if modal.is_drawer() {
                modal.leave(self.moment);
                self.out.leaving.push(modal);
            }
        }
        self.call(owner, |screen, cx| screen.layer(id, Layered::Closed, cx));
        self.apply()
    }

    fn modal_mouse(&mut self, mouse: MouseEvent) -> Flow {
        let Some(top) = self.out.modals.last_mut() else {
            return Flow::Stay;
        };
        let (owner, id) = (top.screen, top.modal.id);
        match top.modal.mouse(mouse) {
            Outcome::Stay => Flow::Stay,
            Outcome::Heard(event) => {
                self.call(owner, |screen, cx| screen.layer(id, event, cx));
                self.apply()
            }
            Outcome::Close => self.shut_top(owner, id),
        }
    }

    fn press(&mut self, index: usize, key: KeyEvent) -> Flow {
        if let Some(mut hook) = self.on_key.take() {
            let typing = self.typing_now();
            let mut cx = Cx {
                screen: index,
                now: self.moment,
                key: self.pressed,
                focus: self.focus,
                typing,
                terminal_focused: self.pace.focused(),
                out: &mut self.out,
            };
            let taken = hook(key, &mut cx);
            self.on_key = Some(hook);
            if taken {
                return self.apply();
            }
        }
        self.call(index, |screen, cx| screen.key(key, cx));
        self.apply()
    }

    pub fn paste(&mut self, text: &str) -> Flow {
        if self.out.takeover.is_some()
            || self.out.asking.is_some()
            || self.out.picking.is_some()
            || self.quit.asking().is_some()
        {
            return Flow::Stay;
        }
        if self.panel.paste(text) {
            return Flow::Stay;
        }
        if let Some(top) = self.out.modals.last_mut() {
            let (owner, id) = (top.screen, top.modal.id);
            if let Outcome::Heard(event) = top.modal.paste(text) {
                self.call(owner, |screen, cx| screen.layer(id, event, cx));
                return self.apply();
            }
            return Flow::Stay;
        }
        if let Some(index) = self.current() {
            self.call(index, |screen, cx| screen.paste(text, cx));
            return self.apply();
        }
        Flow::Stay
    }

    pub fn mouse(&mut self, mouse: MouseEvent) -> Flow {
        if matches!(self.choose(mouse), Fed::Drag | Fed::Done) {
            return Flow::Stay;
        }
        if self.out.takeover.is_none() && !self.panel.is_open() && !self.out.modals.is_empty() {
            return self.modal_mouse(mouse);
        }
        if self.out.takeover.is_some() || self.panel.is_open() {
            return Flow::Stay;
        }
        let (column, row) = (mouse.column, mouse.row);
        let down = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        if self.out.picking.is_some() {
            return self.pick_at(down, column, row);
        }
        if self.out.asking.is_some() || self.quit.asking().is_some() {
            return Flow::Stay;
        }
        let Some(index) = self.current() else {
            return Flow::Stay;
        };
        if down
            && !self.gated
            && let Some((at, owner)) = self.said
            && at.contains((column, row).into())
        {
            self.call(owner, |screen, cx| screen.status_clicked(cx));
            return self.apply();
        }
        if down && !self.gated && self.head.is_some() {
            let hit = self
                .rows
                .iter()
                .find(|(_, line)| line.contains((column, row).into()))
                .copied();
            if let Some((kind, line)) = hit {
                self.click(kind, line, column);
                return self.apply();
            }
        }
        if down && !self.gated && self.head.is_none() && self.top.contains((column, row).into()) {
            let title = self.title_text();
            let place = self
                .header(&title, &[], &[], &[])
                .hit(self.top, column, row);
            if let Some(place) = place
                && self.model.nav.go_to(place.group, place.section).is_some()
            {
                self.open = None;
                self.enter();
            }
            return self.apply();
        }
        if self.on_chrome(mouse) {
            return Flow::Stay;
        }
        let area = self.content;
        self.call(index, |screen, cx| screen.mouse(mouse, area, cx));
        self.apply()
    }

    fn on_chrome(&self, mouse: MouseEvent) -> bool {
        if matches!(mouse.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_)) {
            return false;
        }
        let at = Position::new(mouse.column, mouse.row);
        self.head_span.contains(at) || self.foot.contains(at)
    }

    fn pick_at(&mut self, down: bool, column: u16, row: u16) -> Flow {
        let Some(picking) = self.out.picking.as_ref() else {
            return Flow::Stay;
        };
        let Some(choice) = picking.pick.hit(column, row).filter(|_| down) else {
            return Flow::Stay;
        };
        let screen = picking.screen;
        self.out.picking = None;
        self.call(screen, |screen, cx| screen.picked(Some(choice), cx));
        self.apply()
    }

    fn choose(&mut self, mouse: MouseEvent) -> Fed {
        if !self.select {
            return Fed::Pass;
        }
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && self.drags_at(Position::new(mouse.column, mouse.row))
        {
            self.selection.clear();
            return Fed::Pass;
        }
        self.selection.feed(mouse)
    }

    fn drags_at(&self, at: Position) -> bool {
        self.out.takeover.is_none()
            && self.out.modals.is_empty()
            && !self.panel.is_open()
            && self.content.contains(at)
            && self
                .current()
                .and_then(|index| self.screens.get(index))
                .is_some_and(|slot| slot.screen.drags())
    }

    pub(crate) fn deliver(&mut self) -> bool {
        let Some(text) = self.clipped.take() else {
            return false;
        };
        if !select::send(&text, self.clip.as_mut()) {
            return false;
        }
        if !self.words.copied.is_empty() {
            let toast = Toast::new(self.words.copied.clone());
            self.toasts.push((self.moment + toast.lasting, toast));
        }
        true
    }

    fn click(&mut self, kind: Row, line: Rect, column: u16) {
        let moved = match kind {
            Row::Groups => {
                let hit = self.group_labels().hit(line, column);
                hit.and_then(|group| self.model.groups.get(group).copied())
                    .is_some_and(|heading| self.model.go_heading(heading))
            }
            Row::Sections => {
                let group = self.model.nav.place().group;
                let tail = self.tail();
                let hit = self.section_labels(&tail).hit(line, column);
                hit.is_some_and(|section| self.model.nav.go_to(group, section).is_some())
            }
            _ => false,
        };
        if moved {
            self.open = None;
            self.enter();
        }
    }

    pub fn event(&mut self, screen: usize, event: E) -> Flow {
        self.call(screen, |target, cx| target.event(event, cx));
        self.apply()
    }

    pub fn loaded(&mut self, screen: usize, generation: u64, event: E) -> bool {
        self.landed(screen, generation, event).is_some()
    }

    pub fn landed(&mut self, screen: usize, generation: u64, event: E) -> Option<Flow> {
        let slot = self.screens.get_mut(screen)?;
        if slot.reading == Some(generation) {
            slot.reading = None;
        }
        if generation != slot.generation {
            return None;
        }
        self.call(screen, |target, cx| target.loaded(event, cx));
        Some(self.apply())
    }

    pub fn handle(&mut self, wake: Wake<E>) -> Flow {
        let flow = match wake {
            Wake::Input(Event::Key(key)) => self.key(key),
            Wake::Input(Event::Paste(text)) => self.paste(&text),
            Wake::Input(Event::Mouse(mouse)) => self.mouse(mouse),
            Wake::Input(Event::FocusGained) => self.terminal_focus(true),
            Wake::Input(Event::FocusLost) => self.terminal_focus(false),
            Wake::Event(screen, event) => self.event(screen, event),
            Wake::Stamped(stamp, screen, event) if stamp == self.out.stamp() => {
                self.event(screen, event)
            }
            Wake::Loaded(screen, generation, event) => {
                self.landed(screen, generation, event).unwrap_or(Flow::Stay)
            }
            Wake::Activity(activity) => {
                self.out.changes.push(Change::Put(activity));
                self.apply()
            }
            Wake::Command(screen, report) => self.heard(screen, report),
            Wake::Signal(_) => Flow::Quit,
            _ => Flow::Stay,
        };
        match flow {
            Flow::Quit => Flow::Quit,
            Flow::Stay => self.pending(),
        }
    }

    fn terminal_focus(&mut self, focused: bool) -> Flow {
        self.pace.focus(focused);
        Flow::Stay
    }

    fn heard(&mut self, screen: usize, report: Report) -> Flow {
        let Report { activity, heard } = report;
        let id = activity.id;
        let mut end = None;
        for heard in heard {
            if let Heard::Exit(exit) = &heard {
                end = Some(exit.state());
            }
            self.call(screen, |target, cx| target.heard(id, heard, cx));
        }
        self.out.changes.push(Change::Ran(activity));
        self.out
            .changes
            .extend(end.map(|state| Change::End(id, state)));
        self.apply()
    }

    fn navigate(&mut self, action: Action) {
        match action {
            Action::Back => {
                if let Some(Move::Back { .. }) = self.model.nav.apply(Action::Back)
                    && let Some(index) = self.current()
                {
                    self.call(index, |screen, cx| screen.back(cx));
                }
            }
            action => {
                if let Some(Move::Moved(_)) = self.model.nav.apply(action) {
                    self.enter();
                }
            }
        }
    }

    fn leave(&mut self, index: usize) {
        let Some(Role::Overlay(nav, _)) = self.screens.get_mut(index).map(|slot| &mut slot.role)
        else {
            return;
        };
        if nav.back().is_some() {
            self.call(index, |screen, cx| screen.back(cx));
        } else {
            self.close();
        }
    }

    fn close(&mut self) {
        self.open = None;
        if let Some(under) = self.moved.take()
            && under != self.model.current_screen()
        {
            self.focus = Focus::Content;
            self.enter();
        }
    }

    fn enter(&mut self) {
        if self.open.is_none() {
            self.moved = None;
        }
        if let Some(index) = self.current() {
            self.begin(index);
            self.call(index, |screen, cx| screen.entered(cx));
            self.absorb();
        }
    }

    fn begin(&mut self, index: usize) {
        if self.screens[index].started {
            return;
        }
        self.screens[index].started = true;
        self.call(index, |screen, cx| screen.start(cx));
        self.absorb();
    }

    pub(crate) fn follow(&mut self) {
        let Some(index) = self.current() else {
            return;
        };
        let slot = &mut self.screens[index];
        let crumb = slot.screen.crumb();
        let nav = match &mut slot.role {
            Role::Overlay(nav, _) => nav,
            Role::Tab => &mut self.model.nav,
            Role::Gate | Role::App => return,
        };
        if nav.title() == crumb.as_deref() {
            return;
        }
        let selected = slot.screen.selected();
        nav.close();
        if let Some(crumb) = crumb {
            nav.open(crumb, selected);
        }
    }

    pub(crate) fn word_quit(&mut self) {
        if self.quit.asking().is_none() {
            return;
        }
        let ask = (self.words.busy)(self.busy());
        self.quit.wording_mut().ask = ask.into();
    }

    pub(crate) fn loading(&self, index: usize) -> bool {
        self.screens
            .get(index)
            .is_some_and(|slot| matches!(slot.screen.phase(), Phase::Loading(_)))
    }

    fn cancel(&mut self, index: usize) {
        let slot = &mut self.screens[index];
        slot.generation += 1;
        slot.reading = None;
        slot.screen.cancel();
    }

    fn call<R>(
        &mut self,
        index: usize,
        work: impl FnOnce(&mut dyn Screen<E>, &mut Cx<'_, E>) -> R,
    ) -> Option<R> {
        let typing = self.typing_now();
        let slot = self.screens.get_mut(index)?;
        let mut cx = Cx {
            screen: index,
            now: self.moment,
            key: self.pressed,
            focus: self.focus,
            typing,
            terminal_focused: self.pace.focused(),
            out: &mut self.out,
        };
        Some(work(slot.screen.as_mut(), &mut cx))
    }

    fn apply(&mut self) -> Flow {
        self.absorb();
        self.pending()
    }

    fn covered(&self) -> bool {
        self.gated
            || self.out.takeover.is_some()
            || self.out.asking.is_some()
            || self.out.picking.is_some()
            || !self.out.modals.is_empty()
            || self.typing_now() && !self.lets_help()
    }

    fn absorb(&mut self) {
        if let Some(palette) = self.out.palette.take() {
            self.palette = palette;
            self.repaint();
        }
        if let Some(role) = self.out.role.take() {
            self.role = role;
            self.repaint();
        }
        if let Some(words) = self.out.words.take() {
            self.set_words(words);
        }
        if let Some(hints) = self.out.hints.take() {
            self.hints = hints;
        }
        if let Some(mode) = self.out.keys_mode.take() {
            self.keys_mode = mode;
            self.keys_when.clear();
            self.keys_when.extend_from_slice(&self.out.keys_when);
        }
        if std::mem::take(&mut self.out.sheet) && self.keymap.is_some() {
            self.panel.toggle(self.moment);
        }
        if let Some(title) = self.out.title.take() {
            self.title = title;
        }
        if let Some(layout) = self.out.layout.take() {
            self.layout = layout;
        }
        if std::mem::take(&mut self.out.bump) {
            self.out.epoch.fetch_add(1, Ordering::SeqCst);
            self.out.jobs.clear();
            for slot in &mut self.screens {
                slot.generation += 1;
                slot.reading = None;
                slot.stale = true;
            }
        }
        for index in std::mem::take(&mut self.out.reload) {
            if let Some(slot) = self.screens.get_mut(index) {
                slot.stale = true;
            }
        }
        for source in std::mem::take(&mut self.out.changed) {
            self.changed(&source);
        }
        let moment = self.moment;
        for change in std::mem::take(&mut self.out.changes) {
            if let Change::Forget(id) = change {
                for handle in self.commands.iter().filter(|handle| handle.id == id) {
                    handle.forget();
                }
            }
            if let Some(board) = self.board_mut() {
                board.change(change, moment);
            }
        }
        for id in std::mem::take(&mut self.out.stops) {
            let stopped = self.stop(id);
            self.show_stopped(stopped);
        }
        for toast in std::mem::take(&mut self.out.toasts) {
            self.toasts.push((moment + toast.lasting, toast));
        }
        match (&self.out.takeover, self.taken) {
            (Some(_), None) => self.taken = Some(moment),
            (None, Some(_)) => self.taken = None,
            _ => {}
        }
        let under = self.model.current_screen();
        if let Some(shown) = self.out.show.take()
            && self.model.show(&*shown)
        {
            if self.open.is_some() {
                self.moved.get_or_insert(under);
            } else {
                self.focus = Focus::Content;
                self.enter();
            }
        }
        if let Some(heading) = self.out.group.take()
            && self.model.go_heading(heading)
        {
            self.open = None;
            self.focus = Focus::Content;
            self.enter();
        }
        if let Some(shut) = self.out.gate.take()
            && shut != self.gated
            && self.gate_slot().is_some()
        {
            self.gated = shut;
            self.focus = Focus::Content;
            self.enter();
        }
        if let Some(screen) = self.out.go.take() {
            self.go(screen);
        }
        if self.covered() {
            self.panel.shut();
        }
    }

    fn stop(&mut self, id: u64) -> Vec<Activity> {
        let moment = self.moment;
        let mut stopped: Vec<Activity> = self
            .commands
            .iter()
            .filter(|handle| handle.id == id)
            .filter_map(|handle| handle.stop(moment))
            .collect();
        stopped.extend(self.unqueue(|run| run.activity.id == id));
        stopped
    }

    fn unqueue(&mut self, which: impl Fn(&Run) -> bool) -> Vec<Activity> {
        let moment = self.moment;
        let (queued, runs): (Vec<Run>, Vec<Run>) = std::mem::take(&mut self.out.runs)
            .into_iter()
            .partition(which);
        self.out.runs = runs;
        queued
            .into_iter()
            .map(|run| {
                let mut activity = run.activity;
                command::halt(&mut activity, moment);
                let report = Report {
                    activity: activity.clone(),
                    heard: vec![Heard::Exit(Exit::Stopped)],
                };
                let _ = self.out.sender.send(Wake::Command(run.screen, report));
                activity
            })
            .collect()
    }

    fn show_stopped(&mut self, stopped: Vec<Activity>) {
        let moment = self.moment;
        let Some(board) = self.board_mut() else {
            return;
        };
        for activity in stopped {
            let id = activity.id;
            board.change(Change::Ran(activity), moment);
            board.change(Change::End(id, State::Stopped), moment);
        }
    }

    fn end(&mut self) {
        let moment = self.tick();
        let mut stopped = command::end(&self.commands, moment);
        stopped.extend(self.unqueue(|_| true));
        self.show_stopped(stopped);
    }

    pub(crate) fn reads(&mut self) -> Vec<(usize, u64, Job<E>)> {
        let mut reads = Vec::new();
        for (index, slot) in self.screens.iter_mut().enumerate() {
            if !slot.stale || slot.reading.is_some() || !(slot.started || self.eager) {
                continue;
            }
            slot.stale = false;
            if let Some(job) = slot.screen.load() {
                slot.generation += 1;
                slot.reading = Some(slot.generation);
                reads.push((index, slot.generation, job));
            }
        }
        reads
    }

    pub fn pump(&mut self) {
        for (screen, generation, job) in self.reads() {
            let sender = self.out.sender.clone();
            thread::spawn(move || {
                let _ = sender.send(Wake::Loaded(screen, generation, job()));
            });
        }
        for (screen, stamp, job) in self.out.jobs.drain(..) {
            let sender = self.out.sender.clone();
            thread::spawn(move || {
                let _ = sender.send(Wake::Stamped(stamp, screen, job()));
            });
        }
        self.commands.retain(|handle| !handle.over());
        let board = self.board.is_some();
        for mut run in self.out.runs.drain(..) {
            run.keep &= board;
            let sender = self.out.sender.clone();
            let handle = command::spawn(run, sender, Arc::clone(&self.running));
            self.commands.extend(handle);
        }
    }

    pub fn settle(&mut self) -> Flow {
        if self.pending() == Flow::Quit {
            return Flow::Quit;
        }
        let mut flow = Flow::Stay;
        for _ in 0..SETTLE {
            let mut woke = false;
            for (screen, generation, job) in self.reads() {
                if self.landed(screen, generation, job()) == Some(Flow::Quit) {
                    flow = Flow::Quit;
                }
                woke = true;
            }
            for (screen, stamp, job) in std::mem::take(&mut self.out.jobs) {
                let event = job();
                if stamp == self.out.stamp() && self.event(screen, event) == Flow::Quit {
                    flow = Flow::Quit;
                }
                woke = true;
            }
            while let Ok(wake) = self.inbox.try_recv() {
                if self.handle(wake) == Flow::Quit {
                    flow = Flow::Quit;
                }
                woke = true;
            }
            match self.ticks() {
                Some(Flow::Quit) => flow = Flow::Quit,
                Some(Flow::Stay) => woke = true,
                None => {}
            }
            if !woke || flow == Flow::Quit {
                return flow;
            }
        }
        flow
    }

    pub fn advance(&mut self, by: Duration) -> Flow {
        self.moment += by;
        self.quit.tick(self.moment);
        self.ticks().unwrap_or(Flow::Stay)
    }

    pub(crate) fn tick(&mut self) -> Instant {
        self.tick_at(Instant::now())
    }

    fn tick_at(&mut self, now: Instant) -> Instant {
        self.moment = now;
        self.quit.tick(now);
        now
    }

    fn due(&self, slot: &Slot<E>) -> Option<Instant> {
        if !(slot.started || self.eager) {
            return None;
        }
        slot.screen
            .deadline()
            .filter(|deadline| slot.ticked != Some(*deadline))
    }

    pub(crate) fn ticks(&mut self) -> Option<Flow> {
        let moment = self.moment;
        let before = self.toasts.len();
        self.toasts.retain(|(until, _)| *until > moment);
        let mut flow = (self.toasts.len() != before).then_some(Flow::Stay);
        for index in 0..self.screens.len() {
            let Some(deadline) = self.due(&self.screens[index]) else {
                continue;
            };
            if deadline > self.moment {
                continue;
            }
            self.screens[index].ticked = Some(deadline);
            self.call(index, |screen, cx| screen.tick(cx));
            let quit = self.apply() == Flow::Quit || flow == Some(Flow::Quit);
            flow = Some(if quit { Flow::Quit } else { Flow::Stay });
        }
        flow
    }

    pub(crate) fn animating(&self) -> bool {
        if self.out.takeover.is_some() || self.panel.animating(self.moment) {
            return true;
        }
        if !self.out.leaving.is_empty()
            || self.out.modals.iter().any(|opened| opened.modal.moving())
        {
            return true;
        }
        self.current()
            .and_then(|index| self.screens.get(index))
            .is_some_and(|slot| slot.screen.animating() || slot.glass.is_some())
    }

    fn glass_due(&self) -> Option<Instant> {
        let slot = self.screens.get(self.current()?)?;
        let loading = matches!(slot.screen.phase(), Phase::Loading(_));
        match (loading, slot.since, slot.glass) {
            (true, Some(since), None) => Some(since + self.delay),
            (false, _, Some(shown)) => Some(shown + self.least),
            _ => None,
        }
    }

    pub(crate) fn deadlines(&self) -> [Option<Instant>; 5] {
        let screens = self.screens.iter().filter_map(|slot| self.due(slot)).min();
        let open = self.open.is_some() && self.open == self.board;
        let board = self.board().and_then(|board| board.wake(self.moment, open));
        let bands = [&self.band, &self.top_band]
            .into_iter()
            .flatten()
            .filter_map(|band| band.deadline(self.moment));
        let bands = bands.chain(board).min();
        let toasts = self.toasts.iter().map(|(until, _)| *until).min();
        [
            self.quit.deadline(),
            screens,
            bands,
            toasts,
            self.glass_due(),
        ]
    }

    pub fn run(mut self) -> io::Result<()> {
        if std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
            self.mono = true;
            self.repaint();
        }
        let mut term = Term::enter(self.modes)?;
        listen(self.out.sender.clone());
        self.run_in(&mut term)
    }

    pub fn run_in(&mut self, term: &mut Term) -> io::Result<()> {
        let sender = self.out.sender.clone();
        let live = signal::live(move |signal| {
            let wake = if signal::suspends(signal) {
                Wake::Suspend
            } else {
                Wake::Signal(signal)
            };
            let _ = sender.send(wake);
        });
        let ran = self.serve(term);
        self.end();
        if let Some(signal) = live.end() {
            restore();
            signal::die(signal);
        }
        ran
    }

    fn serve(&mut self, stage: &mut impl Stage<E>) -> io::Result<()> {
        self.tick_at(stage.now());
        if self.start() == Flow::Quit {
            return Ok(());
        }
        self.pump();
        self.pace = Pace::default();
        let mut dirty = true;
        loop {
            let moment = self.tick_at(stage.now());
            if dirty && self.pace.ready(moment) {
                let began = Instant::now();
                stage.paint(self)?;
                self.pace.drew(moment);
                dirty = self.deliver();
                if let Some(after) = self.after.as_mut() {
                    after(began.elapsed());
                }
            }
            let moment = self.tick_at(stage.now());
            dirty = dirty || self.animating();
            let until = wait_until(moment, dirty, &self.pace, &self.deadlines());
            let first = match stage.wait(&self.inbox, moment, until) {
                Ok(wake) => Some(wake),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            let mut stirred = first.is_none();
            let mut next = first;
            while let Some(wake) = next {
                self.tick_at(stage.now());
                stirred |= !wake.turns_focus();
                match wake {
                    Wake::Lost(error) => return Err(error),
                    Wake::Suspend => {
                        stage.suspend()?;
                        self.pace = Pace::default();
                    }
                    wake => {
                        if self.handle(wake) == Flow::Quit {
                            return Ok(());
                        }
                    }
                }
                next = self.inbox.try_recv().ok();
            }
            self.tick_at(stage.now());
            let ticked = self.ticks();
            if ticked == Some(Flow::Quit) {
                return Ok(());
            }
            let reached = until.is_some_and(|at| at <= self.moment);
            dirty |= stirred || reached || ticked.is_some();
            self.pump();
            for text in std::mem::take(&mut self.out.copies) {
                copy::copy(&text);
            }
        }
    }
}

trait Stage<E> {
    fn now(&mut self) -> Instant;

    fn paint(&mut self, tui: &mut Tui<E>) -> io::Result<()>;

    fn wait(
        &mut self,
        inbox: &Receiver<Wake<E>>,
        now: Instant,
        until: Option<Instant>,
    ) -> Result<Wake<E>, RecvTimeoutError>;

    fn suspend(&mut self) -> io::Result<()>;
}

impl<E: Send + 'static> Stage<E> for Term {
    fn now(&mut self) -> Instant {
        Instant::now()
    }

    fn paint(&mut self, tui: &mut Tui<E>) -> io::Result<()> {
        self.draw(|frame| tui.draw(frame))
    }

    fn wait(
        &mut self,
        inbox: &Receiver<Wake<E>>,
        now: Instant,
        until: Option<Instant>,
    ) -> Result<Wake<E>, RecvTimeoutError> {
        match until {
            Some(at) => inbox.recv_timeout(at.saturating_duration_since(now)),
            None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
        }
    }

    fn suspend(&mut self) -> io::Result<()> {
        self.step_aside(signal::stop)
    }
}

fn lone(section: Section) -> Nav {
    Nav::new(vec![Group::new("").section(section)]).keys(NavKeys::NONE)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use std::collections::VecDeque;

    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::backend::TestBackend;
    use ratatui::widgets::Paragraph;
    use ratatui::{Frame, Terminal};

    use super::*;
    use crate::command::Stream;
    use crate::copy::COPY_MAX;
    use crate::layer::Takeover;
    use crate::pace::{FRAME, UNFOCUSED_FRAME};

    type Act = fn(&mut Cx<'_, u32>) -> bool;

    #[derive(Default)]
    struct Probe {
        name: &'static str,
        due: Option<Instant>,
        loading: bool,
        seen: Vec<String>,
        on: Vec<(char, Act)>,
        sources: &'static [&'static str],
        serves: bool,
        moving: bool,
    }

    impl Probe {
        fn new(name: &'static str) -> Self {
            Probe {
                name,
                ..Probe::default()
            }
        }

        fn on(mut self, key: char, act: Act) -> Self {
            self.on.push((key, act));
            self
        }

        fn due(mut self, at: Instant) -> Self {
            self.due = Some(at);
            self
        }

        fn loading(mut self) -> Self {
            self.loading = true;
            self
        }

        fn reading(mut self, sources: &'static [&'static str]) -> Self {
            self.sources = sources;
            self
        }

        fn serving(mut self) -> Self {
            self.serves = true;
            self
        }

        fn moving(mut self) -> Self {
            self.moving = true;
            self
        }
    }

    impl Screen<u32> for Probe {
        fn draw(&mut self, frame: &mut Frame, area: Rect, _palette: &Palette) {
            frame.render_widget(Paragraph::new(self.name), area);
        }

        fn phase(&self) -> Phase<'_> {
            if self.loading {
                Phase::Loading("waiting".into())
            } else {
                Phase::Ready
            }
        }

        fn deadline(&self) -> Option<Instant> {
            self.due
        }

        fn animating(&self) -> bool {
            self.moving
        }

        fn sources(&self) -> &[&str] {
            self.sources
        }

        fn load(&mut self) -> Option<Job<u32>> {
            self.serves.then(|| Box::new(|| 7u32) as Job<u32>)
        }

        fn start(&mut self, _cx: &mut Cx<'_, u32>) {
            self.seen.push("start".into());
        }

        fn tick(&mut self, _cx: &mut Cx<'_, u32>) {
            self.seen.push("tick".into());
        }

        fn key(&mut self, key: KeyEvent, cx: &mut Cx<'_, u32>) {
            if let KeyCode::Char(c) = key.code
                && let Some((_, act)) = self.on.iter().find(|(wanted, _)| *wanted == c)
            {
                let kept = act(cx);
                self.seen.push(format!("{c} {kept}"));
            }
        }

        fn event(&mut self, event: u32, cx: &mut Cx<'_, u32>) {
            match event {
                0 => self.loading = false,
                8 => cx.takeover(Takeover::new(2, "Still busy")),
                9 => cx.end_takeover(),
                _ => {}
            }
            self.seen.push(format!("event {event}"));
        }

        fn heard(&mut self, id: u64, heard: Heard, _cx: &mut Cx<'_, u32>) {
            let what = match heard {
                Heard::Line { text, .. } => text,
                Heard::Exit(exit) => format!("{exit:?}"),
            };
            self.seen.push(format!("heard {id} {what}"));
        }
    }

    struct Due(Instant);

    impl Band for Due {
        fn height(&self, _room: u16, _now: Instant) -> u16 {
            0
        }

        fn draw(&mut self, _frame: &mut Frame, _area: Rect, _palette: &Palette, _now: Instant) {}

        fn deadline(&self, _now: Instant) -> Option<Instant> {
            Some(self.0)
        }
    }

    fn ch(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    fn ctrl_c() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn base() -> Tui<u32> {
        Tui::new("probe", "1.0.0", Color::Blue)
    }

    fn order(tui: &Tui<u32>) -> Vec<&'static str> {
        tui.screens
            .iter()
            .map(|slot| {
                let any: &dyn Any = slot.screen.as_ref();
                any.downcast_ref::<Probe>()
                    .map_or("board", |probe| probe.name)
            })
            .collect()
    }

    fn seen(tui: &Tui<u32>, name: &str) -> Vec<String> {
        tui.screens
            .iter()
            .find_map(|slot| {
                let any: &dyn Any = slot.screen.as_ref();
                any.downcast_ref::<Probe>()
                    .filter(|probe| probe.name == name)
            })
            .map(|probe| probe.seen.clone())
            .unwrap_or_default()
    }

    #[test]
    fn deadlines_list_the_guard_the_screens_the_bands_the_toasts_and_the_glass_in_order() {
        let tui = base()
            .quit_window(ms(1000))
            .hourglass_timing(ms(300), ms(200));
        let t0 = tui.moment;
        let mut tui = tui
            .screen(
                "Main",
                Probe::new("main")
                    .due(t0 + ms(5000))
                    .loading()
                    .on('t', |cx| {
                        cx.toast(Toast::new("saved").lasting(ms(2000)));
                        true
                    }),
            )
            .band(Due(t0 + ms(7000)))
            .top_band(Due(t0 + ms(6000)));
        tui.start();
        tui.frame(60, 16);
        tui.key(ch('t'));
        tui.key(ctrl_c());
        assert_eq!(
            tui.deadlines(),
            [
                Some(t0 + ms(1000)),
                Some(t0 + ms(5000)),
                Some(t0 + ms(6000)),
                Some(t0 + ms(2000)),
                Some(t0 + ms(300)),
            ]
        );
        assert_eq!(tui.advance(ms(1000)), Flow::Stay);
        assert_eq!(tui.moment, t0 + ms(1000));
        assert!(!tui.quit.armed());
        assert_eq!(tui.deadlines()[0], None);
        assert_eq!(tui.deadlines()[3], Some(t0 + ms(2000)));
        tui.moment = t0 + ms(2000);
        assert_eq!(tui.ticks(), Some(Flow::Stay));
        assert!(tui.toasts.is_empty());
        assert_eq!(tui.deadlines()[3], None);
        assert_eq!(tui.ticks(), None);
        assert_eq!(seen(&tui, "main"), ["start", "t true"]);
    }

    #[test]
    fn an_app_with_nothing_pending_has_no_deadline_and_nothing_to_tick() {
        let mut tui = base().screen("Main", Probe::new("main"));
        tui.start();
        tui.frame(60, 16);
        assert_eq!(tui.deadlines(), [None; 5]);
        assert_eq!(tui.ticks(), None);
        assert!(!tui.animating());
    }

    #[test]
    fn a_screen_never_shown_has_no_deadline_unless_the_app_is_eager_and_a_ticked_one_leaves() {
        let build = |eager: bool| {
            let tui = base().eager(eager);
            let t0 = tui.moment;
            let mut tui = tui
                .screen("One", Probe::new("one"))
                .screen("Two", Probe::new("two").due(t0 + ms(500)));
            tui.start();
            (tui, t0)
        };
        let (mut lazy, t0) = build(false);
        assert_eq!(lazy.deadlines()[1], None);
        assert!(lazy.go(1));
        assert_eq!(lazy.deadlines()[1], Some(t0 + ms(500)));

        let (mut eager, t0) = build(true);
        assert_eq!(eager.deadlines()[1], Some(t0 + ms(500)));
        eager.advance(ms(499));
        assert!(seen(&eager, "two").is_empty());
        eager.advance(ms(1));
        assert_eq!(seen(&eager, "two"), ["tick"]);
        assert_eq!(eager.deadlines()[1], None);
        eager.advance(ms(500));
        assert_eq!(seen(&eager, "two"), ["tick"]);
    }

    #[test]
    fn the_glass_deadline_is_its_delay_while_loading_then_its_least_time_once_shown_and_loaded() {
        let tui = base().hourglass_timing(ms(300), ms(200));
        let t0 = tui.moment;
        let mut tui = tui.screen("Main", Probe::new("main").loading());
        tui.start();
        assert_eq!(tui.deadlines()[4], None);
        tui.frame(60, 16);
        assert_eq!(tui.deadlines()[4], Some(t0 + ms(300)));
        assert!(!tui.animating());
        tui.advance(ms(299));
        tui.frame(60, 16);
        assert_eq!(tui.screens[0].glass, None);
        assert_eq!(tui.deadlines()[4], Some(t0 + ms(300)));
        tui.advance(ms(1));
        tui.frame(60, 16);
        assert_eq!(tui.screens[0].glass, Some(t0 + ms(300)));
        assert!(tui.animating());
        assert_eq!(tui.deadlines()[4], None);
        tui.event(0, 0);
        assert_eq!(tui.deadlines()[4], Some(t0 + ms(500)));
        tui.advance(ms(199));
        tui.frame(60, 16);
        assert_eq!(tui.screens[0].glass, Some(t0 + ms(300)));
        tui.advance(ms(1));
        tui.frame(60, 16);
        assert_eq!(tui.screens[0].glass, None);
        assert_eq!(tui.deadlines()[4], None);
        assert!(!tui.animating());
    }

    #[test]
    fn a_copy_up_to_copy_max_is_queued_and_a_longer_one_is_refused() {
        let mut tui = base().screen(
            "Main",
            Probe::new("main")
                .on('s', |cx| cx.copy("short"))
                .on('m', |cx| cx.copy("x".repeat(COPY_MAX)))
                .on('l', |cx| cx.copy("x".repeat(COPY_MAX + 1))),
        );
        tui.start();
        for key in ['s', 'm', 'l'] {
            assert_eq!(tui.key(ch(key)), Flow::Stay);
        }
        assert_eq!(seen(&tui, "main"), ["start", "s true", "m true", "l false"]);
        let lengths: Vec<usize> = tui.out.copies.iter().map(String::len).collect();
        assert_eq!(lengths, [5, COPY_MAX]);
    }

    #[test]
    fn a_takeover_clock_starts_when_it_opens_and_stops_when_it_ends() {
        let tui = base();
        let t0 = tui.moment;
        let mut tui = tui.screen(
            "Main",
            Probe::new("main").on('o', |cx| {
                cx.takeover(Takeover::new(1, "Busy"));
                true
            }),
        );
        tui.start();
        assert_eq!(tui.taken, None);
        tui.key(ch('o'));
        assert_eq!(tui.taken, Some(t0));
        assert!(tui.animating());
        tui.advance(ms(800));
        tui.key(ch('o'));
        assert_eq!(tui.taken, Some(t0));
        assert_eq!(seen(&tui, "main"), ["start", "o true"]);
        tui.event(0, 8);
        assert_eq!(
            tui.out.takeover.as_ref().map(|(_, taken)| taken.id),
            Some(2)
        );
        assert_eq!(tui.taken, Some(t0));
        tui.event(0, 9);
        assert_eq!(tui.taken, None);
        assert!(!tui.animating());
        tui.advance(ms(200));
        tui.key(ch('o'));
        assert_eq!(tui.taken, Some(t0 + ms(1000)));
    }

    #[test]
    fn a_reload_a_stop_or_a_change_for_nothing_leaves_every_screen_and_the_board_alone() {
        let mut tui = base()
            .activities(Activities::new(Section::new("Jobs")))
            .screen(
                "Main",
                Probe::new("main").on('k', |cx| {
                    cx.stop(77);
                    cx.changed("nobody");
                    true
                }),
            );
        tui.start();
        for slot in &mut tui.screens {
            slot.stale = false;
        }
        tui.out.reload.push(9);
        assert_eq!(tui.key(ch('k')), Flow::Stay);
        assert!(tui.screens.iter().all(|slot| !slot.stale));
        assert!(tui.board().is_some_and(|board| board.list.is_empty()));
        assert!(tui.inbox.try_recv().is_err());
        tui.out.reload.push(0);
        assert_eq!(tui.apply(), Flow::Stay);
        assert!(tui.screens[0].stale);
        assert!(!tui.screens[1].stale);
    }

    #[test]
    fn a_changed_source_marks_only_the_screens_that_list_it() {
        let mut tui = base()
            .screen(
                "Main",
                Probe::new("main")
                    .reading(&["feed"])
                    .serving()
                    .on('f', |cx| {
                        cx.changed("feed");
                        true
                    }),
            )
            .screen("Other", Probe::new("other").reading(&["mail"]).serving())
            .screen(
                "Both",
                Probe::new("both").reading(&["mail", "feed"]).serving(),
            );
        tui.start();
        for slot in &mut tui.screens {
            slot.stale = false;
        }
        assert_eq!(tui.key(ch('f')), Flow::Stay);
        let stale: Vec<bool> = tui.screens.iter().map(|slot| slot.stale).collect();
        assert_eq!(stale, [true, false, true]);
        let generation = tui.screens[0].generation;
        let read: Vec<(usize, u64)> = tui
            .reads()
            .iter()
            .map(|(index, generation, _)| (*index, *generation))
            .collect();
        assert_eq!(read, [(0, generation + 1)]);
        assert_eq!(tui.screens[0].reading, Some(generation + 1));
        assert!(!tui.screens[0].stale);
        assert!(
            tui.screens[2].stale,
            "a screen never started waits for its read"
        );
        assert_eq!(tui.screens[2].reading, None);
    }

    #[test]
    fn a_command_report_reaches_its_screen_line_by_line_and_its_exit_ends_the_board_row() {
        let tui = base().activities(Activities::new(Section::new("Jobs")));
        let t0 = tui.moment;
        let mut tui = tui.screen(
            "Main",
            Probe::new("main")
                .on('r', |cx| {
                    cx.run(5, "build", Command::new("true"));
                    true
                })
                .on('w', |cx| {
                    cx.run(6, "watch", Command::new("true"));
                    true
                }),
        );
        tui.start();
        tui.key(ch('r'));
        tui.key(ch('w'));
        let line = |text: &str| Heard::Line {
            stream: Stream::Stdout,
            text: text.into(),
            progress: None,
        };
        let failed = Report {
            activity: Activity::new(5, "build", t0),
            heard: vec![line("compiling"), Heard::Exit(Exit::Code(1))],
        };
        assert_eq!(tui.handle(Wake::Command(0, failed)), Flow::Stay);
        assert_eq!(
            seen(&tui, "main")[3..],
            ["heard 5 compiling", "heard 5 Code(1)"]
        );
        let lost = Report {
            activity: Activity::new(6, "watch", t0).status("half"),
            heard: vec![line("still going")],
        };
        assert_eq!(tui.handle(Wake::Command(9, lost)), Flow::Stay);
        assert_eq!(seen(&tui, "main").len(), 5);
        let board = tui.board().unwrap();
        let row = |id: u64| {
            board
                .list
                .iter()
                .find(|activity| activity.id == id)
                .map(|activity| (activity.state, activity.ended, activity.status.clone()))
        };
        assert_eq!(row(5), Some((State::Failed, Some(t0), String::new())));
        assert_eq!(row(6), Some((State::Running, None, "half".to_string())));
    }

    #[test]
    fn a_second_app_or_gate_replaces_the_first_and_the_board_keeps_its_place() {
        let mut tui = base()
            .screen("One", Probe::new("one"))
            .activities(Activities::new(Section::new("Jobs")))
            .app(Probe::new("app1"))
            .gate(Probe::new("gate1"), false)
            .app(Probe::new("app2"))
            .gate(Probe::new("gate2"), true)
            .screen("Two", Probe::new("two"));
        assert_eq!(order(&tui), ["one", "two", "board", "app2", "gate2"]);
        assert_eq!(tui.board, Some(2));
        assert!(tui.board().is_some());
        assert_eq!(tui.names(), ["One", "Two", "Jobs", "", ""]);
        assert_eq!(tui.current(), Some(4));
        tui.start();
        assert_eq!(seen(&tui, "app2"), ["start"]);
        assert_eq!(seen(&tui, "gate2"), ["start"]);
        assert!(seen(&tui, "one").is_empty());

        let tui = base()
            .screen("One", Probe::new("one"))
            .app(Probe::new("app1"))
            .activities(Activities::new(Section::new("Jobs")))
            .app(Probe::new("app2"));
        assert_eq!(order(&tui), ["one", "board", "app2"]);
        assert_eq!(tui.board, Some(1));
        assert!(tui.board().is_some());
    }

    struct Rehearsal {
        start: Instant,
        end: Instant,
        now: Instant,
        script: VecDeque<(Instant, Wake<u32>)>,
        screen: Terminal<TestBackend>,
        frames: Vec<Duration>,
        suspended: Vec<Duration>,
        waits: usize,
    }

    impl Rehearsal {
        fn play(
            tui: &mut Tui<u32>,
            lasting: Duration,
            script: impl IntoIterator<Item = (Duration, Wake<u32>)>,
        ) -> Self {
            let start = tui.moment;
            let mut stage = Rehearsal {
                start,
                end: start + lasting,
                now: start,
                script: script
                    .into_iter()
                    .map(|(at, wake)| (start + at, wake))
                    .collect(),
                screen: Terminal::new(TestBackend::new(60, 16)).unwrap(),
                frames: Vec::new(),
                suspended: Vec::new(),
                waits: 0,
            };
            tui.serve(&mut stage).unwrap();
            assert!(stage.script.is_empty(), "every scripted wake was heard");
            stage
        }

        fn apart(&self) -> Vec<Duration> {
            self.frames
                .windows(2)
                .map(|pair| pair[1] - pair[0])
                .collect()
        }
    }

    impl Stage<u32> for Rehearsal {
        fn now(&mut self) -> Instant {
            self.now
        }

        fn paint(&mut self, tui: &mut Tui<u32>) -> io::Result<()> {
            self.screen.draw(|frame| tui.draw(frame)).unwrap();
            self.frames.push(self.now - self.start);
            Ok(())
        }

        fn wait(
            &mut self,
            _inbox: &Receiver<Wake<u32>>,
            now: Instant,
            until: Option<Instant>,
        ) -> Result<Wake<u32>, RecvTimeoutError> {
            assert_eq!(now, self.now);
            self.waits += 1;
            assert!(self.waits < 1000, "the loop spins instead of resting");
            if let Some((at, _)) = self.script.front()
                && until.is_none_or(|until| *at <= until)
            {
                self.now = self.now.max(*at);
                let (_, wake) = self.script.pop_front().unwrap();
                return Ok(wake);
            }
            match until {
                Some(at) if at < self.end => {
                    self.now = self.now.max(at);
                    Err(RecvTimeoutError::Timeout)
                }
                _ => Err(RecvTimeoutError::Disconnected),
            }
        }

        fn suspend(&mut self) -> io::Result<()> {
            self.suspended.push(self.now - self.start);
            Ok(())
        }
    }

    fn lost() -> Wake<u32> {
        Wake::Input(Event::FocusLost)
    }

    fn gained() -> Wake<u32> {
        Wake::Input(Event::FocusGained)
    }

    fn animated() -> Tui<u32> {
        base().screen("Main", Probe::new("main").moving())
    }

    #[test]
    fn with_no_focus_events_an_animating_screen_draws_every_8_3_ms() {
        let stage = Rehearsal::play(&mut animated(), ms(1000), []);
        assert_eq!(stage.frames.len(), 121);
        assert_eq!(stage.apart(), [FRAME; 120]);
        assert_eq!(FRAME, Duration::from_nanos(8_333_333));
    }

    #[test]
    fn focus_lost_slows_the_loop_to_33_3_ms_and_focus_gained_brings_8_3_ms_back() {
        let mut tui = animated();
        let stage = Rehearsal::play(&mut tui, ms(350), [(ms(100), lost()), (ms(250), gained())]);
        let held = ms(250) - (FRAME * 12 + UNFOCUSED_FRAME * 4);
        let mut expected = vec![FRAME; 12];
        expected.extend([UNFOCUSED_FRAME; 4]);
        expected.push(held);
        expected.extend([FRAME; 12]);
        assert_eq!(stage.apart(), expected);
        assert_eq!(UNFOCUSED_FRAME, Duration::from_nanos(33_333_333));
        assert_eq!(
            stage.frames[17],
            ms(250),
            "the frame due since the focus came back is drawn at once"
        );
    }

    #[test]
    fn an_unfocused_screen_draws_at_most_30_frames_a_second_whatever_wakes_it() {
        let mut tui = animated();
        let mut script = vec![(Duration::ZERO, lost())];
        script.extend((1..200).map(|step| (ms(step * 5), Wake::Event(0, 1))));
        let stage = Rehearsal::play(&mut tui, ms(1000), script);
        assert_eq!(stage.frames.len(), 31);
        assert_eq!(stage.apart(), [UNFOCUSED_FRAME; 30]);
        assert_eq!(seen(&tui, "main").len(), 200, "every event was still heard");
    }

    #[test]
    fn a_resting_screen_draws_once_and_not_again_for_a_focus_change() {
        let mut tui = base().screen("Main", Probe::new("main"));
        let stage = Rehearsal::play(
            &mut tui,
            ms(60_000),
            [(ms(100), lost()), (ms(200), gained()), (ms(300), lost())],
        );
        assert_eq!(stage.frames, [Duration::ZERO]);
        assert!(!tui.pace.focused());

        let mut tui = base().screen("Main", Probe::new("main"));
        let stage = Rehearsal::play(
            &mut tui,
            ms(60_000),
            [(ms(100), lost()), (ms(400), Wake::Event(0, 1))],
        );
        assert_eq!(stage.frames, [Duration::ZERO, ms(400)]);
    }

    #[test]
    fn a_deadline_that_lands_with_a_focus_change_is_still_drawn() {
        let mut tui = base()
            .quit_window(ms(1000))
            .screen("Main", Probe::new("main"));
        tui.key(ctrl_c());
        let stage = Rehearsal::play(&mut tui, ms(5000), [(ms(1000), lost())]);
        assert_eq!(stage.frames, [Duration::ZERO, ms(1000)]);
        assert!(!tui.quit.armed());

        let mut tui = base().screen("Main", Probe::new("main"));
        tui.toasts.push((tui.moment + ms(700), Toast::new("saved")));
        let stage = Rehearsal::play(&mut tui, ms(5000), [(ms(700), gained())]);
        assert_eq!(stage.frames, [Duration::ZERO, ms(700)]);
        assert!(tui.toasts.is_empty());
    }

    #[test]
    fn a_resume_repaints_and_counts_as_focused_again() {
        let mut tui = base().screen("Main", Probe::new("main"));
        let stage = Rehearsal::play(
            &mut tui,
            ms(5000),
            [(ms(100), lost()), (ms(900), Wake::Suspend)],
        );
        assert_eq!(stage.suspended, [ms(900)]);
        assert_eq!(stage.frames, [Duration::ZERO, ms(900)]);
        assert!(tui.pace.focused());

        let mut tui = animated();
        let stage = Rehearsal::play(
            &mut tui,
            ms(200),
            [(ms(20), lost()), (ms(150), Wake::Suspend)],
        );
        let resumed = stage.frames.iter().position(|at| *at == ms(150)).unwrap();
        let after = &stage.apart()[resumed..];
        assert_eq!(after, [FRAME; 6]);
        assert!(stage.apart()[..resumed - 1].contains(&UNFOCUSED_FRAME));
    }

    #[test]
    fn a_run_starts_focused_whatever_was_heard_before_it() {
        let mut tui = animated();
        assert_eq!(tui.handle(lost()), Flow::Stay);
        assert!(!tui.pace.focused());
        let stage = Rehearsal::play(&mut tui, ms(100), []);
        assert_eq!(stage.apart(), [FRAME; 12]);
    }
}
