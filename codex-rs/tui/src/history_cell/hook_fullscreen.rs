//! Fullscreen-only disclosure projection for hook activity.

use std::collections::VecDeque;
use std::ops::Range;
use std::time::Instant;

use codex_app_server_protocol::HookEventName;
use codex_app_server_protocol::HookOutputEntry;
use codex_app_server_protocol::HookOutputEntryKind;
use codex_app_server_protocol::HookRunStatus;
use ratatui::prelude::Line;
use ratatui::style::Stylize;

use super::HookCell;
use super::hook_cell::HookRunState;
use super::hook_cell::earliest_instant;
use super::hook_cell::hook_completed_bullet;
use super::hook_cell::hook_event_label;
use super::hook_cell::hook_output_prefix;
use super::hook_cell::push_running_hook_header;
use crate::history_cell::FullscreenOutputBlock;
use crate::history_cell::FullscreenOutputBlockMeta;
use crate::history_cell::OutputBlockDisclosure;
use crate::history_cell::OutputBlockKey;
use crate::history_cell::OutputBlockKind;
use crate::history_cell::OutputBlockLifecycle;
use crate::history_cell::sanitize_and_truncate_output_summary;
use crate::render::line_utils::line_to_static;
use crate::wrapping::RtOptions;
use crate::wrapping::word_wrap_line;

const FULLSCREEN_HOOK_CONTINUATION_INDENT: &str = "    ";

impl FullscreenOutputBlock for HookCell {
    fn meta(&self) -> FullscreenOutputBlockMeta {
        let available_body_lines = self.fullscreen_logical_body_line_count();
        let mut meta = FullscreenOutputBlockMeta::new(
            OutputBlockKey::new(
                OutputBlockKind::Hook,
                self.fullscreen_block_key().unwrap_or_default(),
            ),
            self.fullscreen_lifecycle(),
            available_body_lines,
            /*permanently_omitted_lines*/ 0,
            /*user_initiated*/ false,
        );
        meta.can_expand = available_body_lines > 0;
        meta
    }

    fn body_line_count(&self, width: u16) -> usize {
        let mut count = 0usize;
        self.visit_fullscreen_wrapped_lines(width, |_| {
            count = count.saturating_add(1);
            true
        });
        count
    }

    fn header(&self, width: u16, disclosure: OutputBlockDisclosure) -> Line<'static> {
        let lifecycle = self.fullscreen_lifecycle();
        let status = match lifecycle {
            OutputBlockLifecycle::Running => "◉".cyan(),
            OutputBlockLifecycle::Succeeded => "●".green(),
            OutputBlockLifecycle::Failed { .. } => "×".red(),
            OutputBlockLifecycle::Cancelled | OutputBlockLifecycle::Stopped => "■".cyan(),
        };
        let count = self.fullscreen_run_count();
        let noun = if count == 1 { "hook" } else { "hooks" };
        let action = match lifecycle {
            OutputBlockLifecycle::Running => "Running",
            OutputBlockLifecycle::Succeeded => "Ran",
            OutputBlockLifecycle::Failed { .. } => "Failed",
            OutputBlockLifecycle::Cancelled => "Cancelled",
            OutputBlockLifecycle::Stopped => "Stopped",
        };
        let summary = sanitize_and_truncate_output_summary(
            &format!("{action} {count} {noun}"),
            width.saturating_sub(/*rhs*/ 4),
        );
        vec![
            status,
            " ".into(),
            disclosure.marker().dim(),
            summary.bold(),
        ]
        .into()
    }

    fn preview_line_count(&self, width: u16, max_lines: usize) -> usize {
        if max_lines == 0 {
            return 0;
        }
        let mut count = 0usize;
        self.visit_fullscreen_wrapped_lines(width, |_| {
            count = count.saturating_add(1);
            count < max_lines
        });
        count
    }

    fn preview(&self, width: u16, max_lines: usize) -> Vec<Line<'static>> {
        if max_lines == 0 {
            return Vec::new();
        }
        let mut tail = VecDeque::with_capacity(max_lines);
        self.visit_fullscreen_wrapped_lines(width, |line| {
            if tail.len() == max_lines {
                tail.pop_front();
            }
            tail.push_back(line);
            true
        });
        tail.into_iter().collect()
    }

    fn body(&self, width: u16, range: Range<usize>) -> Vec<Line<'static>> {
        if range.start >= range.end {
            return Vec::new();
        }
        let mut index = 0usize;
        let mut lines = Vec::with_capacity(range.end.saturating_sub(range.start).min(1024));
        self.visit_fullscreen_wrapped_lines(width, |line| {
            if index >= range.end {
                return false;
            }
            if index >= range.start {
                lines.push(line);
            }
            index = index.saturating_add(1);
            index < range.end
        });
        lines
    }
}

impl HookCell {
    fn fullscreen_logical_body_line_count(&self) -> usize {
        let mut count = 0usize;
        let mut has_output = false;
        let mut running_group: Option<(HookEventName, Option<&str>)> = None;
        for run in &self.runs {
            if !run.state.should_render() {
                continue;
            }
            if run.state.is_running_visible() {
                let key = (run.event_name, run.status_message.as_deref());
                if running_group == Some(key) {
                    continue;
                }
                if running_group.replace(key).is_some() {
                    add_logical_hook_block(&mut count, &mut has_output, /*body_lines*/ 1);
                }
                continue;
            }
            if running_group.take().is_some() {
                add_logical_hook_block(&mut count, &mut has_output, /*body_lines*/ 1);
            }
            if let HookRunState::Completed { entries, .. } = &run.state {
                let warning_tail = entries
                    .iter()
                    .find(|entry| entry.kind == HookOutputEntryKind::Warning)
                    .map(|entry| entry.text.split('\n').count().saturating_sub(1))
                    .unwrap_or(0);
                let entry_lines = entries
                    .iter()
                    .filter(|entry| entry.kind != HookOutputEntryKind::Warning)
                    .map(|entry| entry.text.split('\n').count())
                    .sum::<usize>();
                add_logical_hook_block(
                    &mut count,
                    &mut has_output,
                    1usize
                        .saturating_add(warning_tail)
                        .saturating_add(entry_lines),
                );
            }
        }
        if running_group.is_some() {
            add_logical_hook_block(&mut count, &mut has_output, /*body_lines*/ 1);
        }
        count
    }

    fn visit_fullscreen_wrapped_lines(
        &self,
        width: u16,
        mut visit: impl FnMut(Line<'static>) -> bool,
    ) {
        let options = RtOptions::new(usize::from(width.max(1)))
            .subsequent_indent(Line::from(FULLSCREEN_HOOK_CONTINUATION_INDENT));
        self.visit_fullscreen_logical_lines(|line| {
            let wrapped = word_wrap_line(&line, options.clone());
            for wrapped_line in &wrapped {
                if !visit(line_to_static(wrapped_line)) {
                    return false;
                }
            }
            true
        });
    }

    fn visit_fullscreen_logical_lines(&self, mut visit: impl FnMut(Line<'static>) -> bool) {
        let mut running_group: Option<FullscreenRunningHookGroup> = None;
        let mut has_output = false;
        for run in &self.runs {
            if !run.state.should_render() {
                continue;
            }
            if run.state.is_running_visible() {
                if let Some(group) = running_group.as_mut()
                    && group.event_name == run.event_name
                    && group.status_message == run.status_message
                {
                    group.count = group.count.saturating_add(1);
                    group.start_time = earliest_instant(group.start_time, run.state.start_time());
                    continue;
                }
                if let Some(group) = running_group.take()
                    && !emit_running_group(
                        &group,
                        self.animations_enabled,
                        &mut has_output,
                        &mut visit,
                    )
                {
                    return;
                }
                running_group = Some(FullscreenRunningHookGroup {
                    event_name: run.event_name,
                    status_message: run.status_message.clone(),
                    start_time: run.state.start_time(),
                    count: 1,
                });
                continue;
            }

            if let Some(group) = running_group.take()
                && !emit_running_group(&group, self.animations_enabled, &mut has_output, &mut visit)
            {
                return;
            }
            if let HookRunState::Completed { status, entries } = &run.state
                && !emit_completed_run(
                    run.event_name,
                    *status,
                    entries,
                    &mut has_output,
                    &mut visit,
                )
            {
                return;
            }
        }
        if let Some(group) = running_group {
            let _ =
                emit_running_group(&group, self.animations_enabled, &mut has_output, &mut visit);
        }
    }
}

fn add_logical_hook_block(count: &mut usize, has_output: &mut bool, body_lines: usize) {
    *count = count
        .saturating_add(usize::from(*has_output))
        .saturating_add(body_lines);
    *has_output = true;
}

struct FullscreenRunningHookGroup {
    event_name: HookEventName,
    status_message: Option<String>,
    start_time: Option<Instant>,
    count: usize,
}

fn emit_running_group(
    group: &FullscreenRunningHookGroup,
    animations_enabled: bool,
    has_output: &mut bool,
    visit: &mut impl FnMut(Line<'static>) -> bool,
) -> bool {
    if !emit_separator(*has_output, visit) {
        return false;
    }
    let label = hook_event_label(group.event_name);
    let text = if group.count == 1 {
        format!("Running {label} hook")
    } else {
        format!("Running {} {label} hooks", group.count)
    };
    let mut lines = Vec::with_capacity(1);
    push_running_hook_header(
        &mut lines,
        &text,
        group.start_time,
        group.status_message.as_deref(),
        animations_enabled,
    );
    *has_output = true;
    lines.pop().is_none_or(visit)
}

fn emit_completed_run(
    event_name: HookEventName,
    status: HookRunStatus,
    entries: &[HookOutputEntry],
    has_output: &mut bool,
    visit: &mut impl FnMut(Line<'static>) -> bool,
) -> bool {
    if !emit_separator(*has_output, visit) {
        return false;
    }
    let label = hook_event_label(event_name);
    let system_message = entries
        .iter()
        .find(|entry| entry.kind == HookOutputEntryKind::Warning);
    let mut system_message_lines = system_message.map(|entry| entry.text.split('\n'));
    let status_text = format!("{status:?}").to_lowercase();
    let header_text =
        if let Some(first_line) = system_message_lines.as_mut().and_then(Iterator::next) {
            format!("{label} ({status_text}) says: {first_line}")
        } else {
            format!("{label} hook ({status_text})")
        };
    *has_output = true;
    if !visit(
        vec![
            hook_completed_bullet(status, entries),
            " ".into(),
            header_text.into(),
        ]
        .into(),
    ) {
        return false;
    }
    if let Some(system_message_lines) = system_message_lines {
        for line in system_message_lines {
            let line = if line.is_empty() {
                "".into()
            } else {
                format!("{FULLSCREEN_HOOK_CONTINUATION_INDENT}{line}").into()
            };
            if !visit(line) {
                return false;
            }
        }
    }
    for entry in entries {
        if entry.kind == HookOutputEntryKind::Warning {
            continue;
        }
        let prefix = hook_output_prefix(entry.kind);
        let mut entry_lines = entry.text.split('\n');
        if let Some(first_line) = entry_lines.next()
            && !visit(format!("  {prefix}{first_line}").into())
        {
            return false;
        }
        for line in entry_lines {
            let line = if line.is_empty() {
                "".into()
            } else {
                format!("{FULLSCREEN_HOOK_CONTINUATION_INDENT}{line}").into()
            };
            if !visit(line) {
                return false;
            }
        }
    }
    true
}

fn emit_separator(has_output: bool, visit: &mut impl FnMut(Line<'static>) -> bool) -> bool {
    !has_output || visit("".into())
}

#[cfg(test)]
#[path = "hook_fullscreen_tests.rs"]
mod tests;
