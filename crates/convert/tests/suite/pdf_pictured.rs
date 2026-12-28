use sift_core::page::{PageToRead, ReadingCause};
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;

use crate::office::Tested;
use crate::pdf_kit::{Sheet, fields, paragraph_blocks, read_pdf, readout, stream};
use crate::pdf_reading::{LETTER_PAGE, PICTURE, caused, dot, sheet, whole_pages};

const THREE_QUARTERS: &str = "q 612 0 0 594 0 0 cm /I Do Q";
const MOST_LETTERS: usize = 200;
const LINE: usize = 50;

fn written(letters: usize) -> String {
    let line = |from: usize| format!("({} ) Tj T*", "a".repeat(letters.saturating_sub(from).min(LINE)));
    let lines: String = (0..letters).step_by(LINE).map(line).collect();
    format!("BT /F1 9 Tf 14 TL 72 720 Td {lines} ET")
}

fn is_read_whole(content: &str) -> Tested<bool> {
    let causes = whole_pages(sheet(PICTURE, &format!("{content} {}", written(12)), vec![dot()]))?;
    if causes.is_empty() {
        return Ok(false);
    }
    assert_eq!(causes, caused(ReadingCause::Pictured), "{content}");
    Ok(true)
}

#[test]
fn a_page_that_is_three_quarters_a_picture_with_a_stamp_is_read_whole_and_one_below_is_not() -> Tested<()> {
    assert!(is_read_whole(THREE_QUARTERS)?);
    assert!(is_read_whole("q 612 0 0 583 0 0 cm /I Do Q")?);
    assert!(is_read_whole("q 451 0 0 792 0 0 cm /I Do Q")?);
    assert!(!is_read_whole("q 612 0 0 580 0 0 cm /I Do Q")?);
    assert!(!is_read_whole("q 448 0 0 792 0 0 cm /I Do Q")?);
    assert!(!is_read_whole("")?);
    Ok(())
}

#[test]
fn the_pictures_of_a_page_count_together_and_none_twice() -> Tested<()> {
    let strip = |from: u32| format!("q 612 0 0 198 0 {from} cm /I Do Q ");
    assert!(is_read_whole(&[0, 198, 396].map(strip).concat())?);
    assert!(is_read_whole(&[0, 198, 594].map(strip).concat())?);
    assert!(!is_read_whole(&[0, 198, 198, 198].map(strip).concat())?);
    Ok(())
}

#[test]
fn what_of_a_picture_lies_outside_the_page_or_is_cut_away_does_not_count() -> Tested<()> {
    assert!(!is_read_whole("q 612 0 0 1584 0 -1010 cm /I Do Q")?);
    assert!(!is_read_whole("q 0 0 300 792 re W n 612 0 0 792 0 0 cm /I Do Q")?);
    assert!(is_read_whole("q 0 0 500 792 re W n 612 0 0 792 0 0 cm /I Do Q")?);
    Ok(())
}

#[test]
fn a_page_that_does_not_begin_at_the_origin_is_judged_alike() -> Tested<()> {
    let page = |height: u32| {
        let content = format!("q 612 0 0 {height} 1000 2000 cm /I Do Q BT /F1 9 Tf 1072 2720 Td (Quay) Tj ET");
        let boxes = "/MediaBox [1000 2000 1612 2792]";
        Sheet { boxes, resources: PICTURE, content: &content, more: vec![dot()] }.bytes()
    };
    assert_eq!(whole_pages(page(583))?, caused(ReadingCause::Pictured));
    assert_eq!(whole_pages(page(580))?, Vec::new());
    Ok(())
}

#[test]
fn a_painted_area_is_no_picture() -> Tested<()> {
    assert!(!is_read_whole("q 0.9 g 0 0 612 792 re f Q")?);
    Ok(())
}

#[test]
fn a_page_with_more_than_two_hundred_visible_letters_is_not_read_whole() -> Tested<()> {
    let page = |letters: usize, more: &str| {
        whole_pages(sheet(PICTURE, &format!("{THREE_QUARTERS} {} {more}", written(letters)), vec![dot()]))
    };
    assert_eq!(page(MOST_LETTERS, "")?, caused(ReadingCause::Pictured));
    assert_eq!(page(MOST_LETTERS.saturating_add(1), "")?, Vec::new());
    let unseen = format!("BT /F1 9 Tf 3 Tr 72 300 Td ({}) Tj ET", "b".repeat(50));
    assert_eq!(page(MOST_LETTERS, &unseen)?, caused(ReadingCause::Pictured));
    assert_eq!(page(MOST_LETTERS.saturating_add(1), &unseen)?, Vec::new());
    Ok(())
}

#[test]
fn a_picture_inside_a_drawing_or_a_stamp_counts_where_it_is_shown() -> Tested<()> {
    let entries = |size: &str| {
        format!("/Type /XObject /Subtype /Form /BBox [0 0 1 1] {size} /Resources << /XObject << /X 7 0 R >> >>")
    };
    let drawing = |size: &str| stream(&entries(size), b"/X Do");
    let inside = |size: &str| sheet(PICTURE, &format!("/I Do {}", written(12)), vec![drawing(size), dot()]);
    assert_eq!(whole_pages(inside("/Matrix [612 0 0 792 0 0]"))?, caused(ReadingCause::Pictured));
    assert_eq!(whole_pages(inside("/Matrix [612 0 0 300 0 0]"))?, Vec::new());
    let stamped = |place: &str| {
        let boxes =
            format!("{LETTER_PAGE} /Annots [<< /Type /Annot /Subtype /Stamp /Rect [{place}] /AP << /N 6 0 R >> >>]");
        Sheet { boxes: &boxes, resources: "", content: &written(12), more: vec![drawing(""), dot()] }.bytes()
    };
    assert_eq!(whole_pages(stamped("0 0 612 792"))?, caused(ReadingCause::Pictured));
    assert_eq!(whole_pages(stamped("0 0 612 300"))?, Vec::new());
    Ok(())
}

#[test]
fn the_text_of_a_page_that_is_read_whole_stays_as_it_is() -> Tested<()> {
    let page = |picture: &str| {
        let content = format!("{picture} BT /F1 12 Tf 72 720 Td (Received at the harbour office) Tj ET");
        read_pdf("quay.pdf", Sent::Bytes(sheet(PICTURE, &content, vec![dot()])))
    };
    let expected = |to_read: Vec<PageToRead>| {
        let blocks = paragraph_blocks(&["Received at the harbour office"]);
        vec![Readout { to_read, ..readout("", fields(None, None, 1, 0), blocks) }]
    };
    assert_eq!(page(THREE_QUARTERS)?, expected(caused(ReadingCause::Pictured)));
    assert_eq!(page("")?, expected(Vec::new()));
    Ok(())
}
