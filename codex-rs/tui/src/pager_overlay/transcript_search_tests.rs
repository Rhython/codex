use std::sync::Arc;

use super::*;
use crossterm::event::KeyModifiers;
use insta::assert_snapshot;
use pretty_assertions::assert_eq;
use ratatui::buffer::Buffer;

#[derive(Debug)]
struct SearchTestCell {
    lines: Vec<Line<'static>>,
}

impl HistoryCell for SearchTestCell {
    fn display_lines(&self, _width: u16) -> Vec<Line<'static>> {
        self.lines.clone()
    }

    fn raw_lines(&self) -> Vec<Line<'static>> {
        self.lines.clone()
    }
}

#[test]
fn transcript_search_snapshot_covers_input_and_accepted_results() {
    let mut overlay = search_overlay(vec![
        Arc::new(SearchTestCell {
            lines: vec![Line::from("alpha first")],
        }),
        Arc::new(SearchTestCell {
            lines: vec![Line::from("middle"), Line::from("ALPHA second")],
        }),
    ]);
    let area = Rect::new(
        /*x*/ 0, /*y*/ 0, /*width*/ 52, /*height*/ 12,
    );

    overlay.begin_search();
    type_query(&mut overlay, "alpha");
    let editing = render_text(&mut overlay, area);
    overlay.handle_search_input_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    let accepted = render_text(&mut overlay, area);
    overlay.navigate_search_matches(search::MatchDirection::Next);
    let next = render_text(&mut overlay, area);

    assert_snapshot!(
        format!("--- editing ---\n{editing}--- accepted ---\n{accepted}--- next ---\n{next}"),
        @r"
    --- editing ---
    / T R A N S C R I P T / / / / / / / / / / / / / / / 
    alpha first                                         
                                                        
    middle                                              
    ALPHA second                                        
    ~                                                   
    ~                                                   
    ~                                                   
    ───────────────────────────────────────────── 100% ─
     Search › alpha 1/2                                 
     Type to search the full transcript                 
     enter to accept   esc to cancel                    
    --- accepted ---
    / T R A N S C R I P T / / / / / / / / / / / / / / / 
    alpha first                                         
                                                        
    middle                                              
    ALPHA second                                        
    ~                                                   
    ~                                                   
    ~                                                   
    ───────────────────────────────────────────── 100% ─
     Search: alpha [1/2]                                
     ↑/↓ to scroll   pgup/pgdn to page   home/end to jum
     / to search   n/shift + n to match   q to quit     
    --- next ---
    / T R A N S C R I P T / / / / / / / / / / / / / / / 
    alpha first                                         
                                                        
    middle                                              
    ALPHA second                                        
    ~                                                   
    ~                                                   
    ~                                                   
    ───────────────────────────────────────────── 100% ─
     Search: alpha [2/2]                                
     ↑/↓ to scroll   pgup/pgdn to page   home/end to jum
     / to search   n/shift + n to match   q to quit     
    "
    );
}

#[test]
fn cancelling_search_restores_the_pre_search_scroll_offset() {
    let mut overlay = search_overlay(vec![Arc::new(SearchTestCell {
        lines: (0..30)
            .map(|index| Line::from(format!("line-{index}")))
            .collect(),
    })]);
    overlay.view.scroll_offset = 11;
    overlay.begin_search();
    type_query(&mut overlay, "line-1");
    overlay.queue_pending_search_jump(/*width*/ 40);

    assert!(overlay.view.pending_scroll_row.is_some());
    overlay.handle_search_input_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(overlay.view.scroll_offset, 11);
    assert_eq!(overlay.view.pending_scroll_row, None);
}

#[test]
fn selected_match_inside_a_large_cell_is_scrolled_into_view() {
    let mut lines = (0..30)
        .map(|index| Line::from(format!("ordinary line {index}")))
        .collect::<Vec<_>>();
    lines[25] = Line::from("needle in a large output cell");
    let mut overlay = search_overlay(vec![Arc::new(SearchTestCell { lines })]);
    overlay.begin_search();
    type_query(&mut overlay, "needle");
    overlay.handle_search_input_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    let rendered = render_text(
        &mut overlay,
        Rect::new(
            /*x*/ 0, /*y*/ 0, /*width*/ 40, /*height*/ 10,
        ),
    );

    assert!(rendered.contains("needle in a large output cell"));
}

fn search_overlay(cells: Vec<Arc<dyn HistoryCell>>) -> TranscriptOverlay {
    TranscriptOverlay::new(cells, crate::keymap::RuntimeKeymap::defaults().pager)
}

fn type_query(overlay: &mut TranscriptOverlay, query: &str) {
    for ch in query.chars() {
        assert!(
            overlay.handle_search_input_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE,))
        );
    }
}

fn render_text(overlay: &mut TranscriptOverlay, area: Rect) -> String {
    let mut buffer = Buffer::empty(area);
    overlay.render(area, &mut buffer);
    (area.y..area.bottom())
        .map(|y| {
            let row = (area.x..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>();
            format!("{row}\n")
        })
        .collect()
}
