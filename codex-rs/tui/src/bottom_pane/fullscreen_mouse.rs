//! Fullscreen mouse descriptors shared by bottom-pane interactive surfaces.

use ratatui::layout::Rect;

/// Opaque, stable identity for one currently selectable popup/list item.
///
/// IDs are derived from semantic item fields rather than rendered row numbers. Event handlers
/// still revalidate the ID against current popup state, so asynchronous filtering cannot make a
/// stale click select whichever item later occupies the same row.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct FullscreenPopupItemId(String);

impl FullscreenPopupItemId {
    pub(crate) fn from_parts(kind: &str, parts: &[&str]) -> Self {
        let mut encoded = String::with_capacity(
            kind.len()
                + parts
                    .iter()
                    .map(|part| part.len().saturating_add(24))
                    .sum::<usize>(),
        );
        encoded.push_str(kind);
        for part in parts {
            encoded.push(':');
            encoded.push_str(&part.len().to_string());
            encoded.push(':');
            encoded.push_str(part);
        }
        Self(encoded)
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_string(self) -> String {
        self.0
    }
}

/// Exact terminal rectangle occupied by one selectable popup/list item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FullscreenPopupRowHit {
    pub(crate) rect: Rect,
    pub(crate) item_id: FullscreenPopupItemId,
}

impl FullscreenPopupRowHit {
    pub(crate) fn new(rect: Rect, item_id: FullscreenPopupItemId) -> Self {
        Self { rect, item_id }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FullscreenPopupScrollDirection {
    Up,
    Down,
}

#[cfg(test)]
#[path = "fullscreen_mouse_tests.rs"]
mod tests;
