use super::*;
use crate::app::fullscreen::FullscreenTranscriptPoint;
use crate::app::fullscreen::FullscreenTranscriptSelection;
use crate::app::fullscreen_mouse::MouseAction;
use crate::app::fullscreen_mouse::MouseHitMap;
use crate::app::fullscreen_output_blocks::GlobalFoldMode;
use crate::history_cell::*;
use codex_protocol::ThreadId;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseButton;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Position;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::style::Stylize;
use ratatui::text::Line;
use std::sync::Arc;

fn render(app: &mut App) -> Buffer {
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 40, /*height*/ 12,
    );
    let mut buf = Buffer::empty(area);
    let mut map = MouseHitMap::new(app.fullscreen.next_frame_id(), area.as_size());
    let rendered = app.render_fullscreen_chat_content(area, &mut buf, &mut map);
    app.fullscreen.transcript_snapshot = Some(rendered.transcript_snapshot);
    app.fullscreen.rendered_output_blocks = rendered.rendered_output_blocks;
    app.fullscreen.composer_snapshot = rendered.composer_snapshot;
    app.fullscreen.present_hit_map(map);
    buf
}

fn mouse(app: &mut App, kind: MouseEventKind, position: Position) {
    app.handle_fullscreen_mouse_event(MouseEvent {
        kind,
        column: position.x,
        row: position.y,
        modifiers: KeyModifiers::NONE,
    });
}

#[tokio::test]
async fn wheel_drag_selects_and_copies_across_viewports_in_both_directions() {
    for direction in [MouseEventKind::ScrollDown, MouseEventKind::ScrollUp] {
        let mut app = crate::app::test_support::make_test_app().await;
        app.config.tui_scroll_acceleration = false;
        let rows = (0..80)
            .map(|row| format!("row {row:02}"))
            .collect::<Vec<_>>();
        app.transcript_cells = vec![Arc::new(PlainHistoryCell::new(
            rows.iter().cloned().map(Line::from).collect(),
        ))];
        render(&mut app);
        if direction == MouseEventKind::ScrollDown {
            app.fullscreen.viewports.jump_top(/*thread_id*/ None);
            render(&mut app);
        }
        let snapshot = app.fullscreen.transcript_snapshot.as_ref().unwrap();
        let position = Position::new(/*x*/ 0, snapshot.area.y + 2);
        let anchor_row = snapshot.scroll_top + 2;
        app.fullscreen.selection = Some(FullscreenTranscriptSelection {
            anchor: FullscreenTranscriptPoint { row: 0, column: 0 },
            focus: FullscreenTranscriptPoint { row: 1, column: 1 },
        });
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), position);
        // Wheel alone must begin selection, even before the first mouse-motion event.
        for _ in 0..8 {
            mouse(&mut app, direction, position);
            render(&mut app);
        }
        let selection = app.fullscreen.selection.unwrap();
        assert_eq!(
            selection.anchor,
            FullscreenTranscriptPoint {
                row: anchor_row,
                column: 0
            }
        );
        assert!(selection.anchor.row.abs_diff(selection.focus.row) > 12);
        let focus = Position::new(/*x*/ 5, position.y);
        mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), focus);
        let selected = render(&mut app);
        assert!(
            selected[(focus.x, focus.y)]
                .modifier
                .contains(Modifier::REVERSED)
        );
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), focus);
        let selection = app.fullscreen.selection.unwrap();
        let (start, end) = selection.ordered();
        let expected = rows[start.row..=end.row]
            .iter()
            .enumerate()
            .map(|(offset, line)| {
                let first = if offset == 0 {
                    usize::from(start.column)
                } else {
                    0
                };
                let last = if start.row + offset == end.row {
                    usize::from(end.column) + 1
                } else {
                    line.len()
                };
                line[first..last].to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(app.selected_fullscreen_text(), Some(expected));
        assert_eq!(app.fullscreen.mouse.pressed_action(), None);
        let released_focus = selection.focus;
        mouse(&mut app, direction, focus);
        render(&mut app);
        assert_eq!(app.fullscreen.selection.unwrap().focus, released_focus);
    }
}

#[tokio::test]
async fn wheel_drag_survives_leaving_an_expanded_output_block() {
    let mut app = crate::app::test_support::make_test_app().await;
    let thread = ThreadId::new();
    app.primary_thread_id = Some(thread);
    app.active_thread_id = Some(thread);
    app.fullscreen
        .output_blocks
        .set_global_mode(thread, GlobalFoldMode::Expanded);
    app.transcript_cells = vec![
        Arc::new(StructuredOutputHistoryCell::new(
            vec![],
            vec!["output text".into()],
            "Output",
            FullscreenOutputBlockMeta::new(
                OutputBlockKey::new(OutputBlockKind::Tool, "source"),
                OutputBlockLifecycle::Succeeded,
                /*available_body_lines*/ 1,
                /*permanently_omitted_lines*/ 0,
                /*user_initiated*/ false,
            ),
        )),
        Arc::new(PlainHistoryCell::new(
            (0..80)
                .map(|row| Line::from(format!("following row {row}")))
                .collect(),
        )),
    ];
    render(&mut app);
    app.fullscreen.viewports.jump_top(Some(thread));
    render(&mut app);
    let position = Position::new(/*x*/ 2, /*y*/ 1);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), position);
    assert!(matches!(
        app.fullscreen.mouse.pressed_action(),
        Some(MouseAction::ToggleOutputBlock(_))
    ));
    // Captured selection keeps scrolling the transcript over the composer and footer.
    let outside = Position::new(/*x*/ 2, /*y*/ 11);
    mouse(&mut app, MouseEventKind::ScrollDown, outside);
    render(&mut app);
    mouse(&mut app, MouseEventKind::ScrollDown, outside);
    render(&mut app);
    assert_eq!(
        app.fullscreen.mouse.pressed_action(),
        Some(&MouseAction::BeginTextSelection)
    );
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), outside);
    assert!(
        app.selected_fullscreen_text()
            .unwrap()
            .contains("following row")
    );
}

#[tokio::test]
async fn diff_backgrounds_fill_rows_and_survive_expansion_and_selection() {
    let mut app = crate::app::test_support::make_test_app().await;
    let thread = ThreadId::new();
    app.primary_thread_id = Some(thread);
    app.active_thread_id = Some(thread);
    app.fullscreen
        .output_blocks
        .set_global_mode(thread, GlobalFoldMode::Expanded);
    let removed = crate::terminal_palette::indexed_color(/*index*/ 52);
    let added = crate::terminal_palette::indexed_color(/*index*/ 22);
    let lines = vec![
        Line::from(vec!["  7 - ".dim(), "removed text".red()]).style(Style::default().bg(removed)),
        Line::from(vec![
            "  8 + ".dim(),
            "新增内容和一段需要换行的文字abcdefghijklmnopqrstuvwxyz".green(),
        ])
        .style(Style::default().bg(added)),
        Line::from("  9   context"),
    ];
    app.transcript_cells = vec![Arc::new(StructuredOutputHistoryCell::new(
        vec![],
        lines.clone(),
        "Edited file.rs",
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Edit, "edit"),
            OutputBlockLifecycle::Succeeded,
            lines.len(),
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        ),
    ))];
    let buf = render(&mut app);
    let snapshot = app.fullscreen.transcript_snapshot.as_ref().unwrap();
    let expected =
        crate::history_cell::wrap_output_lines(lines, snapshot.area.width).collect::<Vec<_>>();
    for (row, line) in expected.iter().enumerate() {
        let bg = line.style.bg.unwrap_or(Color::Reset);
        assert_eq!(
            (0..40)
                .map(|x| buf[(x, row as u16 + 1)].bg)
                .collect::<Vec<_>>(),
            vec![bg; 40]
        );
    }
    let mut transcript = Buffer::empty(Rect::new(
        /*x*/ 0,
        /*y*/ 0,
        /*width*/ 40,
        expected.len() as u16 + 1,
    ));
    for y in 0..transcript.area.height {
        for x in 0..transcript.area.width {
            transcript[(x, y)] = buf[(x, y)].clone();
        }
    }
    insta::assert_debug_snapshot!("fullscreen_diff_backgrounds", transcript);
    app.fullscreen.selection = Some(FullscreenTranscriptSelection {
        anchor: FullscreenTranscriptPoint { row: 1, column: 2 },
        focus: FullscreenTranscriptPoint { row: 2, column: 12 },
    });
    let selected = render(&mut app);
    assert!(selected[(2, 1)].modifier.contains(Modifier::REVERSED));
    assert_eq!(selected[(2, 1)].bg, removed);
    assert_eq!(selected[(12, 2)].bg, added);
    app.fullscreen.clear_selection();
    app.transcript_cells = vec![Arc::new(PlainHistoryCell::new(expected.clone()))];
    app.fullscreen.invalidate_transcript_layout();
    let ordinary = render(&mut app);
    for (row, line) in expected.iter().enumerate() {
        let bg = line.style.bg.unwrap_or(Color::Reset);
        assert_eq!(
            (0..40)
                .map(|x| ordinary[(x, row as u16)].bg)
                .collect::<Vec<_>>(),
            vec![bg; 40]
        );
    }
}
