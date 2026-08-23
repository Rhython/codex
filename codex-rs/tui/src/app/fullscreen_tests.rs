use super::*;
use crossterm::event::KeyEvent;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;

#[test]
fn keyboard_and_mouse_scrolling_control_follow_state() {
    let mut state = FullscreenState {
        last_content_height: 100,
        last_viewport_height: 20,
        ..FullscreenState::default()
    };

    assert!(state.handle_key_event(KeyEvent::from(KeyCode::PageUp)));
    assert_eq!(state.scroll_top, Some(61));

    assert!(state.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    }));
    assert_eq!(state.scroll_top, Some(64));

    assert!(!state.handle_mouse_event(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: 0,
        modifiers: KeyModifiers::NONE,
    }));

    assert!(state.handle_key_event(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL,)));
    assert_eq!(state.scroll_top, None);
}

#[test]
fn new_rows_do_not_move_a_scrolled_viewport() {
    let mut state = FullscreenState {
        scroll_top: Some(12),
        last_content_height: 40,
        last_viewport_height: 10,
        ..FullscreenState::default()
    };

    assert_eq!(
        state.update_layout(/*content_height*/ 47, /*viewport_height*/ 10),
        12
    );
    assert_eq!(state.unseen_rows, 7);
}

#[tokio::test]
async fn fullscreen_chat_snapshot() {
    let mut app = super::super::test_support::make_test_app().await;
    app.config.tui_render_mode = codex_protocol::config_types::TuiRenderMode::Fullscreen;
    app.transcript_cells = vec![
        Arc::new(history_cell::PlainHistoryCell::new(vec![Line::from(
            "Session header",
        )])),
        Arc::new(history_cell::PlainHistoryCell::new(vec![Line::from(
            "User: Please inspect the renderer.",
        )])),
        Arc::new(history_cell::PlainHistoryCell::new(vec![Line::from(
            "Assistant: The transcript remains above the fixed composer.",
        )])),
    ];
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 24,
    );
    let mut buffer = Buffer::empty(area);
    app.render_fullscreen_chat_content(area, &mut buffer);
    let rendered = buffer
        .content()
        .chunks(usize::from(area.width))
        .map(|row| {
            row.iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n");

    insta::assert_snapshot!("fullscreen_chat", rendered);
}
