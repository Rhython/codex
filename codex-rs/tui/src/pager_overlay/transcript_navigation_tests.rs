use std::sync::Arc;

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyModifiers;
use pretty_assertions::assert_eq;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::PromptDirection;
use super::TranscriptOverlay;
use crate::history_cell::HistoryCell;
use crate::history_cell::PlainHistoryCell;
use crate::history_cell::UserHistoryCell;
use crate::keymap::RuntimeKeymap;

fn user(message: &str) -> Arc<dyn HistoryCell> {
    Arc::new(UserHistoryCell {
        spoken: false,
        message: message.to_string(),
        text_elements: Vec::new(),
        local_image_paths: Vec::new(),
        remote_image_urls: Vec::new(),
    })
}

fn activity(lines: usize) -> Arc<dyn HistoryCell> {
    Arc::new(PlainHistoryCell::new(
        (0..lines)
            .map(|index| Line::from(format!("activity {index}")))
            .collect(),
    ))
}

#[test]
fn prompt_navigation_uses_wrapped_prompt_positions_without_wrapping_at_edges() {
    let mut overlay = TranscriptOverlay::new(
        vec![
            user("first"),
            activity(6),
            user("second"),
            activity(6),
            user("third"),
        ],
        RuntimeKeymap::defaults().pager,
    );
    let area = Rect::new(0, 0, 24, 8);
    overlay.view.scroll_offset = usize::MAX;

    assert!(overlay.jump_prompt(PromptDirection::Previous, area));
    let third_prompt_top = overlay.view.scroll_offset;
    assert!(overlay.jump_prompt(PromptDirection::Previous, area));
    let second_prompt_top = overlay.view.scroll_offset;
    assert!(second_prompt_top < third_prompt_top);
    assert!(overlay.jump_prompt(PromptDirection::Previous, area));
    assert_eq!(overlay.view.scroll_offset, 0);
    assert!(!overlay.jump_prompt(PromptDirection::Previous, area));

    assert!(overlay.jump_prompt(PromptDirection::Next, area));
    assert_eq!(overlay.view.scroll_offset, second_prompt_top);
    assert!(overlay.jump_prompt(PromptDirection::Next, area));
    assert_eq!(overlay.view.scroll_offset, third_prompt_top);
    assert!(!overlay.jump_prompt(PromptDirection::Next, area));
}

#[test]
fn default_review_escape_bindings_are_exposed_only_for_transcript_routing() {
    let overlay = TranscriptOverlay::new(vec![user("prompt")], RuntimeKeymap::defaults().pager);

    assert!(
        overlay.requests_native_scrollback(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE,))
    );
    assert!(
        overlay.requests_external_editor(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE,))
    );
}
