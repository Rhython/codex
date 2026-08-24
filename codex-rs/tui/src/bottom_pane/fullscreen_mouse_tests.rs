use super::*;

#[test]
fn length_prefixed_item_ids_do_not_alias_delimited_parts() {
    assert_ne!(
        FullscreenPopupItemId::from_parts("kind", &["a:b"]),
        FullscreenPopupItemId::from_parts("kind", &["a", "b"])
    );
}
