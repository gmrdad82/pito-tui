use std::time::Duration;

use crate::footer::{ConfirmBar, Footer, Hint, Notice, Words as Choice};
use crate::header::{Breadcrumb, Drill, Header};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Text},
    widgets::{Block, BorderType, Clear, Paragraph, Widget, Wrap},
};

use crate::head::{self, Focus, Item, Kind, Labels, Numbers, Row, Rule};
use crate::keys::Now;
use crate::label::Span;
use crate::layout::{Edge, PAD, Spot};
use crate::screen::{Phase, Screen};
use crate::shell::{Role, Tui};
use crate::text::{cells, clip};
use crate::words::Words;

const SIDES: u16 = 6;
const LEAD: &str = " · ";
const TOAST: u16 = 3;

fn width(text: &str) -> u16 {
    u16::try_from(cells(text)).unwrap_or(u16::MAX)
}

fn room(line: u16, title: &str) -> u16 {
    let wide = width(title).saturating_add(2).min(line);
    let side = ((line - wide) / 2).saturating_sub(2);
    if side < SIDES { 0 } else { side - 2 }
}

pub fn message<'a>(frame: &mut Frame, area: Rect, text: impl Into<Text<'a>>) {
    message_at(frame, area, text, Spot::THIRD);
}

pub fn message_at<'a>(frame: &mut Frame, area: Rect, text: impl Into<Text<'a>>, spot: Spot) {
    let text = text.into();
    let inner = area.width.saturating_sub(2 * PAD);
    let x = area.x.saturating_add(PAD.min(area.width));
    let lines: usize = text
        .lines
        .iter()
        .map(|line| line.width().div_ceil(usize::from(inner.max(1))).max(1))
        .sum();
    let lines = u16::try_from(lines).unwrap_or(u16::MAX).min(area.height);
    let top = match spot.y {
        Edge::Start => 0,
        Edge::Third => area.height / 3,
        Edge::Middle => (area.height - lines) / 2,
        Edge::End => area.height - lines,
    };
    let alignment = match spot.x {
        Edge::Start => Alignment::Left,
        Edge::End => Alignment::Right,
        Edge::Third | Edge::Middle => Alignment::Center,
    };
    let place = Rect::new(x, area.y + top, inner, area.height - top);
    let paragraph = Paragraph::new(text)
        .alignment(alignment)
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, place);
}

fn choice<'a>(words: &'a Words, hint: &'a str) -> Choice<'a> {
    let choice = Choice::new(&words.yes, &words.no);
    if hint.is_empty() {
        choice
    } else {
        choice.hint(hint)
    }
}

fn light(buffer: &mut Buffer, plain: &Buffer, accent: Style) {
    let lit = accent.add_modifier(Modifier::BOLD);
    let area = plain.area;
    for y in area.top()..area.bottom() {
        let changed = |x: &u16| {
            let symbol = buffer[(*x, y)].symbol();
            symbol != " " && symbol != plain[(*x, y)].symbol()
        };
        let first = (area.left()..area.right()).find(changed);
        let last = (area.left()..area.right()).rev().find(changed);
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        for x in first..=last {
            let cell = &mut buffer[(x, y)];
            cell.modifier = Modifier::empty();
            cell.set_style(lit);
        }
    }
}

fn recycle<'a, 'b>(mut hints: Vec<Hint<'a>>) -> Vec<Hint<'b>> {
    hints.clear();
    hints
        .into_iter()
        .map(|_: Hint<'a>| Hint::<'b>::new("", ""))
        .collect()
}

fn fill<T: AsRef<str>>(buf: &mut Vec<(String, Style)>, parts: &[(T, Style)]) -> usize {
    let mut used = 0;
    for (text, style) in parts {
        put(buf, &mut used, text.as_ref(), *style);
    }
    used
}

fn joined(buf: &mut String, spans: &[Span]) {
    buf.clear();
    for (text, _) in spans {
        buf.push_str(text);
    }
}

impl<E: Send + 'static> Tui<E> {
    pub(crate) fn title_text(&self) -> String {
        self.title.iter().map(|(text, _)| text.as_ref()).collect()
    }

    fn footer<'a>(
        &'a self,
        hints: &'a [Hint<'a>],
        screen: &'a dyn Screen<E>,
        again: Option<&'a str>,
        width: u16,
    ) -> Footer<'a> {
        let hints_open = self.keymap.is_some() || self.help.is_none_or(|help| help.open());
        let notice = again
            .map(|text| Notice::new(text, self.quit_tone))
            .or_else(|| {
                self.out
                    .said
                    .as_ref()
                    .map(|(text, tone)| Notice::new(text, *tone))
            })
            .or_else(|| screen.notice())
            .or_else(|| screen.legend().filter(|_| hints_open).map(Notice::legend));
        let words = &self.words;
        let leave = if words.leave.is_empty() {
            &words.choose
        } else {
            &words.leave
        };
        let mut asked = choice(words, &words.choose);
        let mut leaving = choice(words, leave);
        if let Some(text) = again.filter(|_| self.lit_again) {
            asked = asked.hint(text);
            leaving = leaving.hint(text);
        }
        let confirm = self.quit.bar(leaving).or_else(|| {
            self.out
                .asking
                .as_ref()
                .map(|asking| ConfirmBar::new(&asking.question, &asking.confirm, asked))
        });
        let input = screen
            .input()
            .map(|bar| again.map_or(bar, |text| bar.hint(text)));
        let mut footer = Footer::new(hints)
            .styles(self.drawn.footer())
            .version(&self.name, &self.version)
            .notice(notice)
            .confirm(confirm)
            .input(input);
        if let Some(help) = &self.help
            && !self.gated
            && self.keymap.is_none()
        {
            footer = footer.help(help);
        }
        if self.version_fit {
            let bare = footer.version("", "");
            if again.is_some() || bare.height(width) < footer.height(width) {
                footer = bare;
            }
        }
        match self.footer_look {
            Some(look) => look(footer, width),
            None => footer,
        }
    }

    fn sides(&self, index: usize) -> (&dyn Screen<E>, &dyn Screen<E>) {
        let screen = self.screens[index].screen.as_ref();
        let Some(app) = self.app_slot().map(|app| self.screens[app].screen.as_ref()) else {
            return (screen, screen);
        };
        (app, screen)
    }

    fn left(&self, index: usize, room: u16, buf: &mut Vec<(String, Style)>) -> usize {
        let help = self
            .help
            .filter(|help| !help.open() && !self.gated && self.keymap.is_none())
            .map(|_| self.words.help.as_ref())
            .filter(|text| !text.is_empty());
        let (app, screen) = self.sides(index);
        for source in [app, screen] {
            if let Some(left) = source.left(room, help) {
                return fill(buf, &left);
            }
        }
        let taken = help.map_or(0, |text| width(text).saturating_add(width(LEAD)));
        let mut lead = app.lead(room.saturating_sub(taken));
        if lead.iter().all(|(text, _)| text.is_empty()) {
            lead = screen.lead(room.saturating_sub(taken));
        }
        let mut used = 0;
        if let Some(text) = help {
            put(buf, &mut used, text, self.drawn.muted);
            if lead.iter().any(|(text, _)| !text.is_empty()) {
                put(buf, &mut used, LEAD, self.drawn.muted);
            }
        }
        for (text, style) in &lead {
            put(buf, &mut used, text, *style);
        }
        used
    }

    fn facts(&self, index: usize, buf: &mut Vec<(String, Style)>) -> usize {
        let screen = &self.screens[index].screen;
        let spans = screen.fact_spans();
        if !spans.is_empty() {
            return fill(buf, spans);
        }
        fill(buf, &screen.facts())
    }

    fn right(
        &self,
        index: usize,
        room: u16,
        buf: &mut Vec<(String, Style)>,
    ) -> (usize, usize, usize) {
        let (app, screen) = self.sides(index);
        let mut badge = app.badge();
        if badge.iter().all(|(text, _)| text.is_empty()) {
            badge = screen.badge();
        }
        let taken = badge
            .iter()
            .fold(0u16, |sum, (text, _)| sum.saturating_add(width(text)));
        let shown = badge.iter().any(|(text, _)| !text.is_empty()) && taken <= room;
        let room = if shown {
            room.saturating_sub(taken.saturating_add(1))
        } else {
            room
        };
        let mut status = app.status_parts(room);
        let mut owner = self.app_slot().unwrap_or(index);
        if status.iter().all(|(text, _)| text.is_empty()) {
            status = screen.status_parts(room);
            owner = index;
        }
        let mut used = 0;
        for (text, style) in &status {
            put(buf, &mut used, text, *style);
        }
        let words = used;
        if !shown {
            return (used, owner, words);
        }
        if status.iter().any(|(text, _)| !text.is_empty()) {
            put(buf, &mut used, " ", Style::new());
        }
        for (text, style) in badge {
            put(buf, &mut used, text, *style);
        }
        (used, owner, words)
    }

    pub(crate) fn header<'a>(
        &'a self,
        title: &'a str,
        facts: &'a [(String, Style)],
        left: &'a [(String, Style)],
        status: &'a [(String, Style)],
    ) -> Header<'a> {
        let header = Header::new(&self.model.nav)
            .styles(self.drawn.header())
            .title(Some(title))
            .left_pairs(left)
            .right_pairs(status)
            .facts_pairs(facts)
            .groups_always(self.groups_always);
        let header = match self.header_look {
            Some(look) => look(header),
            None => header,
        };
        if self.open.is_some() {
            header.lit(false).drill(Drill::Rows).crumbs(false)
        } else {
            header
        }
    }

    fn facts_row<'a>(&'a self, facts: &'a [(String, Style)]) -> Header<'a> {
        self.header("", facts, &[], &[])
            .title(None)
            .tabs(false)
            .crumbs(false)
            .closing(false)
            .notice(None)
    }

    pub(crate) fn tail(&self) -> Vec<(String, Style)> {
        self.current()
            .and_then(|index| self.screens.get(index))
            .map(|slot| slot.screen.after_tabs())
            .unwrap_or_default()
    }

    pub(crate) fn group_labels(&self) -> Labels<'_, impl Iterator<Item = Item<'_>> + Clone> {
        let place = self.model.nav.place();
        let palette = &self.drawn;
        let headings = &self.model.headings;
        let items = self
            .model
            .groups
            .iter()
            .enumerate()
            .map(move |(group, heading)| Item {
                label: &headings[*heading].label,
                number: None,
                on: group == place.group,
            });
        let on = if self.focus == Focus::Groups {
            palette.focus
        } else {
            palette.accent.add_modifier(Modifier::BOLD)
        };
        Labels {
            items,
            kind: Kind::Groups,
            on,
            off: palette.inactive,
            tail: &[],
            tail_style: Style::new(),
        }
    }

    pub(crate) fn section_labels<'a>(
        &'a self,
        tail: &'a [(String, Style)],
    ) -> Labels<'a, impl Iterator<Item = Item<'a>> + Clone> {
        let palette = &self.drawn;
        let place = self.model.nav.place();
        let model = &self.model;
        let heading = model.groups.get(place.group).copied();
        let tabs = model
            .visible
            .iter()
            .filter(move |tab| heading == Some(model.tabs[**tab].group));
        let numbers = self
            .head
            .as_ref()
            .map_or(Numbers::Across, |head| head.numbers);
        let lone = self.head.as_ref().is_some_and(|head| head.lone) && tabs.clone().count() == 1;
        let offset = place.number.saturating_sub(place.section + 1);
        let zero_first = self.model.keys.zero_first;
        let items = tabs.enumerate().map(move |(at, tab)| Item {
            label: &model.tabs[*tab].label,
            number: match numbers {
                _ if lone => None,
                Numbers::Across => head::shown(offset + at + 1, zero_first),
                Numbers::InGroup => head::shown(at + 1, zero_first),
                Numbers::Off => None,
            },
            on: at == place.section,
        });
        let lit = self.open.is_none();
        let on = match (lit, self.focus) {
            (false, _) => palette.inactive,
            (true, Focus::Sections) => palette.focus,
            (true, _) => palette.accent.add_modifier(Modifier::BOLD),
        };
        let tail_style = if self.focus == Focus::Slot {
            palette.focus
        } else {
            Style::new()
        };
        Labels {
            items,
            kind: Kind::Sections,
            on,
            off: palette.inactive,
            tail,
            tail_style,
        }
    }

    fn title_rule(
        &self,
        buf: &mut Buffer,
        line: Rect,
        title: &[Span],
        left: &[(String, Style)],
        right: &[(String, Style)],
    ) {
        Rule {
            rule: self.drawn.rule,
            base: self.drawn.title,
            middle: title,
            left,
            right,
        }
        .draw(buf, line);
    }

    fn rule_status(
        &self,
        line: Rect,
        left: &[(String, Style)],
        right: &[(String, Style)],
    ) -> Option<Rect> {
        Rule {
            rule: self.drawn.rule,
            base: self.drawn.title,
            middle: &self.title,
            left,
            right,
        }
        .status(line)
    }

    #[allow(clippy::too_many_arguments)]
    fn stack(
        &self,
        buf: &mut Buffer,
        line: Rect,
        bottom: u16,
        index: usize,
        facts: &[(String, Style)],
        left: &[(String, Style)],
        status: &[(String, Style)],
        rows: &mut Vec<(Row, Rect)>,
    ) -> u16 {
        let Some(head) = self.head.as_ref() else {
            return line.y;
        };
        let palette = &self.drawn;
        let overlay = self
            .open
            .and_then(|open| match &self.screens.get(open)?.role {
                Role::Overlay(nav, _) => Some(nav),
                _ => None,
            });
        let nav = &self.model.nav;
        let mut y = line.y;
        for row in &head.rows {
            if y >= bottom {
                break;
            }
            let at = Rect { y, ..line };
            match row {
                Row::Title => {
                    self.title_rule(buf, at, &self.title, left, status);
                    rows.push((Row::Title, at));
                }
                Row::Groups => {
                    let groups = self.model.groups.len();
                    if groups < 2 && !(self.groups_always && groups == 1) {
                        continue;
                    }
                    self.group_labels().draw(buf, at);
                    rows.push((Row::Groups, at));
                }
                Row::Caption => {
                    let base = palette.accent.add_modifier(Modifier::BOLD);
                    let caption = self.screens[index].screen.caption();
                    if let Some(middle) = &caption {
                        Rule {
                            rule: palette.rule,
                            base,
                            middle,
                            left: &[],
                            right: &[],
                        }
                        .draw(buf, at);
                    } else {
                        let group = self.model.groups.get(nav.place().group).map(|heading| {
                            [(self.model.headings[*heading].label.text(), Style::new())]
                        });
                        Rule {
                            rule: palette.rule,
                            base,
                            middle: group.as_ref().map_or(&[][..], |group| &group[..]),
                            left: &[],
                            right: &[],
                        }
                        .draw(buf, at);
                    }
                }
                Row::Sections => {
                    if nav.count() == 0 {
                        continue;
                    }
                    if overlay.is_none() && nav.depth() > 0 {
                        Breadcrumb::new(nav)
                            .styles(palette.header())
                            .centred(true)
                            .render(at, buf);
                    } else {
                        let tail = self.screens[index].screen.after_tabs();
                        self.section_labels(&tail).draw(buf, at);
                        rows.push((Row::Sections, at));
                    }
                }
                Row::Facts => {
                    if facts.iter().all(|(text, _)| text.is_empty()) {
                        continue;
                    }
                    self.facts_row(facts).render(at, buf);
                }
                Row::Crumbs => {
                    if overlay.is_none() && nav.depth() > 0 {
                        continue;
                    }
                    Breadcrumb::new(overlay.unwrap_or(nav))
                        .styles(palette.header())
                        .render(at, buf);
                }
                Row::Blank => head::blank(buf, at, palette.base),
            }
            y += 1;
        }
        y
    }

    fn time_glass(&mut self, index: usize) {
        let moment = self.moment;
        let (delay, least) = (self.delay, self.least);
        let slot = &mut self.screens[index];
        let label = match slot.screen.phase() {
            Phase::Loading(label) => Some(label.into_owned()),
            _ => None,
        };
        match label {
            Some(label) => {
                let since = *slot.since.get_or_insert(moment);
                if slot.glass.is_none() && moment.saturating_duration_since(since) >= delay {
                    slot.glass = Some(moment);
                }
                slot.label = label;
            }
            None => {
                slot.since = None;
                if slot
                    .glass
                    .is_some_and(|shown| moment.saturating_duration_since(shown) >= least)
                {
                    slot.glass = None;
                }
            }
        }
    }

    fn draw_takeover(&self, frame: &mut Frame, area: Rect) {
        let layout = self.layout;
        let palette = self.drawn;
        let width = area.width.saturating_sub(2 * layout.side);
        let x = area.x + layout.side;
        let bottom = area.bottom().saturating_sub(layout.bottom);
        let top = (area.y + layout.top).min(bottom);
        let Some((_, takeover)) = self.out.takeover.as_ref() else {
            return;
        };
        if top < bottom {
            Rule {
                rule: palette.rule,
                base: palette.title,
                middle: &takeover.title,
                left: &[],
                right: &[],
            }
            .draw(frame.buffer_mut(), Rect::new(x, top, width, 1));
        }
        let again = self.quit.notice().filter(|text| !text.is_empty());
        let mut floor = bottom;
        let words = &self.words;
        let leave = if words.leave.is_empty() {
            &words.choose
        } else {
            &words.leave
        };
        let confirm = self.quit.bar(choice(words, leave));
        if again.is_some() || confirm.is_some() {
            let footer = Footer::new(&[])
                .styles(palette.footer())
                .notice(again.map(|text| Notice::new(text, self.quit_tone)))
                .confirm(confirm)
                .rule(false);
            let height = footer.height(width).min(bottom.saturating_sub(top + 1));
            floor = bottom - height;
            frame.render_widget(footer, Rect::new(x, floor, width, height));
        }
        let elapsed = self.taken.map_or(Duration::ZERO, |since| {
            self.moment.saturating_duration_since(since)
        });
        let below = top.saturating_add(1).min(floor);
        let inner = area.width.saturating_sub(2 * layout.pad);
        let place = Rect::new(area.x + layout.pad, below, inner, floor - below);
        let hourglass = palette.hourglass(elapsed, &takeover.label, None);
        frame.render_widget(hourglass, place);
    }

    fn draw_toasts(&self, frame: &mut Frame, area: Rect) {
        let mut stacks: Vec<(Spot, u16)> = Vec::new();
        for (until, toast) in &self.toasts {
            if *until <= self.moment || area.is_empty() {
                continue;
            }
            let wide = width(&toast.text).saturating_add(4).min(area.width);
            let shift = match stacks.iter_mut().find(|(spot, _)| *spot == toast.spot) {
                Some((_, count)) => {
                    *count += 1;
                    *count - 1
                }
                None => {
                    stacks.push((toast.spot, 1));
                    0
                }
            };
            let mut place = toast.spot.place(area, wide, TOAST);
            let by = shift.saturating_mul(TOAST);
            let moved = match toast.spot.y {
                Edge::End => place.y.checked_sub(by),
                _ => place.y.checked_add(by),
            };
            let Some(y) = moved else {
                continue;
            };
            place.y = y;
            if place.height < TOAST || place.y < area.y || place.bottom() > area.bottom() {
                continue;
            }
            let style = self.drawn.tone(toast.tone);
            frame.render_widget(Clear, place);
            let block = Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(style)
                .style(self.drawn.base);
            let inner = block.inner(place);
            frame.render_widget(block, place);
            let text = clip(&toast.text, usize::from(inner.width));
            let text = Line::styled(text, style).alignment(Alignment::Center);
            frame.render_widget(Paragraph::new(text), inner);
        }
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        self.compose(frame);
        let buffer = frame.buffer_mut();
        if let Some(text) = self.selection.take(buffer) {
            self.clipped = Some(text);
        }
        self.selection.paint(buffer, self.drawn.selection);
    }

    fn compose(&mut self, frame: &mut Frame) {
        let area = frame.area();
        let palette = self.drawn;
        frame.render_widget(Block::new().style(palette.base), area);
        if area.width < self.min.0 || area.height < self.min.1 {
            let line = Line::styled(self.words.too_small.as_ref(), palette.small);
            message_at(frame, area, line, self.layout.small);
            return;
        }
        self.follow();
        self.word_quit();
        self.rows.clear();
        self.said = None;
        self.head_span = Rect::default();
        self.foot = Rect::default();
        if self.out.takeover.is_some() {
            self.draw_takeover(frame, area);
            return;
        }
        let Some(index) = self.current() else {
            return;
        };
        let moment = self.moment;
        self.screens[index].screen.moment(moment);
        self.time_glass(index);
        let layout = self.layout;
        let width = area.width.saturating_sub(2 * layout.side);
        let bottom = area.bottom().saturating_sub(layout.bottom);
        let mut title = std::mem::take(&mut self.title_line);
        joined(&mut title, &self.title);
        let mut fact_parts = std::mem::take(&mut self.fact_parts);
        let facts_used = self.facts(index, &mut fact_parts);
        let facts = &fact_parts[..facts_used];
        let room = room(width, &title);
        let mut left_parts = std::mem::take(&mut self.left_parts);
        let left_used = self.left(index, room, &mut left_parts);
        let left = &left_parts[..left_used];
        let mut parts = std::mem::take(&mut self.right_parts);
        let (used, owner, words) = self.right(index, room, &mut parts);
        let status = &parts[..used];
        let spoken = parts[..words]
            .iter()
            .fold(0u16, |sum, (text, _)| sum.saturating_add(self::width(text)));
        let mut said = None;
        let mut rows = std::mem::take(&mut self.rows);
        let line = Rect::new(area.x + layout.side, area.y + layout.top, width, 1);
        let mut below;
        if self.gated || self.head.is_some() {
            let top = line.y.min(bottom);
            if self.gated {
                if top < bottom {
                    self.title_rule(frame.buffer_mut(), line, &self.title, left, status);
                }
                below = (top + 1).min(bottom);
            } else {
                below = self.stack(
                    frame.buffer_mut(),
                    line,
                    bottom,
                    index,
                    facts,
                    left,
                    status,
                    &mut rows,
                );
                said = rows
                    .iter()
                    .find(|(kind, _)| *kind == Row::Title)
                    .and_then(|(_, at)| self.rule_status(*at, left, status));
            }
            self.top = Rect::default();
        } else {
            let header = self.header(&title, facts, left, status);
            let top = Rect::new(
                line.x,
                line.y,
                width,
                header.height().min(bottom.saturating_sub(line.y)),
            );
            let dropped = header.height() == header.facts_pairs(&[]).height();
            said = header.status_at(top);
            frame.render_widget(header, top);
            self.top = top;
            below = top.bottom();
            let overlay = self
                .open
                .and_then(|open| match &self.screens.get(open)?.role {
                    Role::Overlay(nav, _) => Some(nav),
                    _ => None,
                });
            if below < bottom && (overlay.is_some() || self.model.nav.depth() == 0) {
                let nav = overlay.unwrap_or(&self.model.nav);
                let rule = Breadcrumb::new(nav).styles(palette.header());
                frame.render_widget(rule, Rect::new(top.x, below, width, 1));
                below += 1;
            } else if self.keep_facts && dropped && below < bottom {
                let row = self.facts_row(facts);
                let height = row.height().min(bottom - below);
                frame.render_widget(row, Rect::new(top.x, below, width, height));
                below += height;
            }
        }
        self.rows = rows;
        self.said = said
            .map(|at| Rect {
                width: at.width.min(spoken),
                ..at
            })
            .filter(|at| at.width > 0)
            .map(|at| (at, owner));
        self.head_span = Rect::new(line.x, line.y, width, below.saturating_sub(line.y));
        self.right_parts = parts;
        self.left_parts = left_parts;
        self.fact_parts = fact_parts;
        self.title_line = title;
        below = below.saturating_add(layout.head_gap).min(bottom);
        let screen = &self.screens[index].screen;
        let again = self.quit.notice().filter(|text| !text.is_empty());
        let mut hints = recycle(std::mem::take(&mut self.hint_buf));
        let now = Now {
            mode: self.keys_mode,
            when: &self.keys_when,
        };
        let sheet = self.panel.sheet();
        let keymap = self.keymap.filter(|_| !self.gated);
        let open = keymap.is_some() && sheet.is_open();
        let kept = |hint: &Hint| !open || !sheet.takes_text(hint.key);
        let helps = self.helps();
        let prompted = match (self.out.modals.last(), &self.out.picking) {
            (Some(top), _) => {
                hints.extend_from_slice(&top.modal.hints);
                true
            }
            (None, Some(picking)) => {
                hints.extend_from_slice(&picking.pick.hints);
                true
            }
            (None, None) => {
                if let Some(keymap) = keymap.filter(|_| open) {
                    keymap.hints(now, sheet, helps, &mut hints);
                }
                let list = screen.hint_list();
                if list.is_empty() {
                    hints.extend(screen.hints().into_iter().filter(|hint| kept(hint)));
                } else {
                    hints.extend(list.iter().filter(|hint| kept(hint)).copied());
                }
                false
            }
        };
        if !self.gated {
            if let Some(keymap) = keymap.filter(|_| !prompted && !open) {
                keymap.hints(now, sheet, helps, &mut hints);
            }
            let shown = self.hints.iter().filter(|hint| !prompted || hint.pinned);
            hints.extend(shown.filter(|hint| kept(hint)).copied());
        }
        if again.is_some() && !self.quit_hints {
            hints.clear();
        }
        let footer = self.footer(&hints, screen.as_ref(), again, width);
        let height = footer.height(width).min(bottom.saturating_sub(below));
        let floor_line = bottom.saturating_sub(height);
        let place = Rect::new(line.x, floor_line, width, height);
        frame.render_widget(footer, place);
        self.foot = place;
        if again.is_some()
            && self.lit_again
            && (screen.input().is_some() || self.out.asking.is_some())
        {
            let mut plain = Buffer::empty(place);
            self.footer(&hints, screen.as_ref(), Some(""), width)
                .render(place, &mut plain);
            light(frame.buffer_mut(), &plain, palette.accent);
        }
        self.hint_buf = recycle(hints);
        let inner = area.width.saturating_sub(2 * layout.pad);
        let x = area.x + layout.pad;
        let mut floor = floor_line;
        let room = floor_line.saturating_sub(below);
        let band = if self.gated { None } else { self.band.as_mut() };
        if let Some(band) = band {
            let rows = band
                .height(room, moment)
                .min(room.saturating_sub(layout.gap));
            if rows > 0 {
                floor = floor_line - rows;
                band.draw(frame, Rect::new(x, floor, inner, rows), &palette, moment);
            }
        } else if let Some(board) = self.board().filter(|_| self.open.is_none() && !self.gated) {
            let shown = board.banded(moment).len();
            let rows = u16::try_from(shown).unwrap_or(u16::MAX).min(room / 2);
            if rows > 0 {
                floor = floor_line - rows;
                board.band(frame, Rect::new(x, floor, inner, rows), &palette, moment);
            }
        }
        if !self.gated
            && let Some(band) = self.top_band.as_mut()
        {
            let room = floor.saturating_sub(below);
            let rows = band
                .height(room, moment)
                .min(room.saturating_sub(layout.gap + 1));
            if rows > 0 {
                band.draw(frame, Rect::new(x, below, inner, rows), &palette, moment);
                below += rows;
            }
        }
        let content = Rect::new(x, below, inner, floor.saturating_sub(below + layout.gap));
        self.content = content;
        let slot = &self.screens[index];
        let shown = slot
            .glass
            .map(|since| moment.saturating_duration_since(since));
        let phase = slot.screen.phase();
        match (shown, phase) {
            (Some(elapsed), _) => {
                let waiting = Some(self.words.waiting.as_ref());
                let hourglass = palette.hourglass(elapsed, &slot.label, waiting);
                frame.render_widget(hourglass, content);
            }
            (None, Phase::Loading(_)) => {}
            (None, Phase::Trouble(lines)) => message(frame, content, lines.into_owned()),
            (None, _) => self.screens[index].screen.draw(frame, content, &palette),
        }
        if let Some(picking) = self.out.picking.as_mut() {
            picking.pick.draw(frame, content, &palette);
        }
        let out = layout.pad.saturating_sub(layout.side);
        let wide = Rect::new(
            content.x.saturating_sub(out),
            content.y,
            content.width + 2 * out,
            content.height,
        );
        for opened in &mut self.out.modals {
            opened.modal.moment(moment);
            let area = if opened.modal.is_drawer() {
                wide
            } else {
                content
            };
            opened.modal.draw(frame, area, &palette);
        }
        for modal in &mut self.out.leaving {
            modal.moment(moment);
            modal.draw(frame, wide, &palette);
        }
        self.out.leaving.retain(|modal| !modal.gone());
        if let Some(keymap) = self.keymap {
            let now = Now {
                mode: self.keys_mode,
                when: &self.keys_when,
            };
            keymap.draw(
                &mut self.panel,
                frame.buffer_mut(),
                content,
                &palette,
                now,
                moment,
            );
        }
        self.draw_toasts(frame, content);
    }
}

fn put(buf: &mut Vec<(String, Style)>, used: &mut usize, text: &str, style: Style) {
    match buf.get_mut(*used) {
        Some(slot) => {
            slot.0.clear();
            slot.0.push_str(text);
            slot.1 = style;
        }
        None => buf.push((text.to_string(), style)),
    }
    *used += 1;
}
