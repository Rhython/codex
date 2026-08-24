use super::*;
use pretty_assertions::assert_eq;

fn thread_id(value: u128) -> ThreadId {
    ThreadId::from_u128(value)
}

fn source(
    value: u128,
    label: &str,
    status: AgentStripStatus,
    is_primary: bool,
    is_displayed: bool,
) -> AgentStripSource {
    AgentStripSource {
        thread_id: thread_id(value),
        agent_nickname: Some(label.to_string()),
        agent_role: None,
        agent_path: None,
        status,
        is_displayed,
        is_primary,
    }
}

fn model() -> AgentStripModel {
    AgentStripModel::from_sources(vec![
        source(
            /*value*/ 1,
            "Main",
            AgentStripStatus::Waiting,
            /*is_primary*/ true,
            /*is_displayed*/ true,
        ),
        source(
            /*value*/ 2,
            "explorer",
            AgentStripStatus::Running,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 3,
            "tests",
            AgentStripStatus::Waiting,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 4,
            "reviewer",
            AgentStripStatus::NeedsAttention,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 5,
            "fixer",
            AgentStripStatus::Failed,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
    ])
}

fn rendered(layout: &AgentStripLayout) -> String {
    let mut buffer = Buffer::empty(layout.area);
    layout.render(&mut buffer);
    buffer
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[test]
fn model_filters_inactive_threads_and_hoists_main_without_reordering_agents() {
    let main = source(
        /*value*/ 1,
        "main",
        AgentStripStatus::Waiting,
        /*is_primary*/ true,
        /*is_displayed*/ false,
    );
    let running = source(
        /*value*/ 2,
        "running",
        AgentStripStatus::Running,
        /*is_primary*/ false,
        /*is_displayed*/ false,
    );
    let stopped = source(
        /*value*/ 3,
        "stopped",
        AgentStripStatus::Stopped,
        /*is_primary*/ false,
        /*is_displayed*/ false,
    );
    let displayed_closed = source(
        /*value*/ 4,
        "closed",
        AgentStripStatus::Closed,
        /*is_primary*/ false,
        /*is_displayed*/ true,
    );
    let duplicate_running = source(
        /*value*/ 2,
        "updated",
        AgentStripStatus::Running,
        /*is_primary*/ false,
        /*is_displayed*/ false,
    );

    let model = AgentStripModel::from_sources(vec![
        running.clone(),
        stopped,
        main.clone(),
        displayed_closed.clone(),
        duplicate_running,
    ]);

    assert_eq!(
        model.items(),
        &[
            AgentStripItem {
                thread_id: main.thread_id,
                label: "Main".to_string(),
                compact_label: "Main".to_string(),
                status: AgentStripStatus::Waiting,
                is_displayed: false,
                is_primary: true,
            },
            AgentStripItem {
                thread_id: running.thread_id,
                label: "running".to_string(),
                compact_label: "running".to_string(),
                status: AgentStripStatus::Running,
                is_displayed: false,
                is_primary: false,
            },
            AgentStripItem {
                thread_id: displayed_closed.thread_id,
                label: "closed".to_string(),
                compact_label: "closed".to_string(),
                status: AgentStripStatus::Closed,
                is_displayed: true,
                is_primary: false,
            },
        ]
    );
}

#[test]
fn labels_prefer_path_tail_then_nickname_role_and_stable_fallback() {
    let model = AgentStripModel::from_sources(vec![
        AgentStripSource {
            thread_id: thread_id(/*value*/ 1),
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            status: AgentStripStatus::Waiting,
            is_displayed: true,
            is_primary: true,
        },
        AgentStripSource {
            thread_id: thread_id(/*value*/ 2),
            agent_nickname: Some("ignored nickname".to_string()),
            agent_role: Some("explorer".to_string()),
            agent_path: Some("/root/researcher".to_string()),
            status: AgentStripStatus::Running,
            is_displayed: false,
            is_primary: false,
        },
        AgentStripSource {
            thread_id: thread_id(/*value*/ 3),
            agent_nickname: Some("  Ada\nLovelace ".to_string()),
            agent_role: Some(" reviewer ".to_string()),
            agent_path: None,
            status: AgentStripStatus::Running,
            is_displayed: false,
            is_primary: false,
        },
        AgentStripSource {
            thread_id: thread_id(/*value*/ 4),
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            status: AgentStripStatus::Running,
            is_displayed: false,
            is_primary: false,
        },
    ]);

    assert_eq!(
        model
            .items()
            .iter()
            .map(|item| (item.label.clone(), item.compact_label.clone()))
            .collect::<Vec<_>>(),
        vec![
            ("Main".to_string(), "Main".to_string()),
            (
                "researcher [explorer]".to_string(),
                "researcher".to_string()
            ),
            (
                "Ada Lovelace [reviewer]".to_string(),
                "Ada Lovelace".to_string()
            ),
            ("Agent 3".to_string(), "Agent 3".to_string()),
        ]
    );
}

#[test]
fn only_main_does_not_consume_a_bottom_surface_row() {
    let model = AgentStripModel::from_sources(vec![source(
        /*value*/ 1,
        "Main",
        AgentStripStatus::Running,
        /*is_primary*/ true,
        /*is_displayed*/ true,
    )]);

    assert!(!model.is_visible());
    assert!(
        layout_agent_strip(
            &model,
            Rect::new(
                /*x*/ 0, /*y*/ 0, /*width*/ 80, /*height*/ 1
            ),
            AgentStripVisualState::default(),
        )
        .is_none()
    );
}

#[test]
fn wide_strip_snapshot_and_hit_regions_match_rendered_items() {
    let layout = layout_agent_strip(
        &model(),
        Rect::new(
            /*x*/ 3, /*y*/ 7, /*width*/ 76, /*height*/ 1,
        ),
        AgentStripVisualState::default(),
    )
    .expect("visible strip");

    insta::assert_snapshot!(rendered(&layout), @"Agents  [◌ Main]  ● explorer  ! reviewer  × fixer");
    assert_eq!(layout.mode(), AgentStripLayoutMode::Full);
    assert_eq!(layout.hidden_count(), 0);
    assert_eq!(
        layout.visible_thread_ids(),
        &[
            thread_id(/*value*/ 1),
            thread_id(/*value*/ 2),
            thread_id(/*value*/ 4),
            thread_id(/*value*/ 5),
        ]
    );
    assert_eq!(
        layout
            .hit_regions()
            .iter()
            .map(|region| region.rect)
            .collect::<Vec<_>>(),
        vec![
            Rect::new(
                /*x*/ 11, /*y*/ 7, /*width*/ 8, /*height*/ 1
            ),
            Rect::new(
                /*x*/ 21, /*y*/ 7, /*width*/ 10, /*height*/ 1
            ),
            Rect::new(
                /*x*/ 33, /*y*/ 7, /*width*/ 10, /*height*/ 1
            ),
            Rect::new(
                /*x*/ 45, /*y*/ 7, /*width*/ 7, /*height*/ 1
            ),
        ]
    );
}

#[test]
fn overflow_keeps_main_displayed_and_attention_before_running_agents() {
    let model = AgentStripModel::from_sources(vec![
        source(
            /*value*/ 1,
            "Main",
            AgentStripStatus::Waiting,
            /*is_primary*/ true,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 2,
            "one",
            AgentStripStatus::Running,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 3,
            "shown",
            AgentStripStatus::Stopped,
            /*is_primary*/ false,
            /*is_displayed*/ true,
        ),
        source(
            /*value*/ 4,
            "help",
            AgentStripStatus::NeedsAttention,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 5,
            "two",
            AgentStripStatus::Running,
            /*is_primary*/ false,
            /*is_displayed*/ false,
        ),
    ]);
    let layout = layout_agent_strip(
        &model,
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 42, /*height*/ 1,
        ),
        AgentStripVisualState::default(),
    )
    .expect("visible strip");

    insta::assert_snapshot!(rendered(&layout), @"Agents  ◌ Main  [○ shown]  ! help  +2");
    assert_eq!(layout.mode(), AgentStripLayoutMode::Overflow);
    assert_eq!(layout.hidden_count(), 2);
    assert_eq!(
        layout.visible_thread_ids(),
        &[
            thread_id(/*value*/ 1),
            thread_id(/*value*/ 3),
            thread_id(/*value*/ 4),
        ]
    );
    assert_eq!(
        layout
            .hit_regions()
            .last()
            .and_then(|region| region.action.as_ref()),
        Some(&MouseAction::OpenAgentPicker)
    );
}

#[test]
fn extreme_width_uses_grapheme_safe_clickable_summary() {
    let model = AgentStripModel::from_sources(vec![
        source(
            /*value*/ 1,
            "Main",
            AgentStripStatus::Waiting,
            /*is_primary*/ true,
            /*is_displayed*/ false,
        ),
        source(
            /*value*/ 2,
            "研究员",
            AgentStripStatus::NeedsAttention,
            /*is_primary*/ false,
            /*is_displayed*/ true,
        ),
    ]);
    let layout = layout_agent_strip(
        &model,
        Rect::new(
            /*x*/ 5, /*y*/ 9, /*width*/ 12, /*height*/ 1,
        ),
        AgentStripVisualState::default(),
    )
    .expect("summary");

    assert_eq!(layout.mode(), AgentStripLayoutMode::Summary);
    assert_eq!(rendered(&layout), "Agents 1 · …");
    assert_eq!(
        layout.hit_regions()[0].rect,
        Rect::new(
            /*x*/ 5, /*y*/ 9, /*width*/ 12, /*height*/ 1
        )
    );
}

#[test]
fn compact_tier_drops_roles_before_hiding_items() {
    let model = AgentStripModel::from_sources(vec![
        source(
            /*value*/ 1,
            "Main",
            AgentStripStatus::Waiting,
            /*is_primary*/ true,
            /*is_displayed*/ true,
        ),
        AgentStripSource {
            thread_id: thread_id(/*value*/ 2),
            agent_nickname: Some("Ada".to_string()),
            agent_role: Some("long-reviewer-role".to_string()),
            agent_path: None,
            status: AgentStripStatus::Running,
            is_displayed: false,
            is_primary: false,
        },
    ]);
    let layout = layout_agent_strip(
        &model,
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 25, /*height*/ 1,
        ),
        AgentStripVisualState::default(),
    )
    .expect("compact strip");

    assert_eq!(layout.mode(), AgentStripLayoutMode::Compact);
    assert_eq!(rendered(&layout), "Agents  [◌ Main]  ● Ada");
}

#[test]
fn navigation_adapter_distinguishes_waiting_stopped_and_closed() {
    let mut navigation = AgentNavigationState::default();
    let main = thread_id(/*value*/ 1);
    let running = thread_id(/*value*/ 2);
    let stopped = thread_id(/*value*/ 3);
    let closed = thread_id(/*value*/ 4);
    for thread_id in [main, running, stopped, closed] {
        navigation.upsert(
            thread_id,
            /*agent_nickname*/ Some(format!("agent-{thread_id}")),
            /*agent_role*/ None,
            /*is_closed*/ false,
        );
    }
    navigation.mark_running(running);
    navigation.mark_stopped(stopped);
    navigation.mark_closed(closed);

    let model = AgentStripModel::from_navigation_with_status(
        &navigation,
        AgentStripIdentity {
            primary_thread_id: Some(main),
            displayed_thread_id: Some(stopped),
        },
        |thread_id, status| {
            if thread_id == closed {
                AgentStripStatus::Failed
            } else {
                status
            }
        },
    );

    assert_eq!(
        model
            .items()
            .iter()
            .map(|item| (item.thread_id, item.status))
            .collect::<Vec<_>>(),
        vec![
            (main, AgentStripStatus::Waiting),
            (running, AgentStripStatus::Running),
            (stopped, AgentStripStatus::Stopped),
            (closed, AgentStripStatus::Failed),
        ]
    );
}
