use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_core::wire::{Damaged, Writer};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::page::{DrawnPage, MOST_FIGURES_A_FILE, MOST_PAGES, MOST_PIXELS, PagesWanted};
use sift_proto::readout::{Readout, sound};
use sift_proto::wired::Wired;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST_VIEWS: u32 = MOST_PAGES + MOST_FIGURES_A_FILE;
const ROUNDS: u64 = 3000;
const DRAW: u8 = 12;
const DRAWN: u8 = 13;
const UNDRAWN: u8 = 14;
const CAUSES: [ReadingCause; 4] =
    [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];

fn wordless(numbers: impl IntoIterator<Item = u32>) -> Readout {
    let to_read = numbers.into_iter().map(|number| PageToRead::whole(number, ReadingCause::Wordless)).collect();
    Readout { to_read, ..Readout::of(Vec::new()) }
}

fn told(readout: Readout) -> Message {
    Message::Readouts { id: 3, readouts: vec![readout] }
}

fn figure(page: u32, part: u32, edges: [u8; 4]) -> Option<PageToRead> {
    let [left, bottom, right, top] = edges;
    let view = PageView { page, part, area: PageArea::new(left, bottom, right, top)? };
    Some(PageToRead { view, cause: ReadingCause::Figure, above: 3 })
}

fn draw(pages: Vec<u32>, longest: u16) -> Message {
    draw_views(pages.into_iter().map(PageView::whole).collect(), longest)
}

fn draw_views(pages: Vec<PageView>, longest: u16) -> Message {
    Message::Draw {
        call: Ticket { id: 5, urgent: false, budget_ms: 9 },
        name: "pack.zip".to_owned(),
        sent: Sent::Bytes(vec![1, 2, 3]),
        wanted: PagesWanted { within: "scans/quay.pdf".to_owned(), pages, longest },
    }
}

fn page_of(width: u32, height: u32, length: usize) -> Message {
    Message::Drawn { id: 7, page: DrawnPage { number: 2, part: 0, width, height, pixels: vec![9; length] } }
}

fn decoded(message: &Message) -> Result<Message, Damaged> {
    Message::decode(&message.encode())
}

#[test]
fn the_pages_to_read_of_every_cause_survive() {
    let to_read = (1..).zip(CAUSES).map(|(number, cause)| PageToRead::whole(number, cause)).collect();
    let message = told(Readout { to_read, ..Readout::of(Vec::new()) });
    assert_eq!(decoded(&message), Ok(message));
}

#[test]
fn the_figures_of_a_page_survive_beside_whole_pages_with_their_area_and_their_place() -> Tested {
    let whole = PageToRead::whole(2, ReadingCause::Unseen);
    let edges = [[0, 0, 1, 1], [0, 0, 128, 128], [127, 127, 128, 128]];
    let views = (1..).zip(edges).map(|(part, edges)| figure(3, part, edges)).collect::<Option<Vec<_>>>();
    let to_read = [vec![whole], views.ok_or("areas of a page")?, vec![figure(9, 7, [1, 2, 3, 4]).ok_or("an area")?]];
    let message = told(Readout { to_read: to_read.concat(), ..Readout::of(Vec::new()) });
    assert_eq!(decoded(&message), Ok(message));
    let wanted = draw_views(to_read.concat().into_iter().map(|page| page.view).collect(), 700);
    assert_eq!(decoded(&wanted), Ok(wanted));
    Ok(())
}

#[test]
fn a_figure_without_a_part_or_an_area_and_a_whole_page_with_a_part_are_refused() -> Tested {
    assert_eq!(
        [[3, 0, 3, 9], [0, 9, 3, 9], [0, 0, 129, 9], [0, 0, 9, 129]].map(|edges| figure(1, 1, edges)),
        [None; 4]
    );
    let sound_figure = figure(1, 1, [0, 0, 9, 9]).ok_or("an area")?;
    let bytes = told(Readout { to_read: vec![sound_figure], ..Readout::of(Vec::new()) }).encode();
    assert!(matches!(Message::decode(&bytes), Ok(Message::Readouts { .. })));
    let from_end = |place: usize| bytes.len().saturating_sub(place);
    for (place, byte) in [(4, 0), (3, 0), (2, 0), (7, 0)] {
        let mut changed = bytes.clone();
        *changed.get_mut(from_end(place)).ok_or("a byte")? = byte;
        assert_eq!(Message::decode(&changed), Err(Damaged), "{place} {byte}");
    }
    let nowhere = PageToRead { view: PageView { page: 0, ..sound_figure.view }, ..sound_figure };
    for pages in [
        vec![nowhere],
        vec![PageToRead { cause: ReadingCause::Figure, ..PageToRead::whole(1, ReadingCause::Unseen) }],
        vec![sound_figure; 2],
    ] {
        let readout = Readout { to_read: pages, ..Readout::of(Vec::new()) };
        assert_eq!(decoded(&told(readout)), Err(Damaged));
    }
    Ok(())
}

#[test]
fn an_unknown_cause_is_refused() {
    let mut bytes = told(wordless([1])).encode();
    if let Some(cause) = bytes.iter_mut().rev().nth(1) {
        *cause = 5;
    }
    assert_eq!(Message::decode(&bytes), Err(Damaged));
}

#[test]
fn pages_to_read_that_do_not_rise_from_one_are_unsound_and_refused() {
    for numbers in [vec![0], vec![0, 1], vec![2, 2], vec![3, 1]] {
        let readout = wordless(numbers.clone());
        assert_eq!(decoded(&told(readout.clone())), Err(Damaged), "{numbers:?}");
        assert_eq!(decoded(&draw(numbers.clone(), 9)), Err(Damaged), "{numbers:?}");
        assert!(!sound(&[readout]), "{numbers:?}");
    }
}

#[test]
fn as_many_pages_and_figures_as_a_file_may_hold_are_read_and_one_more_is_refused() {
    let whole = wordless(1..=MOST_VIEWS);
    let wanted = draw((1..=MOST_VIEWS).collect(), 9);
    assert!(sound(std::slice::from_ref(&whole)));
    assert_eq!(decoded(&told(whole.clone())), Ok(told(whole)));
    assert_eq!(decoded(&wanted), Ok(wanted));
    let beyond = wordless(1..=MOST_VIEWS + 1);
    assert!(!sound(std::slice::from_ref(&beyond)));
    assert_eq!(decoded(&told(beyond)), Err(Damaged));
    assert_eq!(decoded(&draw((1..=MOST_VIEWS + 1).collect(), 9)), Err(Damaged));
}

#[test]
fn a_longest_side_beyond_its_range_is_refused() {
    let request = |longest: u64| {
        let mut writer = Writer::default();
        writer.byte(DRAW);
        writer.number(5);
        writer.byte(0);
        writer.number(9);
        writer.text("quay.pdf");
        writer.byte(0);
        writer.bytes(&[]);
        writer.text("");
        writer.number(0);
        writer.number(longest);
        Message::decode(&writer.finish()).map(|message| message.encode().len())
    };
    assert_eq!(request(65_535), Ok(20));
    assert_eq!(request(65_536), Err(Damaged));
}

#[test]
fn a_drawn_page_holds_three_bytes_for_each_pixel_and_no_other_number() {
    let whole = page_of(5, 7, 105);
    assert_eq!(decoded(&whole), Ok(whole));
    for (width, height, length) in [(5, 7, 104), (5, 7, 106), (7, 7, 105), (0, 7, 0), (5, 0, 0), (0, 0, 0)] {
        assert_eq!(decoded(&page_of(width, height, length)), Err(Damaged), "{width} {height} {length}");
    }
}

#[test]
fn a_drawn_page_of_the_most_pixels_is_read_and_a_larger_one_is_refused() -> Result<(), std::num::TryFromIntError> {
    let bytes = usize::try_from(MOST_PIXELS)?.saturating_mul(3);
    let whole = page_of(2048, 2048, bytes);
    assert_eq!(decoded(&whole), Ok(whole));
    assert_eq!(decoded(&page_of(MOST_PIXELS + 1, 1, bytes + 3)), Err(Damaged));
    for (width, height) in [(1 << 16, 1 << 16), (u32::MAX, u32::MAX), (u32::MAX, 1)] {
        assert_eq!(decoded(&page_of(width, height, 0)), Err(Damaged), "{width} {height}");
        assert_eq!(decoded(&page_of(width, height, 3)), Err(Damaged), "{width} {height}");
    }
    Ok(())
}

#[test]
fn the_reason_for_a_page_not_drawn_holds_at_most_1024_bytes() {
    let undrawn = |length: usize| Message::Undrawn { id: 1, number: 2, part: 0, reason: "r".repeat(length) };
    assert_eq!(decoded(&undrawn(1024)), Ok(undrawn(1024)));
    assert_eq!(decoded(&undrawn(1025)), Err(Damaged));
}

fn valid(seeded: &mut Seeded) -> Message {
    let count = u32::try_from(seeded.below(4)).unwrap_or(0);
    match seeded.below(4) {
        0 => draw((1..=count).collect(), 1540),
        1 if count > 1 => {
            let views = [figure(count, 1, [0, 1, 2, 3]), figure(count, 4, [9, 9, 128, 128])];
            draw_views(views.into_iter().flatten().map(|figure| figure.view).collect(), 900)
        }
        1 => page_of(count, 2, usize::try_from(count).unwrap_or(0).saturating_mul(6)),
        2 => Message::Undrawn { id: seeded.draw(), number: count, part: 0, reason: seeded.words(2) },
        _ => told(wordless(1..=count)),
    }
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    if seeded.below(3) == 0 {
        let tag = [DRAW, DRAWN, UNDRAWN].get(usize::try_from(seeded.below(3)).unwrap_or(0)).copied();
        let length = usize::try_from(seeded.below(40)).unwrap_or(0);
        return [vec![tag.unwrap_or(DRAW)], seeded.bytes(length)].concat();
    }
    let mut bytes = valid(seeded).encode();
    let place = usize::try_from(seeded.below(u64::try_from(bytes.len()).unwrap_or(1))).unwrap_or(0);
    let change = u8::try_from(seeded.below(256)).unwrap_or(0);
    if let Some(byte) = bytes.get_mut(place) {
        *byte ^= change;
    }
    bytes
}

fn within_bounds(message: &Message) -> bool {
    if let Message::Drawn { page, .. } = message {
        let pixels = u64::from(page.width).saturating_mul(u64::from(page.height));
        let bytes = u64::try_from(page.pixels.len());
        return (1..=u64::from(MOST_PIXELS)).contains(&pixels) && bytes == Ok(pixels.saturating_mul(3));
    }
    if let Message::Draw { wanted, .. } = message {
        return wanted.pages.is_sorted_by(|one, next| (one.page, one.part) < (next.page, next.part))
            && wanted.pages.iter().all(|view| view.page > 0);
    }
    if let Message::Readouts { readouts, .. } = message { sound(readouts) } else { true }
}

#[test]
fn hostile_pages_are_read_or_refused() {
    let mut seeded = Seeded::new(0x51f7);
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let body = hostile(&mut seeded);
        let Ok(message) = Message::decode(&body) else { continue };
        if !within_bounds(&message) || Message::decode(&message.encode()).as_ref() != Ok(&message) {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<u64>::new());
}
