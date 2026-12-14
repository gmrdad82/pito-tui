use std::time::Duration;

use crate::counting::counted as allocations;
use pito_tui::hourglass::Hourglass;
use ratatui::{buffer::Buffer, layout::Rect, style::Style, widgets::Widget};

#[test]
fn drawing_allocates_nothing() {
    assert!(allocations(|| drop(std::hint::black_box(Vec::<u8>::with_capacity(8)))) > 0);
    let sizes = [(40, 12), (24, 8), (12, 3), (11, 1), (5, 2), (0, 0)];
    let mut buffers: Vec<Buffer> = sizes
        .iter()
        .map(|&(width, height)| Buffer::empty(Rect::new(0, 0, width, height)))
        .collect();
    let counted = allocations(|| {
        for frame in 0..200u64 {
            let hourglass = Hourglass::new(Duration::from_millis(frame * 50))
                .label("Loading the data, a little longer than the room")
                .hint(Some("esc stops waiting"))
                .glass(Style::new())
                .accent(Style::new())
                .muted(Style::new());
            for buffer in &mut buffers {
                let area = buffer.area;
                hourglass.render(area, buffer);
            }
        }
    });
    assert_eq!(counted, 0);
}
