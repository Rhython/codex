use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc::unbounded_channel;

use super::*;

fn composer() -> ChatComposer {
    let (tx, _rx) = unbounded_channel();
    ChatComposer::new(
        /*has_input_focus*/ true,
        AppEventSender::new(tx),
        /*enhanced_keys_supported*/ false,
        "Ask Codex".to_string(),
        /*disable_paste_burst*/ false,
    )
}

#[test]
fn rendered_command_row_click_reuses_enter_dispatch() {
    let mut composer = composer();
    composer.insert_str("/tu");
    let width = 72;
    let area = Rect::new(
        /*x*/ 0,
        /*y*/ 0,
        width,
        composer.desired_height(/*width*/ width),
    );
    let mut buf = Buffer::empty(area);
    composer.render_with_mask(area, &mut buf, /*mask_char*/ None);
    let rows = composer.fullscreen_popup_rows();

    assert_eq!(rows.len(), 1);
    assert!(matches!(
        composer.activate_fullscreen_popup_item(rows[0].item_id.as_str()),
        Some(InputResult::Command(SlashCommand::Tui))
    ));
    assert!(!composer.popup_active());
    assert_eq!(
        composer.activate_fullscreen_popup_item(rows[0].item_id.as_str()),
        None
    );
}

#[test]
fn rendered_tui_argument_row_click_reuses_enter_dispatch() {
    let mut composer = composer();
    composer.insert_str("/tui ");
    let width = 72;
    let area = Rect::new(
        /*x*/ 0,
        /*y*/ 0,
        width,
        composer.desired_height(/*width*/ width),
    );
    let mut buf = Buffer::empty(area);
    composer.render_with_mask(area, &mut buf, /*mask_char*/ None);
    let rows = composer.fullscreen_popup_rows();

    assert_eq!(rows.len(), 2);
    assert!(matches!(
        composer.activate_fullscreen_popup_item(rows[1].item_id.as_str()),
        Some(InputResult::CommandWithArgs(
            SlashCommand::Tui,
            args,
            elements,
        )) if args == "fullscreen" && elements.is_empty()
    ));
    assert_eq!(composer.draft.textarea.text(), "/tui fullscreen");
}

#[test]
fn popup_wheel_changes_keyboard_selection_state() {
    let mut composer = composer();
    composer.insert_str("/");
    let ActivePopup::Command(popup) = &composer.popups.active else {
        panic!("expected command popup");
    };
    let before = popup.selected_item();

    assert!(composer.scroll_fullscreen_popup(FullscreenPopupScrollDirection::Down));
    let ActivePopup::Command(popup) = &composer.popups.active else {
        panic!("expected command popup");
    };
    assert_ne!(popup.selected_item(), before);
}
