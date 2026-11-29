use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use pito_tui::Palette;
use pito_tui::chart::{
    AreaChart, BarChart, Between, Group, LineChart, Series, Sparkline, Stat, Swatch, Tile, Track,
    Treemap,
};
use pito_tui::progress::Ramp;
use pito_tui::ratatui::buffer::Buffer;
use pito_tui::ratatui::layout::Rect;
use pito_tui::ratatui::style::Color;

struct Counting;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

fn note() {
    if ON.try_with(Cell::get).unwrap_or(false) {
        let _ = COUNT.try_with(|count| count.set(count.get() + 1));
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn counted(work: impl FnOnce()) -> usize {
    COUNT.with(|count| count.set(0));
    ON.with(|on| on.set(true));
    work();
    ON.with(|on| on.set(false));
    COUNT.with(Cell::get)
}

struct Data {
    spent: Vec<Option<f64>>,
    usual: Vec<Option<f64>>,
    labels: Vec<String>,
    pairs: Vec<[Option<f64>; 2]>,
}

fn data() -> Data {
    let spent: Vec<Option<f64>> = (0..30)
        .map(|i| (i != 12).then(|| 10.0 + 8.0 * (f64::from(i) / 3.0).sin()))
        .collect();
    let usual = spent.iter().map(|v| v.map(|v| v * 1.3)).collect();
    let labels = (1..=30).map(|d| format!("Nov {d}")).collect();
    let pairs = (0..5)
        .map(|i| [Some(f64::from(i) + 1.5), Some(f64::from(i % 3) * 2.25)])
        .collect();
    Data {
        spent,
        usual,
        labels,
        pairs,
    }
}

fn frame(buf: &mut Buffer, area: Rect, data: &Data, palette: &Palette) {
    let labels: [&str; 30] = std::array::from_fn(|i| data.labels[i].as_str());
    let names = ["engine", "site", "recorder", "editor", "board"];
    let groups: [Group; 5] = std::array::from_fn(|i| Group::new(names[i], &data.pairs[i]));
    let keys = [
        Swatch::new("spent").mark("━"),
        Swatch::new("usual").mark("┅").paint(Ramp::load()),
    ];
    let series = [
        Series::new(&data.spent).fill(true).end("spent"),
        Series::new(&data.usual).dashed(true).end("usual"),
    ];
    let bands = [Between::new(0, 1).above(Color::Red).below(Color::Green)];
    let money: &dyn Fn(f64, &mut dyn std::fmt::Write) -> std::fmt::Result =
        &|v, out| write!(out, "${v:.0}");
    let half = area.height / 4;
    let row = |k: u16| Rect::new(area.x, area.y + k * half, area.width, half);
    LineChart::new(&series, palette)
        .title("Spent against your usual model")
        .legend(&keys)
        .border(true)
        .bands(&bands)
        .grid(true)
        .x_labels(&labels)
        .format(money)
        .draw(buf, row(0));
    AreaChart::new(&series, palette)
        .title("Area")
        .legend(&keys)
        .border(true)
        .x_labels(&labels)
        .draw(buf, row(1));
    let (left, right) = (
        Rect {
            width: area.width / 2,
            ..row(2)
        },
        Rect {
            x: area.width / 2,
            width: area.width / 2,
            ..row(2)
        },
    );
    BarChart::new(&groups, palette)
        .keys(&keys)
        .horizontal(true)
        .values(true)
        .words(true)
        .border(true)
        .draw(buf, left);
    BarChart::new(&groups, palette)
        .keys(&keys)
        .stacked(true)
        .values(true)
        .border(true)
        .draw(buf, right);
    let parts = [
        Tile::new(&["Opus · high", "$36.60"], 3.0, Color::Rgb(200, 100, 80)),
        Tile::new(&["Opus · low", "$6"], 1.0, Color::Rgb(120, 60, 40)),
    ];
    let tiles = [
        Tile::new(&["Opus"], 4.0, Color::Rgb(200, 100, 80)).parts(&parts),
        Tile::new(&["Haiku", "$2"], 1.0, Color::Rgb(80, 200, 160)),
    ];
    let bottom = row(3);
    Treemap::new(&tiles, palette)
        .title("Per model")
        .legend(&keys)
        .border(true)
        .draw(
            buf,
            Rect {
                width: bottom.width / 2,
                ..bottom
            },
        );
    let side = Rect {
        x: bottom.width / 2,
        width: bottom.width / 2,
        height: 5,
        ..bottom
    };
    Stat::new(&["Saved this month", "Saved"], &["$128.40"], palette)
        .foot(&["vs your usual model"])
        .draw(buf, side);
    Sparkline::new(&data.spent, palette)
        .title("Load")
        .y_axis(true)
        .format(money)
        .draw(
            buf,
            Rect {
                y: side.y + 5,
                height: 2,
                ..side
            },
        );
    Track::new(16, Some(9), palette).draw(
        buf,
        Rect {
            y: side.y + 7,
            height: 1,
            ..side
        },
    );
}

#[test]
fn a_steady_chart_frame_allocates_nothing() {
    let data = data();
    let palette = Palette::new(Color::Rgb(0x5b, 0x8c, 0xff));
    for (width, height) in [(40, 40), (120, 48), (300, 90)] {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        frame(&mut buf, area, &data, &palette);
        let allocations = counted(|| {
            for _ in 0..3 {
                buf.reset();
                frame(&mut buf, area, &data, &palette);
            }
        });
        assert_eq!(allocations, 0, "{width}x{height}");
    }
}
