use pito_tui::chart::{AreaChart, BarChart, Group, LineChart, Series, Swatch};

use crate::{blocks, braille, cells, days, palette, shot, wave};

const TITLE: &str = "Spent against your usual model, per day";

#[test]
fn the_legend_never_covers_the_title_at_any_width() {
    let spent = wave(30);
    let series = [Series::new(&spent)];
    let keys = [
        Swatch::new("spent").mark("━"),
        Swatch::new("usual").mark("┅"),
        Swatch::new("saved").mark("⣿"),
        Swatch::new("cost more").mark("⣿"),
    ];
    for border in [true, false] {
        for width in 6..140u16 {
            let bare = shot(width, 8, |buf, area| {
                LineChart::new(&series, &palette())
                    .title(TITLE)
                    .border(border)
                    .draw(buf, area)
            });
            let keyed = shot(width, 8, |buf, area| {
                LineChart::new(&series, &palette())
                    .title(TITLE)
                    .legend(&keys)
                    .border(border)
                    .draw(buf, area)
            });
            let title: String = bare[0].trim_end_matches(['─', '╮', ' ']).to_string();
            assert!(
                keyed[0].starts_with(&title),
                "{width} {border}\n{}\n{}",
                bare[0],
                keyed[0]
            );
            let rest = &keyed[0][title.len()..];
            let shown: Vec<&Swatch> = keys.iter().filter(|k| rest.contains(k.word)).collect();
            for key in &shown {
                assert!(
                    rest.contains(&format!("{} {}", key.mark, key.word)),
                    "{}",
                    keyed[0]
                );
            }
            if !shown.is_empty() {
                let gap = rest.chars().take_while(|c| *c == ' ' || *c == '─').count();
                assert!(gap >= 2, "{width} {border}: {}", keyed[0]);
            }
            for (k, key) in keys.iter().enumerate() {
                if rest.contains(key.word) {
                    assert!(keys[..k].iter().all(|before| rest.contains(before.word)));
                }
            }
        }
    }
}

#[test]
fn a_legend_with_no_room_beside_the_title_moves_to_the_bottom_border() {
    let values = wave(30);
    let series = [Series::new(&values)];
    let keys = [Swatch::new("good"), Swatch::new("landed")];
    let draw = |width: u16| {
        shot(width, 8, |buf, area| {
            LineChart::new(&series, &palette())
                .title("Good first time, per day")
                .legend(&keys)
                .border(true)
                .draw(buf, area)
        })
    };
    let wide = draw(60);
    assert!(wide[0].contains("good") && wide[0].contains("landed"));
    assert!(!wide[7].contains("good"));
    let narrow = draw(40);
    assert!(narrow[0].contains("per day") && !narrow[0].contains("good"));
    assert!(narrow[7].contains("█ good  █ landed ╯"), "{}", narrow[7]);
}

#[test]
fn x_labels_keep_a_space_between_them_at_any_width() {
    let values = wave(30);
    let series = [Series::new(&values)];
    let names = days(30);
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    for width in 8..200u16 {
        let lines = shot(width, 10, |buf, area| {
            LineChart::new(&series, &palette())
                .x_labels(&labels)
                .draw(buf, area)
        });
        let foot = &lines[9];
        for word in foot.split_whitespace() {
            assert!(names.iter().any(|n| n == word), "{width}: {foot}");
        }
        assert!(foot.contains("D30") || width < 12, "{width}: {foot}");
        let areas = shot(width, 10, |buf, area| {
            AreaChart::new(&series, &palette())
                .x_labels(&labels)
                .draw(buf, area)
        });
        for word in areas[9].split_whitespace() {
            assert!(names.iter().any(|n| n == word), "{width}: {}", areas[9]);
        }
    }
}

#[test]
fn x_labels_keep_two_cells_between_them() {
    let values = wave(30);
    let series = [Series::new(&values)];
    let names: Vec<String> = (1..=30).map(|d| format!("Nov {d}")).collect();
    let labels: Vec<&str> = names.iter().map(String::as_str).collect();
    for width in 12..200u16 {
        let lines = shot(width, 10, |buf, area| {
            LineChart::new(&series, &palette())
                .x_labels(&labels)
                .draw(buf, area)
        });
        for tick in lines[9].split("  ").map(str::trim) {
            assert!(
                tick.is_empty() || names.iter().any(|n| n == tick),
                "{width}: {}",
                lines[9]
            );
        }
    }
}

#[test]
fn upright_bars_leave_no_wide_margin_on_either_side() {
    let values = [Some(5.0)];
    let groups: Vec<Group> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        .iter()
        .map(|n| Group::new(n, &values))
        .collect();
    for width in 12..300u16 {
        let lines = shot(width, 8, |buf, area| {
            BarChart::new(&groups, &palette())
                .y_axis(false)
                .draw(buf, area)
        });
        let row = cells(&lines[5]);
        let first = row.iter().position(|c| blocks(*c)).unwrap_or(row.len());
        let last = row.iter().rposition(|c| blocks(*c)).unwrap_or(0);
        let right = usize::from(width).saturating_sub(last + 1);
        let most = 3 + usize::from(width) / 60;
        assert!(first <= most && right <= most, "{width}: {first} {right}");
    }
}

#[test]
fn y_labels_stay_in_their_gutter_on_rows_of_their_own() {
    let values = wave(30);
    let series = [Series::new(&values)];
    for height in 2..60u16 {
        let lines = shot(60, height, |buf, area| {
            LineChart::new(&series, &palette()).draw(buf, area)
        });
        let gutter = lines
            .iter()
            .filter_map(|l| cells(l).iter().position(|c| braille(*c)))
            .min()
            .unwrap_or(0);
        let mut seen = Vec::new();
        for line in &lines {
            let label: String = cells(line).iter().take(gutter).collect();
            let label = label.trim();
            if label.is_empty() {
                continue;
            }
            assert!(label.parse::<f64>().is_ok(), "{height}: {line}");
            assert!(!seen.contains(&label.to_string()), "{height}: {lines:#?}");
            seen.push(label.to_string());
            let after = cells(line).get(gutter.saturating_sub(1)).copied();
            assert_eq!(after.unwrap_or(' '), ' ', "{height}: {line}");
        }
    }
}

#[test]
fn bar_names_and_values_never_run_into_each_other() {
    let values = [[Some(12.5), Some(4.0)], [Some(3.0), Some(9.0)]];
    let names = ["a very long project name", "short"];
    let groups: Vec<Group> = names
        .iter()
        .zip(&values)
        .map(|(n, v)| Group::new(n, v))
        .collect();
    let keys = [Swatch::new("spent"), Swatch::new("saved")];
    for width in 12..120u16 {
        let lines = shot(width, 8, |buf, area| {
            BarChart::new(&groups, &palette())
                .keys(&keys)
                .horizontal(true)
                .values(true)
                .words(true)
                .draw(buf, area)
        });
        for line in &lines[1..] {
            let chars = cells(line);
            if let Some(first) = chars.iter().position(|c| blocks(*c)) {
                assert!(first == 0 || chars[first - 1] == ' ', "{width}: {line}");
            }
            if let Some(last) = chars.iter().rposition(|c| blocks(*c))
                && last + 1 < chars.len()
            {
                assert_eq!(chars[last + 1], ' ', "{width}: {line}");
            }
        }
        let upright = shot(width, 10, |buf, area| {
            BarChart::new(&groups, &palette())
                .keys(&keys)
                .draw(buf, area)
        });
        let foot = &upright[9];
        for word in foot.split_whitespace() {
            assert!(
                names.iter().any(|n| n
                    .split_whitespace()
                    .any(|part| part.starts_with(word) || word.starts_with(part))
                    || n.starts_with(word)),
                "{width}: {foot}"
            );
        }
    }
}
