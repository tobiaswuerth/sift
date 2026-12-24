use sift_core::hash::ContentHash;
use sift_core::page::{PageEnd, PageToRead, ReadingCause};
use sift_store::records::{PageKey, PageOutcome, PageRecord, PageSpan, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::pages::page_read;
use sift_testkit::seeded::Seeded;

use crate::layering::content;

fn asked(pages: &[(u32, ReadingCause)]) -> Vec<PageToRead> {
    pages.iter().map(|(number, cause)| PageToRead { number: *number, cause: *cause }).collect()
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
    assert_eq!(noted.totals().waiting, 6);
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
fn a_document_counts_its_own_pages_and_itself_only_where_it_has_such_pages() {
    let pages = asked(&[(1, ReadingCause::Pictured), (3, ReadingCause::Pictured)]);
    let noted = document().awaiting(&pages, &[read(3, PageEnd::Whole)]);
    let expected = PageTotals {
        textless: PageSum { documents: 1, pages: 9 },
        unread: PageSum { documents: 1, pages: 2 },
        waiting: 1,
        read: 1,
        cut: 0,
        refused: 0,
    };
    assert_eq!(noted.totals(), expected);
    let bare = PagedDocument { content: ContentHash::default(), pages: 7, ..PagedDocument::default() };
    assert_eq!(bare.totals(), PageTotals::default());
}

fn drawn(random: &mut Seeded) -> PageTotals {
    let mut sum = || PageSum { documents: random.below(50), pages: random.below(5_000) };
    let (textless, unread) = (sum(), sum());
    let mut count = || random.below(900);
    PageTotals { textless, unread, waiting: count(), read: count(), cut: count(), refused: count() }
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
        waiting: u64::MAX,
        read: u64::MAX,
        cut: u64::MAX,
        refused: u64::MAX,
    };
    assert_eq!(most.plus(most, u64::MAX), most);
    assert_eq!(PageTotals::default().minus(most, u64::MAX), PageTotals::default());
}
