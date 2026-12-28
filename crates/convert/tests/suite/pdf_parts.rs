use sift_core::page::{PageArea, PageView};
use sift_proto::converting::{Message, Sent};
use sift_proto::page::{DrawnPage, MOST_FIGURES_A_FILE, PagesWanted};
use sift_testkit::scan::scanned;

use crate::office::Tested;
use crate::pdf_kit::{Sheet, assembled, drawn_of, read_pdf, stream};
use crate::pdf_reading::{LETTER_PAGE, dot};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const CORNERS: &str = "1 0 0 rg 0 150 50 50 re f 0 0 1 rg 50 0 50 50 re f";
const TEXT: &str = "BT /F1 12 Tf 72 740 Td (The harbour plan of the northern quay) Tj ET";

fn part(page: u32, part: u32, edges: [u8; 4]) -> Tested<PageView> {
    let [left, bottom, right, top] = edges;
    Ok(PageView { page, part, area: PageArea::new(left, bottom, right, top).ok_or("an area")? })
}

fn drawn(boxes: &str, pages: Vec<PageView>, longest: u16) -> Tested<Vec<DrawnPage>> {
    let bytes = Sheet { boxes, resources: "", content: CORNERS, more: Vec::new() }.bytes();
    let wanted = PagesWanted { within: String::new(), pages, longest };
    let answers = drawn_of("quay.pdf", Sent::Bytes(bytes), wanted)?;
    let page = |answer| {
        if let Message::Drawn { id: 7, page } = answer { Ok(page) } else { Err(format!("no page: {answer:?}").into()) }
    };
    answers.into_iter().map(page).collect()
}

fn coloured(page: &DrawnPage, colour: [u8; 3]) -> bool {
    page.pixels.as_chunks::<3>().0.iter().all(|pixel| *pixel == colour)
}

#[test]
fn a_part_of_a_page_is_drawn_alone_at_two_hundred_dots_an_inch_and_no_larger_than_asked() -> Tested<()> {
    for (longest, side) in [(1540, 138), (138, 138), (60, 60)] {
        let pages = drawn("/MediaBox [0 0 100 200]", vec![part(1, 3, [0, 96, 64, 128])?], longest)?;
        let page = pages.first().ok_or("a page")?;
        assert_eq!((page.number, page.part, page.width, page.height), (1, 3, side, side), "{longest}");
        assert!(coloured(page, RED), "{longest}");
    }
    Ok(())
}

#[test]
fn the_parts_of_one_page_and_the_page_itself_do_not_change_each_other() -> Tested<()> {
    let views = vec![PageView::whole(1), part(1, 1, [0, 96, 64, 128])?, part(1, 2, [64, 0, 128, 32])?];
    let pages = drawn("/MediaBox [0 0 100 200]", views, 100)?;
    let sizes: Vec<[u32; 4]> = pages.iter().map(|page| [page.number, page.part, page.width, page.height]).collect();
    assert_eq!(sizes, [[1, 0, 50, 100], [1, 1, 100, 100], [1, 2, 100, 100]]);
    let [whole, red, blue] = pages.as_slice() else { return Err("three pages".into()) };
    assert_eq!((coloured(whole, RED), coloured(red, RED), coloured(blue, BLUE)), (false, true, true));
    Ok(())
}

#[test]
fn a_part_is_measured_on_the_page_as_its_file_lays_it_down_turned_and_cropped() -> Tested<()> {
    let turned = drawn("/MediaBox [0 0 100 200] /Rotate 90", vec![part(1, 1, [0, 96, 64, 128])?], 100)?;
    assert!(turned.iter().all(|page| coloured(page, RED)));
    let wide = drawn("/MediaBox [0 0 100 200] /Rotate 90", vec![part(1, 1, [0, 0, 128, 64])?], 100)?;
    assert_eq!(wide.iter().map(|page| [page.width, page.height]).collect::<Vec<_>>(), [[100, 100]]);
    let cropped = drawn("/MediaBox [0 0 100 200] /CropBox [50 0 100 100]", vec![part(1, 1, [0, 0, 128, 64])?], 100)?;
    assert!(cropped.iter().all(|page| coloured(page, BLUE)));
    Ok(())
}

#[test]
fn a_picture_file_has_no_parts() -> Tested<()> {
    let wanted = PagesWanted { within: String::new(), pages: vec![part(1, 1, [0, 0, 9, 9])?], longest: 100 };
    let answers = drawn_of("quay.bmp", Sent::Bytes(scanned("quay.bmp").map_err(|error| error.to_string())?), wanted)?;
    assert!(matches!(answers.as_slice(), [Message::Undrawn { id: 7, number: 1, part: 1, .. }]), "{answers:?}");
    Ok(())
}

fn pages(contents: &[String], pictures: &[Vec<u8>]) -> Vec<u8> {
    let first = pictures.len().saturating_add(4);
    let number = |at: usize| first.saturating_add(at.saturating_mul(2));
    let kids: Vec<String> = (0..contents.len()).map(|at| format!("{} 0 R", number(at))).collect();
    let named: Vec<String> = (0..pictures.len()).map(|at| format!("/P{at} {} 0 R", at.saturating_add(4))).collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    objects.extend(pictures.iter().cloned());
    for (at, content) in contents.iter().enumerate() {
        let resources = format!("/Font << /F1 3 0 R >> /XObject << {} >>", named.join(" "));
        let content_at = number(at).saturating_add(1);
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R {LETTER_PAGE} /Resources << {resources} >> /Contents {content_at} 0 R >>"
            )
            .into_bytes(),
        );
        objects.push(stream("", format!("{TEXT} {content}").as_bytes()));
    }
    assembled(&objects, "")
}

fn shade(byte: u8) -> Vec<u8> {
    stream("/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8", &[byte])
}

fn placed(name: &str, left: usize, bottom: usize) -> String {
    format!("q 90 0 0 90 {left} {bottom} cm /{name} Do Q ")
}

fn figures(bytes: Vec<u8>) -> Tested<Vec<[u32; 2]>> {
    let readout = read_pdf("quay.pdf", Sent::Bytes(bytes))?.pop().ok_or("a readout")?;
    Ok(readout.to_read.iter().map(|page| [page.view.page, page.view.part]).collect())
}

#[test]
fn a_picture_that_stands_at_the_same_place_of_several_pages_is_read_on_the_first_alone() -> Tested<()> {
    let banner = placed("P0", 72, 60);
    let contents = [
        banner.clone(),
        format!("{banner}{}", placed("P0", 300, 400)),
        banner,
        placed("P1", 72, 60),
        placed("P0", 72, 200),
    ];
    assert_eq!(figures(pages(&contents, &[dot(), shade(9)]))?, [[1, 1], [2, 1], [4, 1], [5, 1]]);
    Ok(())
}

#[test]
fn a_file_names_at_most_two_thousand_figures_and_counts_the_rest() -> Tested<()> {
    let page = |at: usize| {
        (0..8).map(|one| placed("P0", 40 + one % 4 * 140 + at % 40, 60 + one / 4 * 160 + at / 40)).collect()
    };
    let contents: Vec<String> = (0..251).map(page).collect();
    let readout = read_pdf("quay.pdf", Sent::Bytes(pages(&contents, &[dot()])))?.pop().ok_or("a readout")?;
    assert_eq!(readout.to_read.len(), usize::try_from(MOST_FIGURES_A_FILE)?);
    assert_eq!(readout.to_read.last().map(|last| last.view.page), Some(250));
    let left_out =
        readout.fields.iter().find(|field| field.name == "pictures_left_out").map(|field| field.value.as_str());
    assert_eq!(left_out, Some("8"));
    Ok(())
}
