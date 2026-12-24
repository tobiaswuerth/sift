use sift_core::page::{PageEnd, PageTask, ReadingCause};
use sift_core::wire::Damaged;

#[test]
fn a_cause_a_task_and_an_end_are_read_back_from_their_own_byte_and_every_other_byte_is_refused() {
    let causes = [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];
    assert_eq!(causes.map(ReadingCause::tag), [0, 1, 2, 3]);
    assert_eq!([0, 1, 2, 3].map(ReadingCause::of), causes.map(Ok));
    assert_eq!((PageTask::Page.tag(), PageTask::of(0)), (0, Ok(PageTask::Page)));
    let ends = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];
    assert_eq!(ends.map(PageEnd::tag), [0, 1, 2]);
    assert_eq!([0, 1, 2].map(PageEnd::of), ends.map(Ok));
    for byte in 1..=u8::MAX {
        assert_eq!(PageTask::of(byte), Err(Damaged), "{byte}");
    }
    for byte in 3..=u8::MAX {
        assert_eq!(PageEnd::of(byte), Err(Damaged), "{byte}");
    }
    for byte in 4..=u8::MAX {
        assert_eq!(ReadingCause::of(byte), Err(Damaged), "{byte}");
    }
}
