use std::io::Cursor;

use sift_convert::serve_with;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::page::DrawnPage;
use sift_proto::reading::SCAN_LONGEST;
use sift_proto::stream::send;

use crate::office::Tested;
use crate::parse::Stuffed;
use crate::pdf_kit::{Pdf, Sheet, drawn_of, first_page, real_library, unanswered, undrawn, wanted};

const WHITE: [u8; 3] = [255, 255, 255];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const CORNERS: &str = "1 0 0 rg 0 150 50 50 re f 0 0 1 rg 50 0 50 50 re f";

fn sheet(boxes: &str, content: &str) -> Vec<u8> {
    Sheet { boxes, resources: "", content, more: Vec::new() }.bytes()
}

fn drawn(boxes: &str, content: &str, longest: u16) -> Tested<DrawnPage> {
    first_page(sheet(boxes, content), longest)
}

fn at(page: &DrawnPage, across: u32, down: u32) -> Tested<[u8; 3]> {
    let place = usize::try_from(down.saturating_mul(page.width).saturating_add(across))?;
    Ok(*page.pixels.as_chunks::<3>().0.get(place).ok_or("a pixel")?)
}

fn corners(page: &DrawnPage) -> Tested<Vec<[u8; 3]>> {
    let (right, bottom) = (page.width.saturating_sub(5), page.height.saturating_sub(5));
    [(5, 5), (right, 5), (5, bottom), (right, bottom)].iter().map(|(across, down)| at(page, *across, *down)).collect()
}

#[test]
fn a_page_is_drawn_as_rows_of_red_green_and_blue_from_its_upper_left_corner() -> Tested<()> {
    let page = drawn("/MediaBox [0 0 100 200]", CORNERS, 400)?;
    assert_eq!((page.width, page.height, page.pixels.len()), (200, 400, 200 * 400 * 3));
    assert_eq!(corners(&page)?, vec![RED, WHITE, WHITE, BLUE]);
    Ok(())
}

#[test]
fn rows_of_every_width_follow_each_other_without_a_gap() -> Tested<()> {
    for (box_width, width) in [(50, 101), (51, 103), (52, 105), (53, 107)] {
        let boxes = format!("/MediaBox [0 0 {box_width} 100]");
        let page = drawn(&boxes, "1 0 0 rg 0 0 200 100 re f", width_of(box_width, width)?)?;
        let height = usize::try_from(page.height)?;
        assert_eq!(page.width, u32::from(width), "{box_width}");
        assert_eq!(page.pixels, RED.repeat(usize::from(width).saturating_mul(height)), "{box_width}");
    }
    Ok(())
}

fn width_of(box_width: u16, width: u16) -> Tested<u16> {
    Ok(width.saturating_mul(100).checked_div(box_width).ok_or("a width")?)
}

#[test]
fn the_longest_side_of_a_wide_page_is_its_width() -> Tested<()> {
    let page = drawn("/MediaBox [0 0 200 100]", "", 300)?;
    assert_eq!((page.width, page.height), (300, 150));
    Ok(())
}

#[test]
fn a_page_is_drawn_as_a_reader_sees_it_turned_and_cropped() -> Tested<()> {
    let turned = drawn("/MediaBox [0 0 100 200] /Rotate 90", CORNERS, 400)?;
    assert_eq!((turned.width, turned.height), (400, 200));
    assert_eq!(corners(&turned)?, vec![WHITE, RED, BLUE, WHITE]);
    let cropped = drawn("/MediaBox [0 0 100 200] /CropBox [50 0 100 50]", CORNERS, 80)?;
    assert_eq!((cropped.width, cropped.height), (80, 80));
    assert_eq!(corners(&cropped)?, vec![BLUE; 4]);
    Ok(())
}

#[test]
fn a_page_is_drawn_as_large_as_4194304_pixels_allow_however_long_a_side_is_asked_for() -> Tested<()> {
    let page = drawn("/MediaBox [0 0 100 100]", "", 2048)?;
    assert_eq!((page.width, page.height, page.pixels.len()), (2048, 2048, 12_582_912));
    let letter = drawn("/MediaBox [0 0 612 792]", "", 2330)?;
    assert_eq!((letter.width, letter.height), (1800, 2330));
    for (boxes, longest, sides) in [
        ("0 0 100 100", 2049, [2048, 2048]),
        ("0 0 612 792", 2331, [1800, 2330]),
        ("0 0 792 612", 2331, [2330, 1800]),
        ("0 0 9 9", u16::MAX, [2048, 2048]),
        ("0 0 595 842", SCAN_LONGEST, [1721, 2436]),
        ("0 0 960 540", SCAN_LONGEST, [2730, 1536]),
        ("0 0 20 9000", SCAN_LONGEST, [36, SCAN_LONGEST]),
    ] {
        let sheet = drawn(&format!("/MediaBox [{boxes}]"), "", longest)?;
        assert_eq!([sheet.width, sheet.height], sides.map(u32::from), "{boxes} at {longest}");
    }
    Ok(())
}

#[test]
fn the_pages_asked_for_come_back_one_by_one_in_their_order() -> Tested<()> {
    let bytes = Pdf::new().page(&["Harbour plan"]).blank(3).bytes();
    let answers = drawn_of("quay.pdf", Sent::Bytes(bytes), wanted("", &[2, 4, 5, u32::MAX], 40))?;
    let blank = |number| {
        let page = DrawnPage { number, part: 0, width: 31, height: 40, pixels: vec![255; 31 * 40 * 3] };
        Message::Drawn { id: 7, page }
    };
    let expected = vec![
        blank(2),
        blank(4),
        undrawn(5, "cannot be drawn: PageIndexOutOfBounds"),
        undrawn(u32::MAX, "cannot be drawn: the PDF library gives no reason"),
    ];
    assert_eq!(answers, expected);
    Ok(())
}

#[test]
fn a_file_that_cannot_be_opened_is_answered_once() -> Tested<()> {
    let answers = drawn_of("quay.pdf", Sent::Bytes(b"no pdf".to_vec()), wanted("", &[1, 2], 40))?;
    assert_eq!(answers, unanswered("is not a PDF that can be read: PdfiumLibraryInternalError(FormatError)"));
    Ok(())
}

#[test]
fn no_further_page_is_drawn_once_an_answer_cannot_be_sent() -> Tested<()> {
    let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
    let sent = Sent::Bytes(Pdf::new().blank(2).bytes());
    let mut wire = Vec::new();
    send(&mut wire, &Message::Draw { call, name: "quay.pdf".to_owned(), sent, wanted: wanted("", &[1, 2], 40) })?;
    let mut to = Stuffed { writes: 0, refused: 1 };
    let ended = serve_with(&mut Cursor::new(wire), &mut to, &mut real_library()).err().ok_or("an error")?;
    assert_eq!((ended.to_string().as_str(), to.writes), ("the pipe is closed", 1));
    Ok(())
}
