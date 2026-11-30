use ratatui::{buffer::Buffer, layout::Rect, style::Style};
use unicode_segmentation::UnicodeSegmentation;

use crate::label::{Label, Span};
use crate::text::{self, ELLIPSIS, cells};

pub(crate) const RULE: &str = "─";
const SIDE_MIN: u16 = 6;
const GROUP_GAP: u16 = 2;
const SECTION_GAP: u16 = 0;
const TAIL_GAP: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Row {
    Title,
    Groups,
    Caption,
    Sections,
    Facts,
    Crumbs,
    Blank,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Numbers {
    #[default]
    Across,
    InGroup,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Head {
    pub rows: Vec<Row>,
    pub numbers: Numbers,
    pub lone: bool,
}

impl Head {
    pub fn new(rows: impl IntoIterator<Item = Row>) -> Self {
        Head {
            rows: rows.into_iter().collect(),
            numbers: Numbers::Across,
            lone: false,
        }
    }

    pub fn numbers(mut self, numbers: Numbers) -> Self {
        self.numbers = numbers;
        self
    }

    pub fn lone(mut self, lone: bool) -> Self {
        self.lone = lone;
        self
    }
}

impl Default for Head {
    fn default() -> Self {
        Head::new([
            Row::Title,
            Row::Groups,
            Row::Sections,
            Row::Facts,
            Row::Crumbs,
        ])
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Focus {
    #[default]
    Content,
    Groups,
    Sections,
    Slot,
}

fn width(text: &str) -> u16 {
    u16::try_from(cells(text)).unwrap_or(u16::MAX)
}

fn spans_width<T: AsRef<str>>(spans: &[(T, Style)]) -> u16 {
    spans.iter().fold(0u16, |total, (text, _)| {
        total.saturating_add(width(text.as_ref()))
    })
}

fn drawn_width<T: AsRef<str>>(spans: &[(T, Style)], room: u16) -> u16 {
    let total = spans_width(spans);
    if total <= room || room == 0 {
        return total.min(room);
    }
    let runs = spans.iter().map(|(text, _)| text.as_ref());
    let keep = text::keep(runs, usize::from(room)).unwrap_or_default();
    let mut used = 0u16;
    text::kept(spans, keep, |text, _| {
        used = used.saturating_add(width(text))
    });
    used.saturating_add(1)
}

fn digits(number: usize, buf: &mut [u8; 20]) -> &str {
    let mut at = buf.len();
    let mut rest = number;
    loop {
        at -= 1;
        buf[at] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[at..]).unwrap_or_default()
}

pub(crate) fn shown(number: usize, zero_first: bool) -> Option<usize> {
    match number {
        1..=10 if zero_first => Some(number - 1),
        _ if zero_first => None,
        10 => Some(0),
        _ => Some(number),
    }
}

pub(crate) struct Pen<'a> {
    buf: &'a mut Buffer,
    pub(crate) x: u16,
    y: u16,
    right: u16,
}

impl<'a> Pen<'a> {
    pub(crate) fn new(buf: &'a mut Buffer, line: Rect, x: u16) -> Option<Self> {
        let area = line.intersection(buf.area);
        if area.is_empty() {
            return None;
        }
        Some(Pen {
            buf,
            x: x.clamp(area.left(), area.right()),
            y: area.y,
            right: area.right(),
        })
    }

    fn room(&self) -> u16 {
        self.right.saturating_sub(self.x)
    }

    pub(crate) fn put(&mut self, text: &str, style: Style) {
        self.putn(text, style, self.room());
    }

    fn putn(&mut self, text: &str, style: Style, room: u16) {
        let room = room.min(self.room());
        if room == 0 || text.is_empty() {
            return;
        }
        let (end, _) = self
            .buf
            .set_stringn(self.x, self.y, text, usize::from(room), style);
        self.x = end;
    }

    pub(crate) fn fill_to(&mut self, to: u16, symbol: &str, style: Style) {
        let to = to.min(self.right);
        while self.x < to {
            self.buf[(self.x, self.y)]
                .set_symbol(symbol)
                .set_style(style);
            self.x += 1;
        }
    }

    pub(crate) fn fill(&mut self, symbol: &str, style: Style) {
        self.fill_to(self.right, symbol, style);
    }

    fn spans<T: AsRef<str>>(&mut self, spans: &[(T, Style)], base: Style, room: u16) {
        let room = room.min(self.room());
        if spans_width(spans) <= room {
            for (text, style) in spans {
                self.put(text.as_ref(), base.patch(*style));
            }
            return;
        }
        if room == 0 {
            return;
        }
        let runs = spans.iter().map(|(text, _)| text.as_ref());
        let keep = text::keep(runs, usize::from(room)).unwrap_or_default();
        let last = text::kept(spans, keep, |text, style| {
            self.put(text, base.patch(style));
        });
        self.put(ELLIPSIS, base.patch(last));
    }
}

fn label<T: AsRef<str>>(pen: &mut Pen, spans: &[(T, Style)], base: Style, room: u16) {
    if spans.is_empty() {
        return;
    }
    let first = base.patch(spans[0].1);
    let last = base.patch(spans[spans.len() - 1].1);
    pen.put(" ", first);
    pen.spans(spans, base, room);
    pen.put(" ", last);
}

pub(crate) struct Rule<'a, M> {
    pub(crate) rule: Style,
    pub(crate) base: Style,
    pub(crate) middle: &'a [(M, Style)],
    pub(crate) left: &'a [(String, Style)],
    pub(crate) right: &'a [(String, Style)],
}

impl<M: AsRef<str>> Rule<'_, M> {
    pub(crate) fn status(&self, line: Rect) -> Option<Rect> {
        if line.width == 0 || line.height == 0 || spans_width(self.right) == 0 {
            return None;
        }
        let wide = drawn_width(self.middle, line.width.saturating_sub(2))
            .saturating_add(2)
            .min(line.width);
        let start = line.x.saturating_add((line.width - wide) / 2);
        let side = start.saturating_sub(line.x).saturating_sub(2);
        if side < SIDE_MIN {
            return None;
        }
        let shown = drawn_width(self.right, side - 2);
        let x = line.right().saturating_sub(shown.saturating_add(2));
        Some(Rect::new(x, line.y, shown, 1))
    }

    pub(crate) fn draw(&self, buf: &mut Buffer, line: Rect) {
        let Some(mut pen) = Pen::new(buf, line, line.x) else {
            return;
        };
        let wide = drawn_width(self.middle, line.width.saturating_sub(2))
            .saturating_add(2)
            .min(line.width);
        let start = line.x.saturating_add((line.width - wide) / 2);
        let side = start.saturating_sub(line.x).saturating_sub(2);
        let sides = side >= SIDE_MIN;
        let present = |parts: &[(String, Style)]| spans_width(parts) > 0;
        if sides && present(self.left) {
            pen.fill_to(line.x.saturating_add(1), RULE, self.rule);
            label(&mut pen, self.left, Style::new(), side - 2);
        }
        pen.fill_to(start, RULE, self.rule);
        if spans_width(self.middle) > 0 {
            label(&mut pen, self.middle, self.base, wide.saturating_sub(2));
        }
        if sides && present(self.right) {
            let wide = drawn_width(self.right, side - 2).saturating_add(2);
            pen.fill_to(line.right().saturating_sub(1 + wide), RULE, self.rule);
            label(&mut pen, self.right, Style::new(), wide - 2);
        }
        pen.fill(RULE, self.rule);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Groups,
    Sections,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Full,
    Short,
    Lone,
    Bare,
}

const FORMS: [Form; 4] = [Form::Full, Form::Short, Form::Lone, Form::Bare];

#[derive(Debug, Clone, Copy)]
pub(crate) struct Item<'a> {
    pub(crate) label: &'a Label,
    pub(crate) number: Option<usize>,
    pub(crate) on: bool,
}

fn first(spans: &[Span]) -> Option<(&str, Style)> {
    let (text, style) = spans.iter().find(|(text, _)| !text.is_empty())?;
    Some((text.graphemes(true).next()?, *style))
}

enum Body<'a> {
    Spans(&'a [Span]),
    Glyph(Option<(&'a str, Style)>),
}

impl Body<'_> {
    fn width(&self) -> u16 {
        match self {
            Body::Spans(spans) => spans_width(spans),
            Body::Glyph(glyph) => glyph.map_or(0, |(text, _)| width(text)),
        }
    }
}

impl<'a> Item<'a> {
    fn body(&self, kind: Kind, form: Form) -> Body<'a> {
        let short = self.label.short_spans_or_full();
        let initial = || Body::Glyph(first(short));
        let numbered = self.number.is_some() && kind == Kind::Sections;
        match form {
            Form::Full => Body::Spans(self.label.full()),
            Form::Short => Body::Spans(short),
            Form::Lone if self.on => Body::Spans(short),
            Form::Lone | Form::Bare if numbered => Body::Glyph(None),
            Form::Lone | Form::Bare => initial(),
        }
    }

    fn width(&self, kind: Kind, form: Form) -> u16 {
        let body = self.body(kind, form).width();
        let number = self.number.map_or(0, |number| {
            width(digits(number, &mut [0; 20])).saturating_add(u16::from(body > 0))
        });
        number.saturating_add(2).saturating_add(body)
    }

    fn draw(&self, pen: &mut Pen, kind: Kind, form: Form, style: Style) {
        let body = self.body(kind, form);
        pen.put(" ", style);
        if let Some(number) = self.number {
            pen.put(digits(number, &mut [0; 20]), style);
            if body.width() > 0 {
                pen.put(" ", style);
            }
        }
        match body {
            Body::Spans(spans) => {
                for (text, span) in spans {
                    pen.put(text, style.patch(*span));
                }
            }
            Body::Glyph(Some((text, span))) => pen.put(text, style.patch(span)),
            Body::Glyph(None) => {}
        }
        pen.put(" ", style);
    }
}

pub(crate) struct Labels<'a, I> {
    pub(crate) items: I,
    pub(crate) kind: Kind,
    pub(crate) on: Style,
    pub(crate) off: Style,
    pub(crate) tail: &'a [(String, Style)],
    pub(crate) tail_style: Style,
}

impl<'a, I: Iterator<Item = Item<'a>> + Clone> Labels<'a, I> {
    fn gap(&self) -> u16 {
        match self.kind {
            Kind::Groups => GROUP_GAP,
            Kind::Sections => SECTION_GAP,
        }
    }

    fn total(&self, form: Form, tail: bool) -> u16 {
        let gap = self.gap();
        let labels = self
            .items
            .clone()
            .enumerate()
            .fold(0u16, |total, (index, item)| {
                let gap = if index > 0 { gap } else { 0 };
                total
                    .saturating_add(gap)
                    .saturating_add(item.width(self.kind, form))
            });
        let tail = if tail { spans_width(self.tail) } else { 0 };
        if tail == 0 {
            return labels;
        }
        let gap = if labels > 0 { TAIL_GAP } else { 0 };
        labels.saturating_add(gap).saturating_add(tail)
    }

    fn fit(&self, line: Rect) -> (Form, u16) {
        for form in FORMS {
            let total = self.total(form, true);
            if total <= line.width {
                return (form, line.x + (line.width - total) / 2);
            }
        }
        (Form::Bare, line.x)
    }

    pub(crate) fn draw(&self, buf: &mut Buffer, line: Rect) {
        let (form, start) = self.fit(line);
        let Some(mut pen) = Pen::new(buf, line, start) else {
            return;
        };
        let gap = self.gap();
        let mut any = false;
        for (index, item) in self.items.clone().enumerate() {
            any = true;
            if index > 0 {
                pen.x = pen.x.saturating_add(gap).min(pen.right);
            }
            let style = if item.on { self.on } else { self.off };
            item.draw(&mut pen, self.kind, form, style);
        }
        if spans_width(self.tail) == 0 {
            return;
        }
        if any {
            pen.x = pen.x.saturating_add(TAIL_GAP).min(pen.right);
        }
        let room = pen.room();
        pen.spans(self.tail, self.tail_style, room);
    }

    pub(crate) fn hit(&self, line: Rect, column: u16) -> Option<usize> {
        if column < line.x || column >= line.right() {
            return None;
        }
        let (form, start) = self.fit(line);
        let mut x = start;
        for (index, item) in self.items.clone().enumerate() {
            if index > 0 {
                x = x.saturating_add(self.gap());
            }
            let end = x.saturating_add(item.width(self.kind, form));
            if (x..end).contains(&column) {
                return Some(index);
            }
            x = end;
        }
        None
    }
}

pub(crate) fn blank(buf: &mut Buffer, line: Rect, style: Style) {
    if let Some(mut pen) = Pen::new(buf, line, line.x) {
        pen.fill(" ", style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Modifier;

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width)
            .map(|x| buf[(x, y)].symbol().to_string())
            .collect()
    }

    #[test]
    fn numbers_restart_in_a_group_and_a_lone_tab_shows_none_with_its_slot_after() {
        let home = Label::new("Home");
        let next = Label::new("Next");
        let accel = Label::spans([
            ("M", Style::new().add_modifier(Modifier::UNDERLINED)),
            ("ail", Style::new()),
        ]);
        let labels = Labels {
            items: [
                Item {
                    label: &home,
                    number: Some(1),
                    on: true,
                },
                Item {
                    label: &next,
                    number: Some(2),
                    on: false,
                },
            ]
            .into_iter(),
            kind: Kind::Sections,
            on: Style::new().add_modifier(Modifier::BOLD),
            off: Style::new(),
            tail: &[("‹ all ›".to_string(), Style::new())],
            tail_style: Style::new(),
        };
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 1));
        labels.draw(&mut buf, Rect::new(0, 0, 30, 1));
        assert_eq!(row(&buf, 0), "   1 Home  2 Next   ‹ all ›   ");
        assert_eq!(labels.hit(Rect::new(0, 0, 30, 1), 10), Some(1));
        let lone = Labels {
            items: [Item {
                label: &accel,
                number: None,
                on: true,
            }]
            .into_iter(),
            kind: Kind::Sections,
            on: Style::new(),
            off: Style::new(),
            tail: &[],
            tail_style: Style::new(),
        };
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        lone.draw(&mut buf, Rect::new(0, 0, 10, 1));
        assert_eq!(row(&buf, 0), "   Mail   ");
        assert!(buf[(3, 0)].modifier.contains(Modifier::UNDERLINED));
        assert!(!buf[(4, 0)].modifier.contains(Modifier::UNDERLINED));
    }

    fn rule(buf: &mut Buffer, left: &[(String, Style)], middle: &str, right: &[(String, Style)]) {
        let middle = [(middle, Style::new())];
        Rule {
            rule: Style::new(),
            base: Style::new(),
            middle: &middle,
            left,
            right,
        }
        .draw(buf, buf.area);
    }

    fn parts(text: &str) -> Vec<(String, Style)> {
        vec![(text.to_string(), Style::new())]
    }

    #[test]
    fn a_status_label_that_fits_is_drawn_whole() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        rule(&mut buf, &parts("build · deploy"), "T", &parts("ok"));
        assert_eq!(
            row(&buf, 0),
            format!("─ build · deploy ─ T {} ok ─", "─".repeat(14))
        );
    }

    #[test]
    fn a_status_label_drops_whole_parts_and_ends_in_an_ellipsis() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        rule(&mut buf, &parts("build · deploy api · tests"), "T", &[]);
        assert_eq!(
            row(&buf, 0),
            format!("─ build… {} T {}", "─".repeat(9), "─".repeat(19))
        );
    }

    #[test]
    fn a_right_label_cuts_at_a_word_and_stays_against_the_edge() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        rule(&mut buf, &[], "T", &parts("deploy api tests"));
        assert_eq!(
            row(&buf, 0),
            format!("{} T {} deploy api… ─", "─".repeat(18), "─".repeat(5))
        );
    }

    #[test]
    fn a_title_cut_at_a_word_stays_centred() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        rule(&mut buf, &[], "a long title here", &[]);
        assert_eq!(row(&buf, 0), "─ a long… ──");
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        rule(&mut buf, &[], "deployment", &[]);
        assert_eq!(row(&buf, 0), " d… ");
    }

    #[test]
    fn a_status_label_of_one_long_word_keeps_its_start() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 40, 1));
        rule(&mut buf, &parts("household@example.com"), "T", &[]);
        assert_eq!(
            row(&buf, 0),
            format!("─ household@exa… ─ T {}", "─".repeat(19))
        );
    }

    #[test]
    fn spans_cut_across_runs_end_in_the_style_of_the_run_they_cut() {
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let dim = Style::new().add_modifier(Modifier::DIM);
        let spans = [("deploy", bold), (" the api", dim)];
        let mut buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        let mut pen = Pen::new(&mut buf, Rect::new(0, 0, 12, 1), 0).unwrap();
        pen.spans(&spans, Style::new(), 9);
        assert_eq!(pen.x, 7);
        assert_eq!(row(&buf, 0), "deploy…     ");
        assert!(buf[(5, 0)].modifier.contains(Modifier::BOLD));
        assert!(buf[(6, 0)].modifier.contains(Modifier::DIM));
        assert_eq!(drawn_width(&spans, 9), 7);
        assert_eq!(drawn_width(&spans, 14), 14);
        assert_eq!(drawn_width(&spans, 0), 0);
        assert_eq!(drawn_width(&spans, 5), 5);
        assert_eq!(drawn_width(&spans, 1), 1);
    }
}
