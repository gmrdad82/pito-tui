use pito_tui::chart::{AreaChart, BarChart, Group, LineChart, Series, Tile, Treemap};
use pito_tui::ratatui::layout::Rect;
use pito_tui::ratatui::style::Color;

use crate::{palette, wave};

#[test]
fn a_line_chart_finds_the_reading_under_a_column() {
    let values = wave(10);
    let series = [Series::new(&values)];
    let chart = LineChart::new(&series, &palette()).y_axis(false);
    let area = Rect::new(0, 0, 19, 8);
    assert_eq!(chart.index_at(area, 0), Some(0));
    assert_eq!(chart.index_at(area, 18), Some(9));
    let mid = chart.index_at(area, 9).unwrap_or(0);
    assert!((4..=5).contains(&mid));
    assert_eq!(chart.index_at(area, 40), None);
    let areas = AreaChart::new(&series, &palette()).y_axis(false);
    assert_eq!(areas.index_at(area, 0), Some(0));
    assert_eq!(areas.index_at(area, 18), Some(9));
}

#[test]
fn a_bar_chart_finds_the_bar_under_a_cell() {
    let values = [[Some(4.0), Some(2.0)], [Some(8.0), Some(1.0)]];
    let groups = [Group::new("a", &values[0]), Group::new("b", &values[1])];
    let area = Rect::new(0, 0, 20, 8);
    let across = BarChart::new(&groups, &palette()).horizontal(true);
    assert_eq!(across.bar_at(area, 4, 0), Some((0, 0)));
    assert_eq!(across.bar_at(area, 4, 1), Some((0, 1)));
    let second = (0..8).find(|y| across.bar_at(area, 4, *y) == Some((1, 0)));
    assert!(second.is_some());
    let stacked = BarChart::new(&groups, &palette())
        .horizontal(true)
        .stacked(true);
    assert_eq!(stacked.bar_at(area, 2, 0), Some((0, 0)));
    let upright = BarChart::new(&groups, &palette()).y_axis(false);
    let found: Vec<_> = (0..20).filter_map(|x| upright.bar_at(area, x, 6)).collect();
    assert!(found.contains(&(0, 0)) && found.contains(&(1, 0)) && found.contains(&(1, 1)));
}

#[test]
fn a_treemap_finds_the_tile_under_a_cell() {
    let parts = [
        Tile::new(&["a1"], 3.0, Color::Red),
        Tile::new(&["a2"], 1.0, Color::Blue),
    ];
    let tiles = [
        Tile::new(&["a"], 4.0, Color::Red).parts(&parts),
        Tile::new(&["b"], 4.0, Color::Green),
    ];
    let map = Treemap::new(&tiles, &palette());
    let area = Rect::new(0, 0, 40, 10);
    assert_eq!(map.tile_at(area, 1, 1), Some((0, Some(0))));
    assert_eq!(map.tile_at(area, 39, 9), Some((1, None)));
    let seen: Vec<_> = (0..40).filter_map(|x| map.tile_at(area, x, 5)).collect();
    assert!(seen.contains(&(0, Some(1))));
}
