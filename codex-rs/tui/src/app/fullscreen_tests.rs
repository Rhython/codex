use super::*;
use crossterm::event::KeyModifiers;
use crossterm::event::MouseEvent;
use crossterm::event::MouseEventKind;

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
    let mut hit_map = MouseHitMap::new(/*frame_id*/ 1, area.as_size());
    app.render_fullscreen_chat_content(area, &mut buffer, &mut hit_map);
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

#[tokio::test]
async fn fullscreen_folded_output_and_agent_strip_snapshot() {
    let mut app = super::super::test_support::make_test_app().await;
    app.config.tui_render_mode = codex_protocol::config_types::TuiRenderMode::Fullscreen;
    let main_thread_id = ThreadId::new();
    let agent_thread_id = ThreadId::new();
    app.primary_thread_id = Some(main_thread_id);
    app.active_thread_id = Some(main_thread_id);
    app.agent_navigation.upsert(
        main_thread_id,
        /*agent_nickname*/ None,
        /*agent_role*/ None,
        /*is_closed*/ false,
    );
    app.agent_navigation.upsert(
        agent_thread_id,
        Some("Robie".to_string()),
        Some("explorer".to_string()),
        /*is_closed*/ false,
    );
    app.agent_navigation.mark_running(agent_thread_id);
    let output = crate::history_cell::StructuredOutputHistoryCell::new(
        vec![Line::from("legacy inline output")],
        vec![
            Line::from("rg -n MouseEvent tui/src"),
            Line::from("tui/src/app.rs: MouseEvent"),
            Line::from("tui/src/tui.rs: MouseEvent"),
        ],
        "Ran 1 command · 2 matches",
        crate::history_cell::FullscreenOutputBlockMeta::new(
            crate::history_cell::OutputBlockKey::new(
                crate::history_cell::OutputBlockKind::Exec,
                "call-1",
            ),
            crate::history_cell::OutputBlockLifecycle::Succeeded,
            /*available_body_lines*/ 3,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        ),
    );
    app.transcript_cells = vec![
        Arc::new(history_cell::PlainHistoryCell::new(vec![Line::from(
            "User: inspect fullscreen output",
        )])),
        Arc::new(output),
        Arc::new(history_cell::PlainHistoryCell::new(vec![Line::from(
            "Assistant: finished",
        )])),
    ];
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 18,
    );
    let mut buffer = Buffer::empty(area);
    let mut hit_map = MouseHitMap::new(/*frame_id*/ 1, area.as_size());
    app.render_fullscreen_chat_content(area, &mut buffer, &mut hit_map);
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

    insta::assert_snapshot!("fullscreen_folded_output_with_agent_strip", rendered);
    assert!(hit_map.regions().iter().any(|region| {
        matches!(
            region.action.as_ref(),
            Some(MouseAction::ToggleOutputBlock(_))
        )
    }));
    assert!(hit_map.regions().iter().any(|region| {
        matches!(
            region.action.as_ref(),
            Some(MouseAction::SelectAgentThread(thread_id)) if *thread_id == agent_thread_id
        )
    }));
}

#[tokio::test]
async fn stable_fullscreen_transcript_reuses_layout_until_history_changes() {
    let mut app = super::super::test_support::make_test_app().await;
    app.config.tui_render_mode = codex_protocol::config_types::TuiRenderMode::Fullscreen;
    app.transcript_cells = vec![Arc::new(history_cell::PlainHistoryCell::new(vec![
        Line::from("cached transcript"),
    ]))];
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 24,
    );

    let mut first_buffer = Buffer::empty(area);
    let mut first_hit_map = MouseHitMap::new(/*frame_id*/ 1, area.as_size());
    app.render_fullscreen_chat_content(area, &mut first_buffer, &mut first_hit_map);
    let first_layout = app
        .fullscreen
        .transcript_layout_cache
        .as_ref()
        .expect("stable transcript should be cached")
        .1
        .clone();

    let mut second_buffer = Buffer::empty(area);
    let mut second_hit_map = MouseHitMap::new(/*frame_id*/ 2, area.as_size());
    app.render_fullscreen_chat_content(area, &mut second_buffer, &mut second_hit_map);
    let second_layout = app
        .fullscreen
        .transcript_layout_cache
        .as_ref()
        .expect("stable transcript cache should remain populated")
        .1
        .clone();
    assert!(Arc::ptr_eq(&first_layout, &second_layout));
    assert_eq!(first_buffer, second_buffer);

    app.push_transcript_cell(Arc::new(history_cell::PlainHistoryCell::new(vec![
        Line::from("new transcript item"),
    ])));
    assert!(app.fullscreen.transcript_layout_cache.is_none());
}

#[tokio::test]
async fn unchanged_fullscreen_mouse_events_do_not_request_redraw() {
    let mut app = super::super::test_support::make_test_app().await;
    app.config.tui_render_mode = codex_protocol::config_types::TuiRenderMode::Fullscreen;
    app.transcript_cells = vec![Arc::new(history_cell::PlainHistoryCell::new(vec![
        Line::from("short transcript"),
    ]))];
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 24,
    );
    let mut buffer = Buffer::empty(area);
    let mut hit_map = MouseHitMap::new(/*frame_id*/ 1, area.as_size());
    app.render_fullscreen_chat_content(area, &mut buffer, &mut hit_map);
    app.fullscreen.present_hit_map(hit_map);
    let mouse = |kind| MouseEvent {
        kind,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    };

    assert_eq!(
        (
            app.handle_fullscreen_mouse_event(mouse(MouseEventKind::Moved)),
            app.handle_fullscreen_mouse_event(mouse(MouseEventKind::Moved)),
            app.handle_fullscreen_mouse_event(mouse(MouseEventKind::ScrollDown)),
        ),
        (true, false, false)
    );
}

#[test]
fn fullscreen_wheel_acceleration_ramps_without_a_second_event_jump() {
    let mut state = FullscreenState::default();
    let start = Instant::now();
    let rows = (0..6)
        .map(|step| {
            state.wheel_rows_at(
                MouseWheelDirection::Down,
                /*base_speed*/ 3.0,
                /*acceleration_enabled*/ true,
                start + Duration::from_millis(step * 50),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(rows, vec![3, 3, 5, 5, 6, 6]);
    assert_eq!(
        state.wheel_rows_at(
            MouseWheelDirection::Up,
            /*base_speed*/ 3.0,
            /*acceleration_enabled*/ true,
            start + Duration::from_millis(300),
        ),
        3
    );
}

#[test]
fn fullscreen_link_policy_rejects_network_and_unsafe_schemes() {
    assert_eq!(
        safe_link_mouse_action("https://example.com/docs"),
        Some(MouseAction::ActivateLink(
            "https://example.com/docs".to_string()
        ))
    );
    assert_eq!(
        safe_link_mouse_action("file:///C:/project/src/main.rs"),
        Some(MouseAction::OpenFilePath(
            "file:///C:/project/src/main.rs".to_string()
        ))
    );
    assert_eq!(
        safe_link_mouse_action("file://server/share/secret.txt"),
        None
    );
    assert_eq!(safe_link_mouse_action("javascript:alert(1)"), None);
}

#[test]
fn fullscreen_selection_copies_only_visible_projection() {
    let snapshot = FullscreenTranscriptSnapshot {
        area: Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 20, /*height*/ 2,
        ),
        scroll_top: 4,
        lines: vec!["alpha beta".to_string(), "gamma".to_string()],
    };
    let selection = FullscreenTranscriptSelection {
        anchor: FullscreenTranscriptPoint { row: 4, column: 6 },
        focus: FullscreenTranscriptPoint { row: 5, column: 2 },
    };

    assert_eq!(
        snapshot.selected_text(selection),
        Some("beta\ngam".to_string())
    );
}

#[test]
fn fullscreen_selection_uses_display_columns_for_wide_graphemes() {
    let snapshot = FullscreenTranscriptSnapshot {
        area: Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 20, /*height*/ 1,
        ),
        scroll_top: 0,
        lines: vec!["a界b".to_string()],
    };
    let selection = FullscreenTranscriptSelection {
        anchor: FullscreenTranscriptPoint { row: 0, column: 1 },
        focus: FullscreenTranscriptPoint { row: 0, column: 2 },
    };

    assert_eq!(snapshot.selected_text(selection), Some("界".to_string()));
    assert_eq!(
        word_display_range("alpha 界_beta!", /*column*/ 7),
        Some((6, 12))
    );
}

#[test]
fn failed_fullscreen_rollback_keeps_mode_aligned_with_terminal_ownership() {
    assert_eq!(
        [
            rollback_render_mode(/*alt_screen_active*/ false),
            rollback_render_mode(/*alt_screen_active*/ true)
        ],
        [
            codex_protocol::config_types::TuiRenderMode::Inline,
            codex_protocol::config_types::TuiRenderMode::Fullscreen,
        ]
    );
}

#[test]
fn scrollbar_drag_maps_track_position_to_content_top() {
    let scrollbar = FullscreenScrollbar {
        track: Rect::new(
            /*x*/ 79, /*y*/ 0, /*width*/ 1, /*height*/ 10,
        ),
        thumb: Rect::new(
            /*x*/ 79, /*y*/ 0, /*width*/ 1, /*height*/ 2,
        ),
        content_height: 50,
        viewport_height: 10,
    };

    assert_eq!(scrollbar.top_for_position(/*row*/ 0), 0);
    assert_eq!(scrollbar.top_for_position(/*row*/ 9), 40);
}
