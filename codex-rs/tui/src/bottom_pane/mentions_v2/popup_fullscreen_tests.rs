use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::*;
use crate::bottom_pane::mentions_v2::candidate::MentionType;

fn candidate(name: &str) -> Candidate {
    Candidate {
        display_name: name.to_string(),
        description: Some(format!("{name} description")),
        search_terms: vec![name.to_string()],
        mention_type: MentionType::Skill,
        selection: Selection::Tool {
            insert_text: format!("${name}"),
            path: Some(format!("skill://{name}")),
        },
    }
}

#[test]
fn fullscreen_rows_select_the_same_unified_mention() {
    let mut popup = Popup::new(vec![candidate("first"), candidate("second")], "");
    let area = Rect::new(
        /*x*/ 2, /*y*/ 3, /*width*/ 50, /*height*/ 4,
    );
    let mut buf = Buffer::empty(Rect::new(0, 0, 60, 12));

    let hits = popup.render_with_fullscreen_hits(area, &mut buf);
    assert_eq!(hits.len(), 2);
    assert!(popup.select_fullscreen_item(hits[1].item_id.as_str()));
    assert!(matches!(
        popup.selected(),
        Some(Selection::Tool { insert_text, .. }) if insert_text == "$second"
    ));
}
