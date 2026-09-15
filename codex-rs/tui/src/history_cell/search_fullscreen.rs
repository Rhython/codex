//! Fullscreen-only folding projection for web-search activity cells.

use std::ops::Range;

use codex_app_server_protocol::WebSearchAction;
use codex_utils_elapsed::format_duration;
use ratatui::prelude::Line;
use ratatui::style::Stylize;

use super::WebSearchCell;
use crate::history_cell::FullscreenOutputBlock;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockDisclosure;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::sanitize_and_truncate_output_summary;

impl FullscreenOutputBlock for WebSearchCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Search, self.call_id.clone()),
            if self.completed {
                OutputBlockLifecycle::Succeeded
            } else {
                OutputBlockLifecycle::Running
            },
            self.fullscreen_body_queries().len(),
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        )
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static> {
        let status = if self.completed {
            "●".green()
        } else {
            "◉".cyan()
        };
        let fixed_width =
            status.width() + 1 + unicode_width::UnicodeWidthStr::width(disclosure.marker());
        let detail = self.detail();
        let action = if self.completed {
            "Searched the web"
        } else {
            "Searching the web"
        };
        let elapsed = if self.completed {
            String::new()
        } else {
            format!(" · {}", format_duration(self.start_time.elapsed()))
        };
        let summary = if detail.is_empty() {
            format!("{action}{elapsed}")
        } else {
            format!("{action} for {detail}{elapsed}")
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

    fn body_line_count(&self, width: u16) -> usize {
        self.fullscreen_rows(width).count()
    }

    fn preview_line_count(&self, width: u16, max_lines: usize) -> usize {
        self.fullscreen_rows(width).take(max_lines).count()
    }

    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>> {
        let count = self.body_line_count(width);
        self.body(width, count.saturating_sub(max_lines)..count)
    }

    fn body(&self, width: u16, range: Range<usize>) -> Vec<Line<'static>> {
        self.fullscreen_rows(width)
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .collect()
    }
}

impl WebSearchCell {
    fn fullscreen_rows(&self, width: u16) -> impl Iterator<Item = Line<'static>> + '_ {
        crate::history_cell::wrap_output_lines(
            self.fullscreen_body_queries()
                .iter()
                .enumerate()
                .map(|(index, query)| {
                    vec![
                        if index == 0 {
                            "  └ ".dim()
                        } else {
                            "    ".into()
                        },
                        query.clone().dim(),
                    ]
                    .into()
                }),
            width,
        )
    }

    fn fullscreen_body_queries(&self) -> &[String] {
        let Some(WebSearchAction::Search {
            queries: Some(queries),
            ..
        }) = self.action.as_ref()
        else {
            return &[];
        };
        if queries.len() <= 1 {
            return &[];
        }
        queries
    }
}

#[cfg(test)]
#[path = "search_fullscreen_tests.rs"]
mod tests;
