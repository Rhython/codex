//! Transactional terminal-mode changes for leaving the alternate screen.

use std::io;
use std::io::Result;
use std::io::Write;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use crossterm::event::DisableMouseCapture;
use crossterm::event::EnableMouseCapture;
use crossterm::terminal::EnterAlternateScreen;
use crossterm::terminal::LeaveAlternateScreen;
use ratatui::backend::Backend;
use ratatui::crossterm::execute;

use super::DisableAlternateScroll;
use super::EnableAlternateScroll;
use crate::custom_terminal::Terminal as CustomTerminal;

/// Terminal commands used to leave the final alternate-screen ownership level.
///
/// Implementations must only report success after the command has been flushed. The transition
/// keeps its logical state active on any error and uses the inverse commands to reassert the
/// fullscreen terminal modes before returning the failure.
trait AltScreenIo {
    fn disable_mouse_capture(&mut self) -> Result<()>;
    fn enable_mouse_capture(&mut self) -> Result<()>;
    fn disable_alternate_scroll(&mut self) -> Result<()>;
    fn enable_alternate_scroll(&mut self) -> Result<()>;
    fn leave_alternate_screen(&mut self) -> Result<()>;
    fn enter_alternate_screen(&mut self) -> Result<()>;
    fn prepare_fullscreen_viewport(&mut self) -> Result<()>;
    fn restore_inline_viewport(&mut self);
    fn invalidate_viewport(&mut self);
}

struct TerminalAltScreenIo<'a, B>
where
    B: Backend<Error = io::Error> + Write,
{
    terminal: &'a mut CustomTerminal<B>,
    saved_viewport: ratatui::layout::Rect,
}

impl<B> AltScreenIo for TerminalAltScreenIo<'_, B>
where
    B: Backend<Error = io::Error> + Write,
{
    fn disable_mouse_capture(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), DisableMouseCapture)
    }

    fn enable_mouse_capture(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), EnableMouseCapture)
    }

    fn disable_alternate_scroll(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), DisableAlternateScroll)
    }

    fn enable_alternate_scroll(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), EnableAlternateScroll)
    }

    fn leave_alternate_screen(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), LeaveAlternateScreen)
    }

    fn enter_alternate_screen(&mut self) -> Result<()> {
        execute!(self.terminal.backend_mut(), EnterAlternateScreen)
    }

    fn prepare_fullscreen_viewport(&mut self) -> Result<()> {
        let size = self.terminal.size()?;
        self.terminal.resize(size)?;
        self.terminal
            .set_viewport_area(ratatui::layout::Rect::new(0, 0, size.width, size.height));
        self.terminal.clear()
    }

    fn restore_inline_viewport(&mut self) {
        self.terminal.set_viewport_area(self.saved_viewport);
    }

    fn invalidate_viewport(&mut self) {
        self.terminal.invalidate_viewport();
    }
}

pub(super) struct EnterAltScreenError {
    source: io::Error,
    ownership_retained: bool,
}

impl EnterAltScreenError {
    pub(super) fn ownership_retained(&self) -> bool {
        self.ownership_retained
    }

    pub(super) fn into_source(self) -> io::Error {
        self.source
    }
}

pub(super) fn enter_alt_screen_transaction<B>(
    terminal: &mut CustomTerminal<B>,
    saved_viewport: ratatui::layout::Rect,
) -> std::result::Result<(), EnterAltScreenError>
where
    B: Backend<Error = io::Error> + Write,
{
    terminal.invalidate_viewport();
    let mut io = TerminalAltScreenIo {
        terminal,
        saved_viewport,
    };
    enter_alt_screen_io(&mut io)
}

pub(super) fn leave_alt_screen_transaction<B>(
    terminal: &mut CustomTerminal<B>,
    mouse_capture_active: &mut bool,
) -> Result<()>
where
    B: Backend<Error = io::Error> + Write,
{
    let mut io = TerminalAltScreenIo {
        saved_viewport: terminal.viewport_area,
        terminal,
    };
    if let Err(err) = leave_alt_screen_io(&mut io, mouse_capture_active) {
        // A failed write may have partially reached the terminal. The compensation below
        // reasserts fullscreen modes; force the next successful frame to repair its contents.
        io.terminal.invalidate_viewport();
        return Err(err);
    }
    Ok(())
}

pub(super) fn finish_mouse_capture_update(
    mouse_capture_active: &mut bool,
    enabled: bool,
    result: Result<()>,
) -> Result<()> {
    match result {
        Ok(()) => {
            *mouse_capture_active = enabled;
            Ok(())
        }
        Err(err) => {
            if enabled {
                // A failed flush can still mean the enable sequence reached the terminal. Mark it
                // active so every rollback path emits an explicit disable command.
                *mouse_capture_active = true;
            }
            Err(err)
        }
    }
}

pub(super) fn synchronize_after_forced_restore<B>(
    terminal: &mut CustomTerminal<B>,
    inline_viewport: Option<ratatui::layout::Rect>,
    alt_saved_viewport: &mut Option<ratatui::layout::Rect>,
    alt_screen_depth: &mut u16,
    mouse_capture_active: &mut bool,
    alt_screen_active: &AtomicBool,
) where
    B: Backend<Error = io::Error> + Write,
{
    if let Some(inline_viewport) = inline_viewport {
        terminal.set_viewport_area(inline_viewport);
    }
    terminal.invalidate_viewport();
    *alt_saved_viewport = None;
    *alt_screen_depth = 0;
    *mouse_capture_active = false;
    alt_screen_active.store(false, Ordering::Relaxed);
}

fn leave_alt_screen_io(io: &mut impl AltScreenIo, mouse_capture_active: &mut bool) -> Result<()> {
    let restore_mouse_capture = *mouse_capture_active;
    if restore_mouse_capture && let Err(err) = io.disable_mouse_capture() {
        // The failing write may still have disabled reporting before its error surfaced. Track the
        // uncertain state pessimistically so the caller can retry if compensation also fails.
        *mouse_capture_active = false;
        if io.enable_mouse_capture().is_ok() {
            *mouse_capture_active = true;
        }
        return Err(err);
    }
    *mouse_capture_active = false;

    if let Err(err) = io.disable_alternate_scroll() {
        let _ = io.enable_alternate_scroll();
        if restore_mouse_capture && io.enable_mouse_capture().is_ok() {
            *mouse_capture_active = true;
        }
        return Err(err);
    }

    if let Err(err) = io.leave_alternate_screen() {
        let _ = io.enter_alternate_screen();
        let _ = io.enable_alternate_scroll();
        if restore_mouse_capture && io.enable_mouse_capture().is_ok() {
            *mouse_capture_active = true;
        }
        return Err(err);
    }

    Ok(())
}

fn enter_alt_screen_io(io: &mut impl AltScreenIo) -> std::result::Result<(), EnterAltScreenError> {
    if let Err(err) = io.enter_alternate_screen() {
        return Err(compensate_failed_enter(io, err));
    }
    if let Err(err) = io.enable_alternate_scroll() {
        return Err(compensate_failed_enter(io, err));
    }
    if let Err(err) = io.prepare_fullscreen_viewport() {
        return Err(compensate_failed_enter(io, err));
    }
    Ok(())
}

fn compensate_failed_enter(io: &mut impl AltScreenIo, source: io::Error) -> EnterAltScreenError {
    let _ = io.disable_alternate_scroll();
    if io.leave_alternate_screen().is_ok() {
        io.restore_inline_viewport();
        return EnterAltScreenError {
            source,
            ownership_retained: false,
        };
    }

    // Leave may have reached the terminal before reporting its error. Re-entering is idempotent
    // for the ownership model and gives a subsequent rollback another well-defined leave attempt.
    let _ = io.enter_alternate_screen();
    let _ = io.enable_alternate_scroll();
    io.invalidate_viewport();
    EnterAltScreenError {
        source,
        ownership_retained: true,
    }
}

#[cfg(test)]
#[path = "alt_screen_tests.rs"]
mod tests;
