//! Fullscreen-only folding projection for MCP tool-call cells.

use std::borrow::Cow;
use std::ops::Range;

use codex_utils_elapsed::format_duration;

use super::McpResultKind;
use super::McpToolCallCell;
use super::McpToolResult;
use super::format_mcp_invocation;
use crate::exec_cell::TOOL_CALL_MAX_LINES;
use crate::history_cell::FullscreenOutputBlock;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockDisclosure;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::sanitize_and_truncate_output_summary;
use crate::render::line_utils::line_to_static;
use crate::text_formatting::format_and_truncate_tool_result;
use crate::ui_consts::LIVE_PREFIX_COLS;
use ratatui::prelude::Line;
use ratatui::style::Stylize;

const FULLSCREEN_MCP_DETAIL_WIDTH: usize = u16::MAX as usize - LIVE_PREFIX_COLS as usize;

impl FullscreenOutputBlock for McpToolCallCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Mcp, self.call_id.clone()),
            self.fullscreen_lifecycle(),
            self.fullscreen_body_line_count,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        )
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static> {
        let lifecycle = self.fullscreen_lifecycle();
        let status = match lifecycle {
            OutputBlockLifecycle::Running => "◉".cyan(),
            OutputBlockLifecycle::Succeeded => "●".green(),
            OutputBlockLifecycle::Failed { .. } => "×".red(),
            OutputBlockLifecycle::Cancelled | OutputBlockLifecycle::Stopped => "■".cyan(),
        };
        let fixed_width =
            status.width() + 1 + unicode_width::UnicodeWidthStr::width(disclosure.marker());
        let result_lines = self.fullscreen_body_line_count.saturating_sub(1);
        let result_suffix = if result_lines == 0 {
            String::new()
        } else {
            let noun = if result_lines == 1 { "line" } else { "lines" };
            format!(" · {result_lines} {noun}")
        };
        let duration_suffix = self
            .duration
            .map(|duration| format!(" · {}", format_duration(duration)))
            .unwrap_or_default();
        let tool_name = format!("{}.{}", self.invocation.server, self.invocation.tool);
        let summary = match lifecycle {
            OutputBlockLifecycle::Running => format!("Calling {tool_name}"),
            OutputBlockLifecycle::Succeeded => {
                format!("Called {tool_name}{result_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Failed { .. } => {
                format!("{tool_name} failed{result_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Cancelled => format!("{tool_name} cancelled{duration_suffix}"),
            OutputBlockLifecycle::Stopped => format!("{tool_name} stopped{duration_suffix}"),
        };
        let summary = sanitize_and_truncate_output_summary(
            &summary,
            width.saturating_sub(u16::try_from(fixed_width).unwrap_or(u16::MAX)),
        );
        vec![
            status,
            " ".into(),
            disclosure.marker().dim(),
            summary.bold(),
        ]
        .into()
    }

    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>> {
        let start = self.fullscreen_body_line_count.saturating_sub(max_lines);
        self.body(width, start..self.fullscreen_body_line_count)
    }

    fn body(&self, _width: u16, range: Range<usize>) -> Vec<Line<'static>> {
        let range = range.start.min(self.fullscreen_body_line_count)
            ..range.end.min(self.fullscreen_body_line_count);
        if range.start >= range.end {
            return Vec::new();
        }

        let mut lines = Vec::with_capacity(range.end - range.start);
        let mut index = 0usize;
        if range.start == 0 {
            let mut invocation = line_to_static(&format_mcp_invocation(&self.invocation));
            invocation.spans.insert(0, "  │ ".dim());
            lines.push(invocation);
        }
        index = index.saturating_add(1);

        match self.result.as_ref() {
            Some(Ok(McpToolResult { content, .. })) => {
                let node_repl = self.result_kind() == McpResultKind::NodeRepl;
                let mut first_detail = true;
                'blocks: for (block_index, block) in content.iter().enumerate() {
                    let block_line_count = self
                        .fullscreen_detail_line_counts
                        .get(block_index)
                        .copied()
                        .unwrap_or(0);
                    if index.saturating_add(block_line_count) <= range.start {
                        index = index.saturating_add(block_line_count);
                        first_detail &= block_line_count == 0;
                        continue;
                    }
                    if index >= range.end {
                        break;
                    }
                    let text = if node_repl && let Some(output) = block.text() {
                        Cow::Borrowed(output.trim_end_matches('\n'))
                    } else {
                        Cow::Owned(block.render(FULLSCREEN_MCP_DETAIL_WIDTH))
                    };
                    for segment in text.split('\n') {
                        if index >= range.end {
                            break 'blocks;
                        }
                        if index >= range.start {
                            lines.push(
                                vec![
                                    if first_detail {
                                        "  └ ".dim()
                                    } else {
                                        "    ".into()
                                    },
                                    segment.to_string().dim(),
                                ]
                                .into(),
                            );
                        }
                        first_detail = false;
                        index = index.saturating_add(1);
                    }
                }
            }
            Some(Err(error)) => {
                if index >= range.end {
                    return lines;
                }
                let error_line_count = self
                    .fullscreen_detail_line_counts
                    .first()
                    .copied()
                    .unwrap_or(0);
                if index.saturating_add(error_line_count) <= range.start {
                    return lines;
                }
                let error = format!("Error: {error}");
                let error = if self.result_kind() == McpResultKind::NodeRepl {
                    error
                } else {
                    format_and_truncate_tool_result(
                        &error,
                        TOOL_CALL_MAX_LINES,
                        FULLSCREEN_MCP_DETAIL_WIDTH,
                    )
                };
                for (offset, segment) in error.split('\n').enumerate() {
                    let line_index = index.saturating_add(offset);
                    if line_index >= range.end {
                        break;
                    }
                    if line_index >= range.start {
                        lines.push(
                            vec![
                                if offset == 0 {
                                    "  └ ".dim()
                                } else {
                                    "    ".into()
                                },
                                segment.to_string().dim(),
                            ]
                            .into(),
                        );
                    }
                }
            }
            None => {}
        }
        lines
    }
}

impl McpToolCallCell {
    pub(super) fn refresh_fullscreen_body_metadata(&mut self) {
        self.fullscreen_detail_line_counts = match self.result.as_ref() {
            Some(Ok(McpToolResult { content, .. })) => {
                let node_repl = self.result_kind() == McpResultKind::NodeRepl;
                content
                    .iter()
                    .map(|block| {
                        let text = if node_repl && let Some(output) = block.text() {
                            Cow::Borrowed(output.trim_end_matches('\n'))
                        } else {
                            Cow::Owned(block.render(FULLSCREEN_MCP_DETAIL_WIDTH))
                        };
                        text.split('\n').count()
                    })
                    .collect()
            }
            Some(Err(error)) => {
                let error = format!("Error: {error}");
                let error = if self.result_kind() == McpResultKind::NodeRepl {
                    error
                } else {
                    format_and_truncate_tool_result(
                        &error,
                        TOOL_CALL_MAX_LINES,
                        FULLSCREEN_MCP_DETAIL_WIDTH,
                    )
                };
                vec![error.split('\n').count()]
            }
            None => Vec::new(),
        };
        self.fullscreen_body_line_count = 1usize.saturating_add(
            self.fullscreen_detail_line_counts
                .iter()
                .copied()
                .sum::<usize>(),
        );
    }

    fn fullscreen_lifecycle(&self) -> OutputBlockLifecycle {
        match self.success() {
            None => OutputBlockLifecycle::Running,
            Some(true) => OutputBlockLifecycle::Succeeded,
            Some(false) => OutputBlockLifecycle::Failed { exit_code: None },
        }
    }
}

#[cfg(test)]
#[path = "mcp_fullscreen_tests.rs"]
mod tests;
