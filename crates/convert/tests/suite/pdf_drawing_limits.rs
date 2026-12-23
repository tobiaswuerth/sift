use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::page::DrawnPage;
use sift_testkit::seeded::Seeded;

use crate::office::Tested;
use crate::pdf_hostile::mutated;
use crate::pdf_kit::{Pdf, Sheet, drawn_of, first_page, real_library, stream, told_back, undrawn, wanted};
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
        let answers = told_back(&mut library, &[Message::Draw { call, name: name.to_owned(), sent, wanted }])?;
        let numbers: Vec<u32> = answers.iter().filter_map(numbered).collect();
        if numbers != [1, 2, 3] && !matches!(answers.as_slice(), [Message::Failed { .. }]) {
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
