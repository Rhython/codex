use std::io;

use crossterm::cursor::MoveTo;
use crossterm::style::Print;
use pretty_assertions::assert_eq;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;

use super::finish_synchronized_update;
use crate::custom_terminal::Terminal as CustomTerminal;
use crate::test_backend::VT100Backend;

#[test]
fn synchronized_update_failure_forces_next_frame_to_repaint() {
    let width = 8;
    let height = 2;
    let area = Rect::new(0, 0, width, height);
    let backend = VT100Backend::new(width, height);
    let mut terminal = CustomTerminal::with_options(backend).expect("terminal");
    terminal.set_viewport_area(area);
    terminal
        .draw(|frame| Paragraph::new("stable").render(area, frame.buffer_mut()))
        .expect("initial draw");
    ratatui::crossterm::execute!(terminal.backend_mut(), MoveTo(0, 0), Print("stale!"))
        .expect("out-of-band terminal write");
    assert!(
        terminal
            .backend()
            .vt100()
            .screen()
            .contents()
            .starts_with("stale!")
    );

    let error = finish_synchronized_update(
        &mut terminal,
        Err::<(), _>(io::Error::other("end synchronized update failed")),
    )
    .expect_err("outer synchronized update should fail");
    assert_eq!(error.to_string(), "end synchronized update failed");

    terminal
        .draw(|frame| Paragraph::new("stable").render(area, frame.buffer_mut()))
        .expect("recovery draw");
    assert!(
        terminal
            .backend()
            .vt100()
            .screen()
            .contents()
            .starts_with("stable")
    );
}
