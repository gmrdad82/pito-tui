use pito_tui::chart::{AreaChart, BarChart, Group, LineChart, Series, Sparkline, Tile, Treemap};
use pito_tui::ratatui::buffer::Buffer;
use pito_tui::ratatui::layout::Rect;
use pito_tui::ratatui::style::Color;

type Draw<'a> = Box<dyn Fn(&mut Buffer, Rect) + 'a>;

use crate::{blocks, braille, cells, palette, shot};

fn column_has(lines: &[String], x: usize, test: impl Fn(char) -> bool) -> bool {
    lines
        .iter()
        .any(|l| cells(l).get(x).is_some_and(|c| test(*c)))
}

#[test]
fn an_unknown_reading_is_a_gap_and_a_zero_is_drawn() {
    let values = [Some(5.0), None, Some(0.0), Some(f64::NAN), Some(5.0)];
    let lines = shot(5, 1, |buf, area| {
        Sparkline::new(&values, &palette()).draw(buf, area)
    });
    assert_eq!(lines[0], "█ ▁ █");
}

#[test]
fn a_line_breaks_across_unknown_readings() {
    let values = [
        Some(1.0),
        Some(2.0),
        Some(3.0),
        None,
        None,
        None,
        Some(3.0),
        Some(2.0),
        Some(1.0),
    ];
    let series = [Series::new(&values)];
    let lines = shot(40, 10, |buf, area| {
        LineChart::new(&series, &palette())
            .y_axis(false)
            .draw(buf, area)
    });
    let blank: Vec<usize> = (0..40)
        .filter(|x| !column_has(&lines, *x, braille))
        .collect();
    assert!(blank.contains(&20), "{lines:#?}");
    assert!(column_has(&lines, 0, braille) && column_has(&lines, 39, braille));
}

#[test]
fn a_line_at_zero_sits_on_the_floor() {
    let values = [Some(0.0); 6];
    let series = [Series::new(&values)];
    let lines = shot(20, 6, |buf, area| {
        LineChart::new(&series, &palette())
            .y_axis(false)
            .range(0.0, 10.0)
            .draw(buf, area)
    });
    assert!(lines[5].chars().all(braille), "{lines:#?}");
    assert!(lines[..5].iter().all(|l| l.trim().is_empty()));
}

#[test]
fn an_area_gap_is_empty_and_its_zero_is_a_floor() {
    let values = [Some(4.0), Some(4.0), None, Some(0.0), Some(4.0)];
    let series = [Series::new(&values)];
    let lines = shot(5, 4, |buf, area| {
        AreaChart::new(&series, &palette())
            .y_axis(false)
            .draw(buf, area)
    });
    assert!(!column_has(&lines, 2, |c| c != ' '), "{lines:#?}");
    assert_eq!(cells(&lines[3])[3], '▁');
    assert!(!column_has(&lines[..3], 3, |c| c != ' '));
    assert_eq!(cells(&lines[0])[0], '█');
}

#[test]
fn a_bar_with_no_reading_draws_nothing_and_zero_draws_a_floor() {
    let values = [[Some(3.0)], [None], [Some(0.0)]];
    let groups: Vec<Group> = ["a", "b", "c"]
        .iter()
        .zip(&values)
        .map(|(n, v)| Group::new(n, v))
        .collect();
    let lines = shot(30, 6, |buf, area| {
        BarChart::new(&groups, &palette())
            .horizontal(true)
            .values(true)
            .draw(buf, area)
    });
    let row = |name: &str| {
        lines
            .iter()
            .find(|l| l.starts_with(name))
            .cloned()
            .unwrap_or_default()
    };
    assert!(row("a").contains('█') && row("a").contains('3'));
    assert!(!row("b").chars().any(blocks), "{lines:#?}");
    assert!(
        row("c").contains('▏') && row("c").contains('0'),
        "{lines:#?}"
    );
}

#[test]
fn every_empty_chart_says_so_in_the_apps_words() {
    let none = [None, None, None];
    let series = [Series::new(&none)];
    let groups = [Group::new("a", &none)];
    let tiles = [Tile::new(&["x"], 0.0, Color::Red)];
    let words = "Nothing in this period";
    let draws: [Draw; 5] = [
        Box::new(|buf, area| {
            Sparkline::new(&none, &palette())
                .empty(words)
                .draw(buf, area)
        }),
        Box::new(|buf, area| {
            LineChart::new(&series, &palette())
                .empty(words)
                .draw(buf, area)
        }),
        Box::new(|buf, area| {
            AreaChart::new(&series, &palette())
                .empty(words)
                .draw(buf, area)
        }),
        Box::new(|buf, area| {
            BarChart::new(&groups, &palette())
                .empty(words)
                .draw(buf, area)
        }),
        Box::new(|buf, area| {
            Treemap::new(&tiles, &palette())
                .empty(words)
                .draw(buf, area)
        }),
    ];
    for draw in &draws {
        let lines = shot(40, 7, |buf, area| draw(buf, area));
        let text = lines.join("\n");
        assert!(text.contains(words), "{text}");
        assert!(!text.chars().any(|c| braille(c) || blocks(c)), "{text}");
    }
    let empty: [Option<f64>; 0] = [];
    let lines = shot(40, 7, |buf, area| {
        LineChart::new(&[Series::new(&empty)], &palette())
            .border(true)
            .title("Spent")
            .empty(words)
            .draw(buf, area)
    });
    assert!(lines.join("\n").contains(words));
    let quiet = shot(40, 7, |buf, area| {
        LineChart::new(&series, &palette()).draw(buf, area)
    });
    assert!(quiet.iter().all(|l| l.trim().is_empty()));
}
