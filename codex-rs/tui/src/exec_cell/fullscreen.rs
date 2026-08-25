//! Fullscreen-only folding projection for grouped exec history cells.

use std::ops::Range;
use std::time::Duration;

use codex_ansi_escape::ansi_escape_line;
use codex_utils_elapsed::format_duration;
use ratatui::prelude::Line;
use ratatui::style::Stylize;

use super::model::ExecCall;
use super::model::ExecCell;
use crate::exec_command::strip_bash_lc_and_escape;
use crate::history_cell::FullscreenOutputBlock;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockDisclosure;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::sanitize_and_truncate_output_summary;
use crate::render::highlight::highlight_bash_to_lines;

fn format_running_duration(duration: Duration) -> String {
    format!("{}s", duration.as_secs())
}

impl FullscreenOutputBlock for ExecCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        let Some(first) = self.calls.first() else {
            unreachable!("ExecCell always contains at least one call");
        };
        FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(OutputBlockKind::Exec, first.call_id.clone()),
            self.fullscreen_lifecycle(),
            self.fullscreen_body_line_count(),
            self.calls
                .iter()
                .filter(|call| !call.is_unified_exec_interaction())
                .filter_map(|call| call.output.as_ref())
                .map(|output| {
                    let (total, retained) = output.line_counts();
                    total.saturating_sub(retained)
                })
                .sum(),
            first.is_user_shell_command(),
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
        let prefix_width =
            status.width() + 1 + unicode_width::UnicodeWidthStr::width(disclosure.marker());
        let summary = sanitize_and_truncate_output_summary(
            &self.fullscreen_summary(),
            width.saturating_sub(u16::try_from(prefix_width).unwrap_or(u16::MAX)),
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
        let line_count = self.fullscreen_body_line_count();
        self.body(width, line_count.saturating_sub(max_lines)..line_count)
    }

    fn body(&self, _width: u16, range: Range<usize>) -> Vec<Line<'static>> {
        let available_body_lines = self.fullscreen_body_line_count();
        let range = range.start.min(available_body_lines)..range.end.min(available_body_lines);
        if range.start >= range.end {
            return Vec::new();
        }
        let mut lines = Vec::with_capacity(range.end - range.start);
        let mut index = 0usize;
        'calls: for call in &self.calls {
            let script = strip_bash_lc_and_escape(&call.command);
            for mut line in highlight_bash_to_lines(&script) {
                if index >= range.end {
                    break 'calls;
                }
                if index >= range.start {
                    line.spans.insert(0, "  │ ".dim());
                    lines.push(line);
                }
                index = index.saturating_add(1);
            }

            if let Some(output) = call.output.as_ref() {
                if !call.is_unified_exec_interaction() {
                    let mut output_index = 0usize;
                    for raw in output.lines() {
                        if index >= range.end {
                            break 'calls;
                        }
                        if index >= range.start {
                            let mut line = ansi_escape_line(raw.as_ref());
                            line.spans.insert(
                                0,
                                if output_index == 0 {
                                    "  └ ".dim()
                                } else {
                                    "    ".into()
                                },
                            );
                            lines.push(line);
                        }
                        output_index = output_index.saturating_add(1);
                        index = index.saturating_add(1);
                    }
                }

                if let Some(duration) = call.duration {
                    if index >= range.end {
                        break 'calls;
                    }
                    if index >= range.start {
                        let mut spans = vec!["    ".into()];
                        if output.exit_code == 0 {
                            spans.push("✓".green().bold());
                        } else {
                            spans.push("✗".red().bold());
                            spans.push(format!(" ({})", output.exit_code).into());
                        }
                        spans.push(format!(" • {}", format_duration(duration)).dim());
                        lines.push(spans.into());
                    }
                    index = index.saturating_add(1);
                }
            }
        }
        lines
    }
}

impl ExecCell {
    fn fullscreen_lifecycle(&self) -> OutputBlockLifecycle {
        if self.is_active() {
            return OutputBlockLifecycle::Running;
        }
        if let Some(exit_code) = self
            .calls
            .iter()
            .filter_map(|call| call.output.as_ref())
            .map(|output| output.exit_code)
            .find(|exit_code| *exit_code != 0)
        {
            return OutputBlockLifecycle::Failed {
                exit_code: Some(exit_code),
            };
        }
        OutputBlockLifecycle::Succeeded
    }

    fn fullscreen_body_line_count(&self) -> usize {
        self.calls
            .iter()
            .map(|call| {
                let command_lines = strip_bash_lc_and_escape(&call.command)
                    .lines()
                    .count()
                    .max(1);
                let Some(output) = call.output.as_ref() else {
                    return command_lines;
                };
                let output_lines = if call.is_unified_exec_interaction() {
                    0
                } else {
                    output.line_counts().1
                };
                command_lines
                    .saturating_add(output_lines)
                    .saturating_add(usize::from(call.duration.is_some()))
            })
            .sum()
    }

    fn fullscreen_summary(&self) -> String {
        let call_count = self.calls.len();
        let failed = self
            .calls
            .iter()
            .filter_map(|call| call.output.as_ref())
            .filter(|output| output.exit_code != 0)
            .count();
        let total_lines = self
            .calls
            .iter()
            .filter_map(|call| call.output.as_ref())
            .map(|output| output.line_counts().0)
            .sum::<usize>();
        let duration = self
            .calls
            .iter()
            .filter_map(|call| call.duration)
            .fold(Duration::ZERO, Duration::saturating_add);
        let duration_suffix = if duration.is_zero() {
            String::new()
        } else {
            format!(" · {}", format_duration(duration))
        };
        let line_suffix = if total_lines == 0 {
            String::new()
        } else {
            let noun = if total_lines == 1 { "line" } else { "lines" };
            format!(" · {total_lines} {noun}")
        };

        match self.fullscreen_lifecycle() {
            OutputBlockLifecycle::Running if call_count == 1 => {
                let command = self
                    .calls
                    .first()
                    .map(|call| strip_bash_lc_and_escape(&call.command))
                    .unwrap_or_default();
                let elapsed = self
                    .active_start_time()
                    .map(|start| format!(" · {}", format_running_duration(start.elapsed())))
                    .unwrap_or_default();
                format!("Running command · {command}{elapsed}")
            }
            OutputBlockLifecycle::Running => {
                format!("Running {call_count} commands{line_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Succeeded => {
                let noun = if call_count == 1 {
                    "command"
                } else {
                    "commands"
                };
                let action = if self
                    .calls
                    .first()
                    .is_some_and(ExecCall::is_user_shell_command)
                {
                    "You ran"
                } else {
                    "Ran"
                };
                format!("{action} {call_count} {noun}{line_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Failed {
                exit_code: Some(exit_code),
            } if call_count == 1 => {
                format!("Exited {exit_code}{line_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Failed { .. } => {
                format!("Ran {call_count} commands · {failed} failed{line_suffix}{duration_suffix}")
            }
            OutputBlockLifecycle::Cancelled => format!("Cancelled command{duration_suffix}"),
            OutputBlockLifecycle::Stopped => format!("Stopped command{duration_suffix}"),
        }
    }
}

#[cfg(test)]
#[path = "fullscreen_tests.rs"]
mod tests;
