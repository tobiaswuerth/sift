use std::collections::BTreeMap;

use sift_core::hash::ContentHash;
use sift_core::page::{PageArea, PageEnd, PageToRead, PageView, ReadingCause};
use sift_store::records::{PageDrawing, PageKey, PageOutcome, PageRecord, PageSpan, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::pages::page_read;
use sift_testkit::seeded::Seeded;

use crate::layering::content;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn asked(pages: &[(u32, ReadingCause)]) -> Vec<PageToRead> {
    pages.iter().map(|(number, cause)| PageToRead::whole(*number, *cause)).collect()
}

const fn span(first: u32, last: u32, cause: ReadingCause) -> PageSpan {
    PageSpan { first, last, cause }
}

fn refused(page: u32) -> PageRecord {
    PageRecord { outcome: PageOutcome::Refused { reason: "is too large".to_owned() }, ..read(page, PageEnd::Whole) }
}

fn read(page: u32, end: PageEnd) -> PageRecord {
    page_read(content(1), page, end)
}

fn document() -> PagedDocument {
    PagedDocument { content: content(1), pages: 40, without: 9, unread: 2, ..PagedDocument::default() }
}

#[test]
fn pages_that_follow_one_another_for_one_cause_wait_as_one_span() {
    let (wordless, garbled) = (ReadingCause::Wordless, ReadingCause::Garbled);
    let pages = [(1, wordless), (2, wordless), (3, garbled), (4, garbled), (6, garbled), (u32::MAX, garbled)];
    let noted = document().awaiting(&asked(&pages), &[]);
    let spans = [span(1, 2, wordless), span(3, 4, garbled), span(6, 6, garbled), span(u32::MAX, u32::MAX, garbled)];
    assert_eq!(noted.waiting, spans);
    assert_eq!(noted.totals().waiting, PageSum { documents: 1, pages: 6 });
}

#[test]
fn what_was_read_of_an_earlier_drawing_than_the_document_was_noted_by_does_not_count_and_all_since_does() {
    let pages = asked(&[1, 2, 3, 4].map(|number| (number, ReadingCause::Unseen)));
    let drawn = |page, version| {
        let earlier = read(page, PageEnd::Whole);
        PageRecord { drawing: PageDrawing { version, ..earlier.drawing }, ..earlier }
    };
    let noted = PagedDocument { drawing: 5, ..document() }.awaiting(&pages, &[]);
    let told = noted.advanced(&[drawn(1, 4), drawn(2, 5), drawn(3, 6)]);
    assert_eq!((told.read, told.drawing), (2, 5));
    assert_eq!(told.waiting, [span(1, 1, ReadingCause::Unseen), span(4, 4, ReadingCause::Unseen)]);
}

#[test]
fn a_page_that_was_read_or_refused_waits_no_more_and_a_part_of_a_page_says_nothing_of_the_page() {
    let pages = asked(&[1, 2, 3, 4, 5, 6].map(|number| (number, ReadingCause::Unseen)));
    let part = |page| PageRecord { key: PageKey { content: content(1), page, part: 1 }, ..read(page, PageEnd::Whole) };
    let kept = [
        read(1, PageEnd::Whole),
        read(2, PageEnd::AtBound),
        read(3, PageEnd::InLoop),
        refused(4),
        part(5),
        read(9, PageEnd::Whole),
    ];
    let noted = document().awaiting(&pages, &kept);
    assert_eq!((noted.read, noted.cut, noted.refused), (1, 2, 1));
    assert_eq!(noted.waiting, [span(5, 6, ReadingCause::Unseen)]);
    let again = noted.clone().awaiting(&pages, &kept);
    assert_eq!(again, noted);
}

#[test]
fn a_document_read_further_waits_for_what_is_left_of_its_spans() {
    let (unseen, wordless) = (ReadingCause::Unseen, ReadingCause::Wordless);
    let waiting = vec![span(1, 9, unseen), span(10, 10, wordless), span(u32::MAX - 1, u32::MAX, unseen)];
    let noted = PagedDocument { waiting, refused: 1, ..document() };
    let part = PageRecord { key: PageKey { content: content(1), page: 7, part: 1 }, ..refused(7) };
    let told = [
        read(1, PageEnd::Whole),
        refused(4),
        read(5, PageEnd::InLoop),
        part,
        refused(10),
        read(u32::MAX, PageEnd::Whole),
    ];
    let further = noted.advanced(&told);
    let left = [span(2, 3, unseen), span(6, 9, unseen), span(u32::MAX - 1, u32::MAX - 1, unseen)];
    assert_eq!((further.waiting.as_slice(), further.read, further.cut, further.refused), (left.as_slice(), 2, 1, 3));
    assert_eq!((further.pages, further.without, further.unread), (40, 9, 2));
    let again = [read(4, PageEnd::Whole), read(1, PageEnd::Whole)];
    let second = further.advanced(&again);
    assert_eq!((second.waiting.as_slice(), second.read, second.refused), (left.as_slice(), 2, 0));
}

fn records(random: &mut Seeded) -> Vec<PageRecord> {
    let mut drawn = BTreeMap::new();
    for _ in 0..random.below(12) {
        let page = u32::try_from(random.below(16)).unwrap_or(0).saturating_add(1);
        let record = match random.below(3) {
            0 => refused(page),
            1 => read(page, PageEnd::AtBound),
            _ => read(page, PageEnd::Whole),
        };
        drawn.insert(page, record);
    }
    drawn.into_values().collect()
}

#[test]
fn reading_on_step_by_step_gives_the_row_that_all_records_give_at_once() {
    let mut random = Seeded::new(5_870);
    let pages = asked(&[1, 2, 3, 4, 7, 8, 9, 12, 13, 14, 15, 16].map(|number| (number, ReadingCause::Garbled)));
    for round in 0..300 {
        let mut known = BTreeMap::new();
        let mut step = document().awaiting(&pages, &[]);
        for _ in 0..random.below(5) {
            let asked = records(&mut random).into_iter().filter(|record| {
                pages.iter().any(|page| (page.view.page, page.view.part) == (record.key.page, record.key.part))
            });
            known.extend(asked.map(|record| ((record.key.page, record.key.part), record)));
            let every: Vec<PageRecord> = known.values().cloned().collect();
            step = step.advanced(&every);
            assert_eq!(step, document().awaiting(&pages, &every), "round {round}");
        }
    }
}

#[test]
fn figures_wait_are_read_and_counted_like_pages_and_a_whole_page_says_nothing_of_them() -> Tested {
    let area = PageArea::new(1, 2, 30, 40).ok_or("an area")?;
    let figure = |page, part| PageToRead { view: PageView { page, part, area }, cause: ReadingCause::Figure, above: 2 };
    let pages = [asked(&[(1, ReadingCause::Unseen)]), vec![figure(2, 1), figure(2, 2), figure(3, 1)]].concat();
    let noted = PagedDocument { left_out: 4, ..document() }.awaiting(&pages, &[read(2, PageEnd::Whole)]);
    assert_eq!((noted.waiting.len(), noted.figures.len(), noted.read), (1, 3, 0));
    let totals = noted.totals();
    assert_eq!((totals.waiting.pages, totals.left_out), (4, PageSum { documents: 1, pages: 4 }));
    let at = |record: PageRecord, part| PageRecord { key: PageKey { part, ..record.key }, ..record };
    let first = [read(1, PageEnd::Whole), at(read(2, PageEnd::Whole), 2), at(refused(3), 1)];
    let further = noted.advanced(&first);
    assert_eq!((further.read, further.refused, further.to_place()), (2, 1, 0));
    assert_eq!(further.figures, [figure(2, 1).view]);
    let whole = further.advanced(&[first.to_vec(), vec![at(read(2, PageEnd::AtBound), 1)]].concat());
    assert_eq!((whole.figures.len(), whole.to_place(), whole.totals().waiting.pages), (0, 3, 0));
    Ok(())
}

#[test]
fn what_was_read_of_another_place_on_a_page_tells_nothing_of_a_figure() -> Tested {
    let (low, high) = (PageArea::new(8, 8, 64, 32).ok_or("low")?, PageArea::new(8, 40, 64, 64).ok_or("high")?);
    let figure =
        |part, area| PageToRead { view: PageView { page: 2, part, area }, cause: ReadingCause::Figure, above: 0 };
    let kept = |part, area| {
        let whole = read(2, PageEnd::Whole);
        PageRecord { key: PageKey { part, ..whole.key }, drawing: PageDrawing { area, ..whole.drawing }, ..whole }
    };
    let noted = document().awaiting(&[figure(1, high), figure(2, low)], &[kept(1, low), kept(2, low)]);
    assert_eq!((noted.figures.as_slice(), noted.read), ([figure(1, high).view].as_slice(), 1));
    Ok(())
}

#[test]
fn a_document_awaits_the_pages_and_the_figures_that_are_left() -> Tested {
    let area = PageArea::new(1, 2, 30, 40).ok_or("an area")?;
    let figures = [(2, 1), (4, 3)].map(|(page, part)| PageView { page, part, area }).to_vec();
    let waiting = vec![span(2, 4, ReadingCause::Unseen), span(9, 9, ReadingCause::Unseen)];
    let noted = PagedDocument { waiting, figures, ..document() };
    let awaited = |part: u32| -> Vec<u32> {
        (1..=10).filter(|page| PageKey { content: content(1), page: *page, part }.awaited_by(&noted)).collect()
    };
    assert_eq!([awaited(0), awaited(1), awaited(2), awaited(3)], [vec![2, 3, 4, 9], vec![2], vec![], vec![4]]);
    Ok(())
}

#[test]
fn a_document_counts_its_own_pages_and_itself_only_where_it_has_such_pages() {
    let pages = asked(&[(1, ReadingCause::Pictured), (3, ReadingCause::Pictured)]);
    let noted = document().awaiting(&pages, &[read(3, PageEnd::Whole)]);
    let expected = PageTotals {
        textless: PageSum { documents: 1, pages: 9 },
        unread: PageSum { documents: 1, pages: 2 },
        waiting: PageSum { documents: 1, pages: 1 },
        read: 1,
        cut: 0,
        refused: 0,
        to_place: PageSum { documents: 0, pages: 0 },
        left_out: PageSum { documents: 0, pages: 0 },
    };
    assert_eq!(noted.totals(), expected);
    let bare = PagedDocument { content: ContentHash::default(), pages: 7, ..PagedDocument::default() };
    assert_eq!(bare.totals(), PageTotals::default());
}

fn drawn(random: &mut Seeded) -> PageTotals {
    let mut sum = || PageSum { documents: random.below(50), pages: random.below(5_000) };
    let (textless, unread, waiting) = (sum(), sum(), sum());
    let (to_place, left_out) = (sum(), sum());
    let mut count = || random.below(900);
    PageTotals { textless, unread, waiting, read: count(), cut: count(), refused: count(), to_place, left_out }
}

#[test]
fn totals_given_and_taken_back_in_any_order_leave_what_was_there() {
    let mut random = Seeded::new(5_860);
    for round in 0..200 {
        let (one, two, three) = (drawn(&mut random), drawn(&mut random), drawn(&mut random));
        let (times, other) = (random.below(9), random.below(9));
        let all = one.plus(two, times).plus(three, other);
        assert_eq!(all, one.plus(three, other).plus(two, times), "round {round}");
        assert_eq!(all.minus(two, times).minus(three, other), one, "round {round}");
        assert_eq!((one.plus(two, 0), one.minus(two, 0)), (one, one), "round {round}");
        let doubled = one.plus(two, 1).plus(two, 1);
        assert_eq!(doubled, one.plus(two, 2), "round {round}");
    }
}

#[test]
fn totals_never_pass_their_ends() {
    let full = PageSum { documents: u64::MAX, pages: u64::MAX };
    let most = PageTotals {
        textless: full,
        unread: full,
        waiting: full,
        read: u64::MAX,
        cut: u64::MAX,
        refused: u64::MAX,
        to_place: full,
        left_out: full,
    };
    assert_eq!(most.plus(most, u64::MAX), most);
    assert_eq!(PageTotals::default().minus(most, u64::MAX), PageTotals::default());
}

fn standing(waiting: u32, read: u64, cut: u64, placed: u64) -> PagedDocument {
    let asked: Vec<PageToRead> =
        (1..=waiting).map(|number| PageToRead::whole(number, ReadingCause::Wordless)).collect();
    PagedDocument { read, cut, placed, ..document().awaiting(&asked, &[]) }
}

#[test]
fn a_document_is_due_once_all_its_pages_are_done_and_a_long_one_at_32_and_whenever_the_number_doubled() {
    let to_place = |waiting, read, cut, placed| standing(waiting, read, cut, placed).to_place();
    assert_eq!(
        [to_place(1, 30, 1, 0), to_place(1, 30, 2, 0), to_place(0, 1, 0, 0), to_place(0, 0, 0, 0)],
        [0, 32, 1, 0]
    );
    assert_eq!([to_place(9, 63, 0, 32), to_place(9, 60, 4, 32), to_place(0, 33, 0, 32)], [0, 32, 1]);
    assert_eq!([to_place(9, 32, 0, 32), to_place(0, 40, 2, 42)], [0, 0]);
    let totals = standing(0, 5, 2, 3).totals();
    assert_eq!(totals.to_place, PageSum { documents: 1, pages: 4 });
}

#[test]
fn a_document_of_any_length_is_written_with_less_than_three_times_its_pages() {
    for pages in (1..=140_u32).chain([255, 256, 257, 511, 512, 513, 20_000]) {
        let (mut placed, mut written) = (0, 0);
        for read in 1..=u64::from(pages) {
            let row = standing(u32::from(read < u64::from(pages)), read, 0, placed);
            if row.to_place() > 0 {
                (placed, written) = (read, written + read);
            }
        }
        assert_eq!(placed, u64::from(pages));
        assert!(written < 3 * u64::from(pages), "{pages} pages: {written} written");
    }
}

#[test]
fn what_the_text_has_taken_in_stays_when_further_pages_are_read() {
    let pages = asked(&[(1, ReadingCause::Unseen), (2, ReadingCause::Unseen)]);
    let first = PagedDocument { placed: 1, ..document() }.awaiting(&pages, &[read(1, PageEnd::Whole)]);
    assert_eq!((first.placed, first.to_place()), (1, 0));
    let second = first.advanced(&[read(1, PageEnd::Whole), read(2, PageEnd::AtBound)]);
    assert_eq!((second.placed, second.to_place()), (1, 1));
}
