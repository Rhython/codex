use super::*;
use pretty_assertions::assert_eq;

#[test]
fn copy_toast_expires_three_seconds_after_it_is_shown() {
    let now = Instant::now();
    let mut toast = FullscreenCopyToast::default();
    toast.show_at(/*char_count*/ 148, now);

    assert_eq!(
        toast.next_deadline_delay_at(now),
        Some(Duration::from_secs(/*secs*/ 3))
    );
    assert_eq!(
        toast.next_deadline_delay_at(now + Duration::from_millis(/*millis*/ 2_999)),
        Some(Duration::from_millis(/*millis*/ 1))
    );
    assert_eq!(
        toast.next_deadline_delay_at(now + Duration::from_secs(/*secs*/ 3)),
        None
    );
}
