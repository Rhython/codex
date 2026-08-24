use super::*;
use pretty_assertions::assert_eq;
use ratatui::style::Modifier;

#[test]
fn case_insensitive_ranges_map_unicode_lowercase_expansion_to_source() {
    assert_eq!(
        case_insensitive_ranges("İstanbul İ", "i"),
        vec![0..2, 10..12]
    );
}

#[test]
fn search_editor_accepts_unicode_and_cancel_restores_scroll_anchor() {
    let mut search = TranscriptSearch::default();
    search.begin(/*prior_scroll_offset*/ 42);

    assert_eq!(
        search.handle_input_key(KeyEvent::new(KeyCode::Char('界'), KeyModifiers::NONE)),
        InputOutcome::QueryChanged
    );
    assert_eq!(search.draft_query(), Some("界"));
    assert_eq!(search.draft_cursor(), Some("界".len()));
    assert_eq!(
        search.handle_input_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        InputOutcome::Cancelled {
            prior_scroll_offset: 42
        }
    );
    assert!(!search.is_editing());
}

#[test]
fn navigation_wraps_across_accepted_matches() {
    let mut search = TranscriptSearch::default();
    search.begin(/*prior_scroll_offset*/ 0);
    search.handle_input_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    search.set_draft_matches(vec![test_match(0), test_match(1)]);
    search.handle_input_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

    assert_eq!(search.effective_selected_match(), Some(&test_match(0)));
    assert!(search.navigate(MatchDirection::Previous));
    assert_eq!(search.effective_selected_match(), Some(&test_match(1)));
    assert!(search.navigate(MatchDirection::Next));
    assert_eq!(search.effective_selected_match(), Some(&test_match(0)));
}

#[test]
fn highlight_marks_every_match_and_reverses_the_selected_match() {
    let lines = vec![HyperlinkLine::new(Line::from(vec![
        Span::from("alpha "),
        Span::from("ALPHA"),
    ]))];
    let highlighted = highlight_lines(
        lines,
        Some(&SearchHighlight {
            query: Arc::from("alpha"),
            selected_occurrence: Some(1),
        }),
    );
    let modifiers = highlighted[0]
        .line
        .spans
        .iter()
        .map(|span| span.style.add_modifier)
        .collect::<Vec<_>>();

    assert!(modifiers[0].contains(Modifier::UNDERLINED));
    assert!(!modifiers[0].contains(Modifier::REVERSED));
    assert!(modifiers[2].contains(Modifier::UNDERLINED));
    assert!(modifiers[2].contains(Modifier::REVERSED));
}

#[test]
fn occurrence_row_finds_a_match_below_wrapped_content() {
    let lines = vec![
        HyperlinkLine::from("one two three four"),
        HyperlinkLine::from("target"),
    ];

    assert_eq!(
        occurrence_row(
            &lines, "target", /*target_occurrence*/ 0, /*width*/ 8
        ),
        Some(3)
    );
}

fn test_match(source_ordinal: usize) -> SearchMatch {
    SearchMatch {
        source: SearchSource::LiveTail { revision: 1 },
        line_index: 0,
        byte_range: source_ordinal..source_ordinal + 1,
        source_ordinal,
    }
}
