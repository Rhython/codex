//! Recovery for failures in crossterm's outer synchronized-update transaction.

use std::io;
use std::io::Write;

use ratatui::backend::Backend;

use crate::custom_terminal::Terminal as CustomTerminal;

pub(super) fn finish_synchronized_update<B, T>(
    terminal: &mut CustomTerminal<B>,
    result: io::Result<T>,
) -> io::Result<T>
where
    B: Backend<Error = io::Error> + Write,
{
    if result.is_err() {
        terminal.invalidate_viewport();
    }
    result
}

#[cfg(test)]
#[path = "synchronized_update_tests.rs"]
mod tests;
