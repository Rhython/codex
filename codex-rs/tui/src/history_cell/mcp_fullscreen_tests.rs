use std::time::Duration;

use codex_protocol::mcp::CallToolResult;
use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;
use crate::history_cell::HistoryCell;
use crate::history_cell::McpInvocation;

fn invocation() -> McpInvocation {
    McpInvocation {
        server: "docs".to_string(),
        tool: "search".to_string(),
        arguments: Some(json!({"query": "fullscreen"})),
    }
}

fn result(lines: &[&str], is_error: bool) -> CallToolResult {
    CallToolResult {
        content: vec![json!({"type": "text", "text": lines.join("\n")})],
        structured_content: None,
        is_error: Some(is_error),
        meta: None,
    }
}

#[test]
fn running_mcp_call_has_stable_identity_and_invocation_body() {
    let cell = McpToolCallCell::new(
        "mcp-1".to_string(),
        invocation(),
        /*animations_enabled*/ false,
    );

    assert_eq!(
        cell.meta(),
        FullscreenOutputBlockMeta {
            key: OutputBlockKey::new(OutputBlockKind::Mcp, "mcp-1"),
            lifecycle: OutputBlockLifecycle::Running,
            can_expand: false,
            available_body_lines: 1,
            permanently_omitted_lines: 0,
            user_initiated: false,
        }
    );
    assert_eq!(cell.body(/*width*/ 80, 0..usize::MAX).len(), 1);
}

#[test]
fn completed_mcp_body_is_ranged_and_inline_is_unchanged() {
    let mut cell = McpToolCallCell::new(
        "mcp-1".to_string(),
        invocation(),
        /*animations_enabled*/ false,
    );
    let _image = cell.complete(
        Duration::from_millis(40),
        Ok(result(
            &["one", "two", "three", "four"],
            /*is_error*/ false,
        )),
    );
    let inline = cell.display_lines(/*width*/ 60);
    let meta = cell.meta();

    assert_eq!(meta.lifecycle, OutputBlockLifecycle::Succeeded);
    assert_eq!(meta.available_body_lines, 5);
    assert!(meta.can_expand);
    assert_eq!(
        [
            cell.body(/*width*/ 60, 0..2),
            cell.body(/*width*/ 60, 2..usize::MAX)
        ]
        .concat(),
        cell.body(/*width*/ 60, 0..usize::MAX)
    );
    assert_eq!(cell.display_lines(/*width*/ 60), inline);
}

#[test]
fn failed_mcp_preview_keeps_error_visible() {
    let mut cell = McpToolCallCell::new(
        "mcp-1".to_string(),
        invocation(),
        /*animations_enabled*/ false,
    );
    let _image = cell.complete(
        Duration::from_millis(10),
        Err("server unavailable".to_string()),
    );

    let preview = cell.preview(/*width*/ 80, /*max_lines*/ 3);
    assert_eq!(
        cell.meta().lifecycle,
        OutputBlockLifecycle::Failed { exit_code: None }
    );
    assert!(
        preview
            .iter()
            .flat_map(|line| &line.spans)
            .any(|span| span.content.contains("server unavailable"))
    );
}
