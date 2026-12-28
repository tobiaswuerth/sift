use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::page::DrawnPage;
use sift_testkit::seeded::Seeded;

use crate::office::Tested;
use crate::pdf_hostile::mutated;
use crate::pdf_kit::{Pdf, Sheet, drawn_of, drawn_via, first_page, real_library, stream, undrawn, wanted};
use crate::zipped::archive;

const LETTER_PAGE: &str = "/MediaBox [0 0 612 792]";
const OVERPAINTED: &str = "paints its area more than 1,024 times over";
const TOO_NARROW: &str = "is less than one pixel wide at the size asked for";
const ROUNDS: usize = 200;

fn drawn(sheet: Sheet<'_>) -> Tested<DrawnPage> {
    first_page(sheet.bytes(), 154)
}

fn assert_refused(sheet: Sheet<'_>, reason: &str) -> Tested<()> {
    let answers = drawn_of("quay.pdf", Sent::Bytes(sheet.bytes()), wanted("", &[1], 154))?;
    assert_eq!(answers, vec![undrawn(1, reason)]);
    Ok(())
}

const fn painted(content: &str) -> Sheet<'_> {
    Sheet { boxes: LETTER_PAGE, resources: "", content, more: Vec::new() }
}

fn form(entries: &str, content: &str) -> Vec<u8> {
    stream(&format!("/Type /XObject /Subtype /Form /BBox [0 0 61200 79200] {entries}"), content.as_bytes())
}

#[test]
fn a_page_may_paint_its_area_1024_times_and_not_once_more() -> Tested<()> {
    let whole = "0 0 612 792 re f\n";
    assert_eq!(drawn(painted(&whole.repeat(1024)))?.height, 154);
    assert_refused(painted(&whole.repeat(1025)), OVERPAINTED)
}

#[test]
fn a_shape_far_larger_than_the_page_counts_as_the_page() -> Tested<()> {
    let vast = "-90000 -90000 180000 180000 re f\n";
    assert_eq!(drawn(painted(&vast.repeat(1024)))?.height, 154);
    assert_refused(painted(&vast.repeat(1025)), OVERPAINTED)
}

fn diagonals(count: usize) -> String {
    "0 0 m 306 792 l S\n".repeat(count)
}

#[test]
fn a_hatched_drawing_is_drawn() -> Tested<()> {
    assert_eq!(drawn(painted(&diagonals(2_100)))?.height, 154);
    let clipped = format!("100 100 50 50 re W n {}", diagonals(20_000));
    assert_eq!(drawn(painted(&clipped))?.height, 154);
    Ok(())
}

#[test]
fn lines_count_by_their_length_alone_and_in_one_path() -> Tested<()> {
    assert_refused(painted(&diagonals(20_000)), OVERPAINTED)?;
    let one_path = |lines: usize| format!("{} S", "0 400 m 612 400 l\n".repeat(lines));
    assert_eq!(drawn(painted(&one_path(1_000)))?.height, 154);
    assert_refused(painted(&one_path(20_000)), OVERPAINTED)?;
    let closed = |lines: usize| format!("{} S", "0 400 m 306 400 l h\n".repeat(lines));
    assert_eq!(drawn(painted(&closed(11_000)))?.height, 154);
    assert_refused(painted(&closed(11_500)), OVERPAINTED)?;
    let curves = |lines: usize| format!("{} S", "0 400 m 100 400 400 400 612 400 c\n".repeat(lines));
    assert_eq!(drawn(painted(&curves(11_000)))?.height, 154);
    assert_refused(painted(&curves(11_500)), OVERPAINTED)
}

#[test]
fn a_line_as_wide_as_the_page_counts_as_the_page_and_a_filled_outline_twice() -> Tested<()> {
    let wide = "2000 w 0 400 m 612 400 l S\n";
    assert_eq!(drawn(painted(&wide.repeat(1024)))?.height, 154);
    assert_refused(painted(&wide.repeat(1025)), OVERPAINTED)?;
    let outlined = "2000 w 0 0 612 792 re B\n";
    assert_refused(painted(&outlined.repeat(600)), OVERPAINTED)
}

#[test]
fn a_shape_counts_by_the_part_its_clip_lets_through() -> Tested<()> {
    let clipped = |clip: &str, steps: usize| format!("q {clip} 0 0 612 792 re f Q\n").repeat(steps);
    assert_eq!(drawn(painted(&clipped("0 0 612 8 re W n", 50_000)))?.height, 154);
    assert_eq!(drawn(painted(&clipped("0 0 612 400 re W n 0 392 612 400 re W n", 50_000)))?.height, 154);
    assert_eq!(drawn(painted(&clipped("700 0 50 50 re W n", 5_000)))?.height, 154);
    assert_refused(painted(&clipped("-10 -10 700 900 re W n", 1_025)), OVERPAINTED)
}

#[test]
fn a_filled_shape_counts_by_its_edges_where_they_outweigh_its_area() -> Tested<()> {
    let spikes = |count: usize| format!("{} f", "0 0 m 612 792 l 612 0 l h\n".repeat(count));
    assert_eq!(drawn(painted(&spikes(5_000)))?.height, 154);
    assert_refused(painted(&spikes(20_000)), OVERPAINTED)
}

fn stamped(place: &str, content: &str) -> Vec<u8> {
    let boxes =
        format!("{LETTER_PAGE} /Annots [<< /Type /Annot /Subtype /Stamp /Rect [{place}] /AP << /N 6 0 R >> >>]");
    let stamp = stream("/Type /XObject /Subtype /Form /BBox [0 0 1 1]", content.as_bytes());
    Sheet { boxes: &boxes, resources: "", content: "", more: vec![stamp] }.bytes()
}

#[test]
fn what_an_annotation_shows_counts_at_the_size_of_its_place() -> Tested<()> {
    let answers = |bytes: Vec<u8>| drawn_of("quay.pdf", Sent::Bytes(bytes), wanted("", &[1], 154));
    let whole = "0 0 1 1 re f\n";
    assert_eq!(answers(stamped("-50 -50 700 900", &whole.repeat(1025)))?, vec![undrawn(1, OVERPAINTED)]);
    let black = first_page(stamped("0 0 612 792", &whole.repeat(1024)), 154)?;
    assert_eq!(black.pixels.iter().max(), Some(&0));
    assert_eq!(first_page(stamped("0 0 61 79", &whole.repeat(50_000)), 154)?.height, 154);
    let line = "0.001 w 0 0 m 1 1 l S\n";
    assert_eq!(first_page(stamped("0 0 612 792", &line.repeat(2_100)), 154)?.height, 154);
    assert_eq!(answers(stamped("0 0 612 792", &line.repeat(20_000)))?, vec![undrawn(1, OVERPAINTED)]);
    Ok(())
}

#[test]
fn many_small_shapes_are_drawn() -> Tested<()> {
    assert_eq!(drawn(painted(&"10 10 5 5 re f\n".repeat(50_000)))?.height, 154);
    Ok(())
}

#[test]
fn what_a_drawing_within_the_page_paints_counts_at_the_size_it_is_shown() -> Tested<()> {
    let small = "0 0 6.12 7.92 re f\n".repeat(1025);
    let shown = |content: &'static str, entries: &str| Sheet {
        boxes: LETTER_PAGE,
        resources: "/XObject << /X 6 0 R >>",
        content,
        more: vec![form(entries, &small)],
    };
    assert_eq!(drawn(shown("/X Do", ""))?.height, 154);
    assert_refused(shown("q 100 0 0 100 0 0 cm /X Do Q", ""), OVERPAINTED)?;
    assert_refused(shown("q -100 0 0 100 612 0 cm /X Do Q", ""), OVERPAINTED)?;
    assert_refused(shown("/X Do", "/Matrix [100 0 0 100 0 0]"), OVERPAINTED)
}

#[test]
fn drawings_within_drawings_count_each_time_they_are_shown() -> Tested<()> {
    let nested = |shapes: usize| Sheet {
        boxes: LETTER_PAGE,
        resources: "/XObject << /X 6 0 R >>",
        content: "q 10 0 0 10 0 0 cm /X Do /X Do Q",
        more: vec![
            form("/Resources << /XObject << /Y 7 0 R >> >>", "q 10 0 0 10 0 0 cm /Y Do /Y Do Q"),
            form("", &"0 0 6.12 7.92 re f\n".repeat(shapes)),
        ],
    };
    assert_eq!(drawn(nested(255))?.height, 154);
    assert_refused(nested(257), OVERPAINTED)
}

#[test]
fn a_page_too_narrow_for_one_pixel_is_refused() -> Tested<()> {
    let sheet = Sheet { boxes: "/MediaBox [0 0 14400 1]", resources: "", content: "", more: Vec::new() };
    assert_refused(sheet, TOO_NARROW)?;
    let answers = drawn_of("quay.pdf", Sent::Bytes(Pdf::new().blank(1).bytes()), wanted("", &[1], 0))?;
    assert_eq!(answers, vec![undrawn(1, TOO_NARROW)]);
    let narrowest = Sheet { boxes: "/MediaBox [0 0 14400 47]", resources: "", content: "", more: Vec::new() };
    let page = drawn(narrowest)?;
    assert_eq!((page.width, page.height), (154, 1));
    Ok(())
}

#[test]
fn a_page_with_a_senseless_box_is_drawn_within_the_size_asked_for() -> Tested<()> {
    for corners in ["0 0 2000000 2000000", "0 0 0 0", "612 792 0 0", "0 0 1e38 1e39", "-5 -5 -900 -900", "0 0 a b"] {
        let boxes = format!("/MediaBox [{corners}]");
        let page = drawn(Sheet { boxes: &boxes, resources: "", content: "0 0 10 10 re f", more: Vec::new() })?;
        assert_eq!(page.width.max(page.height), 154, "{corners}");
        assert_eq!(page.pixels.len(), usize::try_from(page.width.saturating_mul(page.height).saturating_mul(3))?);
    }
    Ok(())
}

fn assert_hostile_files_answered(random: &mut Seeded, name: &str, within: &str, base: &[u8]) -> Tested<()> {
    let mut library = real_library();
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let sent = Sent::Bytes(mutated(random, base, round));
        let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
        let wanted = wanted(within, &[1, 2, 3], 99);
        let answers = drawn_via(&mut library, &Message::Draw { call, name: name.to_owned(), sent, wanted })?;
        let numbers: Vec<u32> = answers.iter().filter_map(numbered).collect();
        if numbers != [1, 2, 3] && !matches!(answers.as_slice(), [Message::Refused { .. }]) {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<usize>::new());
    Ok(())
}

fn numbered(answer: &Message) -> Option<u32> {
    if let Message::Drawn { page, .. } = answer {
        return (page.width.max(page.height) == 99).then_some(page.number);
    }
    if let Message::Undrawn { number, .. } = answer { Some(*number) } else { None }
}

fn two_pages() -> Vec<u8> {
    Pdf::new().page(&["Harbour plan", "Second line"]).page(&["Quay"]).bytes()
}

#[test]
fn hostile_pdf_pages_are_drawn_or_refused() -> Tested<()> {
    assert_hostile_files_answered(&mut Seeded::new(0x19c4_70ab), "quay.pdf", "", &two_pages())
}

#[test]
fn hostile_archives_give_the_pages_asked_for_or_are_refused() -> Tested<()> {
    let base = archive(&[("plan.txt", b"Harbour plan"), ("quay.pdf", &two_pages())])?;
    assert_hostile_files_answered(&mut Seeded::new(0x77d0_1c3e), "pack.zip", "quay.pdf", &base)
}
