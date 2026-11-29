use pito_tui::chart::{
    AreaChart, BarChart, Between, Group, LineChart, Series, Sparkline, Stat, Swatch, Tile, Track,
    Treemap,
};
use pito_tui::ratatui::style::Color;

use crate::{SIZES, blocks, braille, cells, days, palette, shot, wave};

fn inside(lines: &[String], width: u16, height: u16) {
    assert_eq!(lines.len(), usize::from(height));
    for line in lines {
        assert!(line.chars().count() <= usize::from(width), "{line}");
    }
}

#[test]
fn a_one_row_sparkline_draws_each_reading_in_eighths() {
    let values: Vec<Option<f64>> = (0..=8)
        .map(|v| Some(f64::from(v)))
        .chain([None, Some(4.0)])
        .collect();
    let lines = shot(11, 1, |buf, area| {
        Sparkline::new(&values, &palette()).draw(buf, area)
    });
    assert_eq!(lines[0], "▁▁▂▃▄▅▆▇█ ▄");
}

#[test]
fn a_sparkline_fills_every_size_with_its_newest_readings() {
    let values = wave(400);
    for (width, height) in SIZES {
        let lines = shot(width, height, |buf, area| {
            Sparkline::new(&values, &palette())
                .title("Load")
                .y_axis(true)
                .draw(buf, area)
        });
        inside(&lines, width, height);
        assert!(lines[0].starts_with("Load"));
        let last = &lines[usize::from(height) - 1];
        assert!(last.ends_with(|c: char| blocks(c)), "{last}");
        let drawn = last.chars().filter(|c| blocks(*c)).count();
        assert!(drawn + 6 >= usize::from(width), "{width}: {drawn}");
    }
}

#[test]
fn an_inline_sparkline_keeps_its_title_on_the_same_row() {
    let values = wave(20);
    let lines = shot(30, 1, |buf, area| {
        Sparkline::new(&values, &palette())
            .title("Reads")
            .draw(buf, area)
    });
    assert!(lines[0].starts_with("Reads "));
    assert!(lines[0].chars().skip(6).all(blocks));
}

#[test]
fn a_line_chart_draws_braille_axes_ends_and_legend_at_three_sizes() {
    let spent = wave(30);
    let usual: Vec<Option<f64>> = spent.iter().map(|v| v.map(|v| v * 1.3)).collect();
    let labels = days(30);
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let series = [
        Series::new(&spent).fill(true).end("spent"),
        Series::new(&usual).dashed(true).end("usual"),
    ];
    let bands = [Between::new(0, 1).above(Color::Red).below(Color::Green)];
    let keys = [Swatch::new("spent"), Swatch::new("usual")];
    for (width, height) in SIZES {
        let lines = shot(width, height, |buf, area| {
            LineChart::new(&series, &palette())
                .title("Spent")
                .legend(&keys)
                .border(true)
                .bands(&bands)
                .grid(true)
                .x_labels(&labels)
                .draw(buf, area)
        });
        inside(&lines, width, height);
        assert!(lines[0].starts_with("╭ Spent "), "{}", lines[0]);
        assert!(lines[0].contains("spent") && lines[0].contains("usual"));
        let plot: usize = lines
            .iter()
            .map(|l| l.chars().filter(|c| braille(*c)).count())
            .sum();
        assert!(plot > usize::from(width), "{width}x{height}: {plot}");
        let body = lines[1..].join("\n");
        assert!(body.contains("spent") && body.contains("usual"), "{body}");
        assert!(
            lines[1].contains('│')
                && lines
                    .iter()
                    .any(|l| l.trim_start_matches('│').trim_start().starts_with('0'))
        );
        let foot = &lines[usize::from(height) - 2];
        assert!(foot.contains("D30"), "{foot}");
    }
}

#[test]
fn an_area_chart_stacks_its_series_in_eighths_at_three_sizes() {
    let reads = wave(48);
    let writes: Vec<Option<f64>> = reads.iter().map(|v| v.map(|v| v / 2.0)).collect();
    let series = [
        Series::new(&reads),
        Series::new(&writes).paint(Color::Green),
    ];
    let keys = [Swatch::new("reads"), Swatch::new("writes")];
    for (width, height) in SIZES {
        let lines = shot(width, height, |buf, area| {
            AreaChart::new(&series, &palette())
                .title("Reads and writes")
                .legend(&keys)
                .border(true)
                .draw(buf, area)
        });
        inside(&lines, width, height);
        let bottom = cells(&lines[usize::from(height) - 2]);
        let full = bottom.iter().filter(|c| **c == '█').count();
        assert!(full + 8 >= usize::from(width), "{width}: {full}");
        let edges = [lines[0].as_str(), lines[usize::from(height) - 1].as_str()].join(" ");
        assert!(
            edges.contains("reads") && edges.contains("writes"),
            "{edges}"
        );
    }
}

#[test]
fn bar_charts_draw_upright_stacked_and_paired_bars_at_three_sizes() {
    let values = [
        [Some(4.0), Some(2.0)],
        [Some(7.0), Some(3.0)],
        [Some(1.0), Some(5.0)],
    ];
    let names = ["alpha", "beta", "gamma"];
    let groups: Vec<Group> = names
        .iter()
        .zip(&values)
        .map(|(n, v)| Group::new(n, v))
        .collect();
    let keys = [Swatch::new("good"), Swatch::new("landed")];
    for (width, height) in SIZES {
        for (stacked, horizontal) in [(false, false), (true, false), (false, true), (true, true)] {
            let lines = shot(width, height, |buf, area| {
                BarChart::new(&groups, &palette())
                    .title("Per lane")
                    .keys(&keys)
                    .stacked(stacked)
                    .horizontal(horizontal)
                    .values(true)
                    .border(true)
                    .draw(buf, area)
            });
            inside(&lines, width, height);
            let text = lines.join("\n");
            let bars = text.chars().filter(|c| blocks(*c)).count();
            assert!(bars > 3, "{width}x{height} {stacked} {horizontal}\n{text}");
            assert!(text.contains("alpha"), "{text}");
            let most = if stacked { "10" } else { "7" };
            assert!(text.contains(most), "{text}");
        }
    }
}

#[test]
fn a_treemap_fills_its_area_with_tiles_at_three_sizes() {
    let effort_a = [
        Tile::new(&["Big · high", "$6"], 6.0, Color::Rgb(200, 100, 80)),
        Tile::new(&["Big · low", "$2"], 2.0, Color::Rgb(120, 60, 40)),
    ];
    let tiles = [
        Tile::new(&["Big"], 8.0, Color::Rgb(200, 100, 80)).parts(&effort_a),
        Tile::new(&["Small", "$2"], 2.0, Color::Rgb(80, 120, 220)),
    ];
    for (width, height) in SIZES {
        let lines = shot(width, height, |buf, area| {
            Treemap::new(&tiles, &palette())
                .title("Per model")
                .border(true)
                .draw(buf, area)
        });
        inside(&lines, width, height);
        let text = lines.join("\n");
        assert!(text.contains("Big"), "{text}");
        assert!(text.contains("Sma"), "{text}");
    }
}

#[test]
fn a_stat_picks_the_longest_words_that_fit() {
    let wide = shot(30, 5, |buf, area| {
        Stat::new(
            &["Saved this month", "Saved"],
            &["$128.40", "$128"],
            &palette(),
        )
        .foot(&["vs your usual", "usual"])
        .draw(buf, area)
    });
    assert!(wide[0].contains("Saved this month"));
    assert!(wide[2].contains("$128.40"));
    assert!(wide[4].contains("vs your usual"));
    let narrow = shot(12, 5, |buf, area| {
        Stat::new(
            &["Saved this month", "Saved"],
            &["$128.40", "$128"],
            &palette(),
        )
        .foot(&["vs your usual", "usual"])
        .draw(buf, area)
    });
    assert!(narrow[0].contains(" Saved "), "{}", narrow[0]);
    assert!(narrow[2].contains("$128.40"));
    assert!(narrow[4].contains("usual") && !narrow[4].contains("vs"));
}

#[test]
fn a_stat_foot_too_long_for_the_border_moves_under_the_value_or_drops_whole() {
    let draw = |width: u16, height: u16| {
        shot(width, height, |buf, area| {
            Stat::new(&["Saved"], &["$128"], &palette())
                .foot(&["vs your usual"])
                .draw(buf, area)
        })
    };
    let under = draw(16, 5);
    assert!(under[3].contains("vs your usual"), "{under:#?}");
    assert!(!under[4].contains("vs"), "{under:#?}");
    for lines in [draw(14, 5), draw(16, 3)] {
        let text = lines.join("\n");
        assert!(!text.contains("vs") && !text.contains("usual"), "{text}");
    }
}

#[test]
fn a_treemap_drops_a_trailing_part_before_it_cuts_a_label() {
    let draw = |width: u16| {
        let tiles = [Tile::new(&["Opus · high", "$36.60"], 1.0, Color::Red)];
        shot(width, 2, |buf, area| {
            Treemap::new(&tiles, &palette()).draw(buf, area)
        })
    };
    assert_eq!(draw(13)[0].trim(), "Opus · high");
    assert_eq!(draw(8)[0].trim(), "Opus");
    assert_eq!(draw(5)[0], " Opus");
    assert_eq!(draw(5)[1].trim(), "");
    assert_eq!(draw(4)[0], "Opus");
    assert_eq!(draw(3)[0].trim(), "");
}

#[test]
fn a_treemap_tile_shows_a_readable_label_or_none() {
    let draw = |name: &str, width: u16| {
        let lines = [name, "$7"];
        let tiles = [Tile::new(&lines, 1.0, Color::Red)];
        shot(width, 2, |buf, area| {
            Treemap::new(&tiles, &palette()).draw(buf, area)
        })
    };
    assert_eq!(draw("Haiku · high", 5), ["Haiku", "$7"]);
    for width in 1..5 {
        let lines = draw("Haiku · high", width);
        assert!(lines.iter().all(|l| l.trim().is_empty()), "{lines:?}");
    }
    assert_eq!(draw("Reasoning", 6)[0].trim(), "Rea…");
    assert_eq!(draw("Reasoning", 5)[0].trim(), "");
}

#[test]
fn a_track_marks_the_stop_it_is_on() {
    let lines = shot(10, 1, |buf, area| {
        Track::new(8, Some(3), &palette()).draw(buf, area)
    });
    assert_eq!(lines[0], "━━━●────");
    let off = shot(10, 1, |buf, area| {
        Track::new(5, None, &palette()).draw(buf, area)
    });
    assert_eq!(off[0], "─────");
    for (at, drawn) in [(0, "●────"), (9, "━━●──"), (15, "━━━━●")] {
        let squeezed = shot(5, 1, |buf, area| {
            Track::new(16, Some(at), &palette()).draw(buf, area)
        });
        assert_eq!(squeezed[0], drawn, "{at}");
    }
}

#[test]
fn drawing_again_at_rest_draws_the_same_frame() {
    let spent = wave(30);
    let series = [Series::new(&spent).fill(true)];
    let draw = || {
        shot(80, 20, |buf, area| {
            LineChart::new(&series, &palette())
                .grid(true)
                .draw(buf, area)
        })
    };
    assert_eq!(draw(), draw());
}
