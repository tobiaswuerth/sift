use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_store::records::{PageKey, PageOutcome, PageRecord, PagedDocument};
use sift_store::totals::{PageSum, PageTotals};
use sift_testkit::pages::page_read;
use sift_testkit::seeded::Seeded;

use crate::layering::content;

fn read(page: u32, end: PageEnd) -> PageRecord {
    page_read(content(1), page, end)
}

fn refused(page: u32) -> PageRecord {
    let outcome = PageOutcome::Refused { picture: None, reason: "is too large".to_owned() };
    PageRecord { outcome, ..read(page, PageEnd::Whole) }
}

fn document() -> PagedDocument {
    PagedDocument { content: content(1), pages: 40, without: 9, unread: 2, ..PagedDocument::default() }
}

#[test]
fn a_document_counts_what_its_records_tell_of_pages_and_figures_and_nothing_twice() {
    let figure = PageRecord { key: PageKey { content: content(1), page: 1, part: 1 }, ..read(1, PageEnd::Whole) };
    let owed = PageRecord { outcome: PageOutcome::Owed { picture: content(5) }, ..read(5, PageEnd::Whole) };
    assert_eq!(owed.picture(), Some(&content(5)));
    let read_so_far = [read(1, PageEnd::Whole), figure, read(2, PageEnd::AtBound), read(3, PageEnd::InLoop)];
    let records: Vec<PageRecord> = read_so_far.into_iter().chain([refused(4), owed]).collect();
    let told = document().told(&records);
    assert_eq!((told.read, told.cut, told.refused), (2, 2, 1));
    assert_eq!((told.pages, told.without, told.unread), (40, 9, 2));
    assert_eq!(told.clone().told(&records), told);
    assert_eq!(told.told(&[]), document());
}

#[test]
fn a_document_counts_its_own_pages_and_itself_only_where_it_has_such_pages() {
    let noted = PagedDocument { owed: 3, left_out: 4, ..document() }.told(&[read(3, PageEnd::Whole)]);
    let expected = PageTotals {
        textless: PageSum { documents: 1, pages: 9 },
        unread: PageSum { documents: 1, pages: 2 },
        owed: PageSum { documents: 1, pages: 3 },
        read: 1,
        cut: 0,
        refused: 0,
        left_out: PageSum { documents: 1, pages: 4 },
    };
    assert_eq!(noted.totals(), expected);
    let bare = PagedDocument { content: ContentHash::default(), pages: 7, ..PagedDocument::default() };
    assert_eq!(bare.totals(), PageTotals::default());
}

fn drawn(random: &mut Seeded) -> PageTotals {
    let mut sum = || PageSum { documents: random.below(50), pages: random.below(5_000) };
    let (textless, unread, owed, left_out) = (sum(), sum(), sum(), sum());
    let mut count = || random.below(900);
    PageTotals { textless, unread, owed, read: count(), cut: count(), refused: count(), left_out }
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
        owed: full,
        read: u64::MAX,
        cut: u64::MAX,
        refused: u64::MAX,
        left_out: full,
    };
    assert_eq!(most.plus(most, u64::MAX), most);
    assert_eq!(PageTotals::default().minus(most, u64::MAX), PageTotals::default());
}
