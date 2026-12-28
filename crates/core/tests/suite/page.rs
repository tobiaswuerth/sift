use sift_core::page::{DecoderTask, PageArea, PageEnd, PageTask, PageView, ReadingCause};
use sift_core::wire::Damaged;

#[test]
fn a_cause_a_task_and_an_end_are_read_back_from_their_own_byte_and_every_other_byte_is_refused() {
    let causes = [
        ReadingCause::Wordless,
        ReadingCause::Unseen,
        ReadingCause::Garbled,
        ReadingCause::Pictured,
        ReadingCause::Figure,
    ];
    assert_eq!(causes.map(ReadingCause::tag), [0, 1, 2, 3, 4]);
    assert_eq!([0, 1, 2, 3, 4].map(ReadingCause::of), causes.map(Ok));
    let tasks = [PageTask::Page, PageTask::Figure];
    assert_eq!(tasks.map(PageTask::tag), [0, 1]);
    assert_eq!([0, 1].map(PageTask::of), tasks.map(Ok));
    let ends = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];
    assert_eq!(ends.map(PageEnd::tag), [0, 1, 2]);
    assert_eq!([0, 1, 2].map(PageEnd::of), ends.map(Ok));
    for byte in 2..=u8::MAX {
        assert_eq!(PageTask::of(byte), Err(Damaged), "{byte}");
    }
    for byte in 3..=u8::MAX {
        assert_eq!(PageEnd::of(byte), Err(Damaged), "{byte}");
    }
    for byte in 5..=u8::MAX {
        assert_eq!(ReadingCause::of(byte), Err(Damaged), "{byte}");
    }
}

#[test]
fn an_area_of_a_page_has_two_sides_within_the_page() {
    let area = |left, bottom, right, top| PageArea::new(left, bottom, right, top);
    assert_eq!(area(0, 0, 128, 128), Some(PageArea::WHOLE));
    for (left, bottom, right, top) in
        [(3, 0, 3, 9), (4, 0, 3, 9), (0, 9, 3, 9), (0, 10, 3, 9), (0, 0, 129, 9), (0, 0, 9, 129)]
    {
        assert_eq!(area(left, bottom, right, top), None, "{left} {bottom} {right} {top}");
    }
    let measured = area(1, 2, 31, 6).map(|area| (area.wide(), area.high(), area.size()));
    assert_eq!((measured, PageArea::WHOLE.size()), (Some((30, 4, 120)), 16_384));
}

#[test]
fn an_area_widens_up_to_the_edges_of_its_page() {
    let widened =
        |edges: [u8; 4], by| PageArea::new(edges[0], edges[1], edges[2], edges[3]).map(|area| area.widened(by));
    assert_eq!(widened([5, 6, 9, 10], 2), PageArea::new(3, 4, 11, 12));
    assert_eq!(widened([1, 0, 127, 126], 2), PageArea::new(0, 0, 128, 128));
    assert_eq!(widened([5, 6, 9, 10], u8::MAX), Some(PageArea::WHOLE));
}

#[test]
fn a_whole_page_is_read_as_a_page_and_a_part_of_one_as_a_figure() {
    let whole = PageView::whole(7);
    assert_eq!((whole.page, whole.part, whole.area, whole.task()), (7, 0, PageArea::WHOLE, PageTask::Page));
    assert_eq!(PageView { part: 1, ..whole }.task(), PageTask::Figure);
}

#[test]
fn a_task_of_a_decoder_is_read_back_from_its_own_byte_and_every_other_byte_is_refused() {
    let tasks = [DecoderTask::Text, DecoderTask::Table, DecoderTask::Formula, DecoderTask::Chart, DecoderTask::Picture];
    assert_eq!(tasks.map(DecoderTask::tag), [0, 1, 2, 3, 4]);
    assert_eq!([0, 1, 2, 3, 4].map(DecoderTask::of), tasks.map(Ok));
    for byte in 5..=u8::MAX {
        assert_eq!(DecoderTask::of(byte), Err(Damaged), "{byte}");
    }
}
