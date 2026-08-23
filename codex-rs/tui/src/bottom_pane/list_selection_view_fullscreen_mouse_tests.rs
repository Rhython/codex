use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tokio::sync::mpsc::unbounded_channel;

use super::*;

#[test]
fn rendered_list_row_activates_stable_source_item() {
    let activation = Arc::new(AtomicUsize::new(usize::MAX));
    let items = (0..3)
        .map(|index| {
            let activation = Arc::clone(&activation);
            SelectionItem {
                name: format!("Item {index}"),
                actions: vec![Box::new(move |_| {
                    activation.store(index, Ordering::SeqCst);
                })],
                dismiss_on_select: true,
                ..Default::default()
            }
        })
        .collect();
    let (tx, _rx) = unbounded_channel();
    let mut view = ListSelectionView::new(
        SelectionViewParams {
            view_id: Some("mouse-test"),
            items,
            ..Default::default()
        },
        AppEventSender::new(tx),
        crate::keymap::RuntimeKeymap::defaults().list,
    );
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 50, /*height*/ 12,
    );
    let mut buf = Buffer::empty(area);
    view.render(area, &mut buf);
    let hits = view.fullscreen_popup_rows();

    assert_eq!(hits.len(), 3);
    assert!(view.activate_fullscreen_popup_item(hits[1].item_id.as_str()));
    assert_eq!(activation.load(Ordering::SeqCst), 1);
    assert_eq!(view.completion(), Some(ViewCompletion::Accepted));
}
