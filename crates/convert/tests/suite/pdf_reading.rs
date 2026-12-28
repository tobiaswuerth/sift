use sift_core::page::{PageToRead, ReadingCause};
use sift_proto::converting::Sent;

use crate::office::Tested;
use crate::pdf_kit::{Pdf, Sheet, assembled, content, page_dictionary, read_pdf, stream};
use crate::zipped::archive;

pub(crate) const LETTER_PAGE: &str = "/MediaBox [0 0 612 792]";
const WHOLE_PAGE_PICTURE: &str = "q 612 0 0 792 0 0 cm /I Do Q";
pub(crate) const PICTURE: &str = "/XObject << /I 6 0 R >>";

pub(crate) fn to_read(bytes: Vec<u8>) -> Tested<Vec<PageToRead>> {
    Ok(read_pdf("quay.pdf", Sent::Bytes(bytes))?.pop().ok_or("a readout")?.to_read)
}

pub(crate) fn whole_pages(bytes: Vec<u8>) -> Tested<Vec<PageToRead>> {
    Ok(to_read(bytes)?.into_iter().filter(|page| page.view.part == 0).collect())
}

pub(crate) fn caused(cause: ReadingCause) -> Vec<PageToRead> {
    vec![PageToRead::whole(1, cause)]
}

pub(crate) fn dot() -> Vec<u8> {
    stream("/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8", b"\x80")
}

pub(crate) fn sheet(resources: &str, content: &str, more: Vec<Vec<u8>>) -> Vec<u8> {
    Sheet { boxes: LETTER_PAGE, resources, content, more }.bytes()
}

fn mapped_to(letters: &str, shown: &str) -> Vec<u8> {
    let map = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Adobe-Identity-UCS def \
         /CMapType 2 def 1 begincodespacerange <00> <FF> endcodespacerange 1 beginbfchar <7E> <{letters}> \
         endbfchar endcmap CMapName currentdict /CMap defineresource pop end end"
    );
    let font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding /ToUnicode 7 0 R >>";
    let text = format!("BT /F2 12 Tf 72 720 Td ({shown}) Tj ET");
    sheet("/Font << /F2 6 0 R >>", &text, vec![font.as_bytes().to_vec(), stream("", map.as_bytes())])
}

#[test]
fn a_page_that_only_shows_a_picture_needs_reading() -> Tested<()> {
    assert_eq!(to_read(sheet(PICTURE, WHOLE_PAGE_PICTURE, vec![dot()]))?, caused(ReadingCause::Wordless));
    Ok(())
}

#[test]
fn a_page_whose_letters_are_drawn_as_shapes_needs_reading() -> Tested<()> {
    assert_eq!(to_read(sheet("", "100 100 40 60 re f", Vec::new()))?, caused(ReadingCause::Wordless));
    Ok(())
}

fn annotated(annotation: &str, content: &str) -> Vec<u8> {
    let boxes = format!("{LETTER_PAGE} /Annots [<< /Type /Annot {annotation} >>]");
    let stamp =
        stream("/Type /XObject /Subtype /Form /BBox [0 0 1 1] /Resources << /XObject << /X 7 0 R >> >>", b"/X Do");
    Sheet { boxes: &boxes, resources: "", content, more: vec![stamp, dot()] }.bytes()
}

#[test]
fn a_scan_placed_as_an_annotation_needs_reading() -> Tested<()> {
    let stamp = "/Subtype /Stamp /Rect [0 0 612 792] /AP << /N 6 0 R >>";
    assert_eq!(to_read(annotated(stamp, ""))?, caused(ReadingCause::Wordless));
    assert_eq!(to_read(annotated(&format!("{stamp} /F 2"), ""))?, Vec::new());
    assert_eq!(to_read(annotated("/Subtype /Link /Rect [0 0 612 792]", ""))?, Vec::new());
    let written = annotated(stamp, "BT /F1 12 Tf 72 720 Td (Harbour plan) Tj ET");
    assert_eq!(to_read(written)?, caused(ReadingCause::Pictured));
    Ok(())
}

#[test]
fn letters_outside_the_visible_part_of_a_page_do_not_count() -> Tested<()> {
    let page = |outside: &str| {
        let boxes = "/MediaBox [0 0 612 792] /CropBox [0 0 612 400]";
        let content =
            format!("{WHOLE_PAGE_PICTURE} BT /F1 12 Tf 72 720 Td ({outside}) Tj 3 Tr 0 -500 Td (Harbour) Tj ET");
        Sheet { boxes, resources: PICTURE, content: &content, more: vec![dot()] }.bytes()
    };
    assert_eq!(to_read(page("a"))?, caused(ReadingCause::Unseen));
    assert_eq!(to_read(page("Printed for the harbour office"))?, caused(ReadingCause::Unseen));
    Ok(())
}

#[test]
fn unseen_letters_inside_a_drawing_are_found() -> Tested<()> {
    let drawing = |content: &str| {
        let entries = "/Type /XObject /Subtype /Form /BBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >>";
        sheet(PICTURE, "/I Do", vec![stream(entries, content.as_bytes())])
    };
    assert_eq!(to_read(drawing("BT /F1 12 Tf 72 720 Td 3 Tr (Harbour) Tj ET"))?, caused(ReadingCause::Unseen));
    assert_eq!(to_read(drawing("BT /F1 12 Tf 72 720 Td (Harbour) Tj ET"))?, Vec::new());
    Ok(())
}

#[test]
fn a_mathematical_letter_is_writing() -> Tested<()> {
    assert_eq!(to_read(mapped_to("D835DC4E", "~~~~"))?, Vec::new());
    assert_eq!(to_read(mapped_to("D83DDEA2", "ab~~"))?, Vec::new());
    Ok(())
}

#[test]
fn a_blank_page_and_one_of_spaces_need_no_reading() -> Tested<()> {
    assert_eq!(to_read(Pdf::new().blank(1).page(&["   "]).bytes())?, Vec::new());
    Ok(())
}

#[test]
fn a_page_of_visible_text_is_not_read_whole_whatever_picture_lies_behind_it() -> Tested<()> {
    let line = "(The harbour plan shows every berth of the northern quay) Tj T*";
    let slide = format!("{WHOLE_PAGE_PICTURE} BT /F1 12 Tf 14 TL 72 720 Td {} ET", line.repeat(5));
    assert_eq!(whole_pages(sheet(PICTURE, &slide, vec![dot()]))?, Vec::new());
    Ok(())
}

#[test]
fn a_page_needs_reading_once_more_than_half_of_its_letters_are_unseen() -> Tested<()> {
    let page = |unseen: &str| format!("BT /F1 12 Tf 72 720 Td (abcd) Tj 3 Tr 0 -20 Td ({unseen}) Tj ET");
    assert_eq!(to_read(sheet("", &page("ef gh"), Vec::new()))?, Vec::new());
    assert_eq!(to_read(sheet("", &page("ef ghi"), Vec::new()))?, caused(ReadingCause::Unseen));
    Ok(())
}

#[test]
fn a_page_needs_reading_once_a_fifth_of_its_letters_are_no_writing() -> Tested<()> {
    for strange in ["E000", "F8FF", "FFFD", "0001"] {
        assert_eq!(to_read(mapped_to(strange, "abc de~"))?, Vec::new(), "{strange}");
        assert_eq!(to_read(mapped_to(strange, "abc d~"))?, caused(ReadingCause::Garbled), "{strange}");
    }
    assert_eq!(to_read(mapped_to("00E9", "abc d~"))?, Vec::new());
    Ok(())
}

fn unnamed(content: &str) -> Vec<u8> {
    let font =
        b"<< /Type /Font /Subtype /Type0 /BaseFont /Placeholder /Encoding /Identity-H /DescendantFonts [7 0 R] >>";
    let descendant = b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Placeholder /CIDSystemInfo \
        << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 8 0 R >>";
    let descriptor = b"<< /Type /FontDescriptor /FontName /Placeholder /Flags 4 /FontBBox [0 0 1000 1000] \
        /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >>";
    let more = vec![font.to_vec(), descendant.to_vec(), descriptor.to_vec()];
    let resources = "/Font << /F1 3 0 R /F2 6 0 R >>";
    let page = format!("<< /Type /Page /Parent 2 0 R {LETTER_PAGE} /Resources << {resources} >> /Contents 5 0 R >>");
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        page.into_bytes(),
        stream("", content.as_bytes()),
    ];
    objects.extend(more);
    assembled(&objects, "")
}

#[test]
fn a_page_whose_font_names_no_letters_needs_reading() -> Tested<()> {
    let bytes = unnamed("BT /F2 12 Tf 72 720 Td <004100420043> Tj ET");
    assert_eq!(to_read(bytes)?, caused(ReadingCause::Garbled));
    Ok(())
}

#[test]
fn a_run_of_letters_without_a_name_is_found_wherever_it_stands_on_a_long_page() -> Tested<()> {
    let named = |rows: usize| "0 -7 Td (abcdefghij) Tj ".repeat(rows);
    let nameless = |rows: usize| "0 -7 Td <0041004200430044004500460047004800490050> Tj ".repeat(rows);
    for before in [0, 1, 37, 79, 80] {
        let page = |lost: usize| {
            let (above, below) = (named(before), named(80_usize.saturating_sub(before)));
            unnamed(&format!("BT /F1 6 Tf 72 790 Td {above} /F2 6 Tf {} /F1 6 Tf {below} ET", nameless(lost)))
        };
        assert_eq!(to_read(page(20))?, caused(ReadingCause::Garbled), "after {before} rows");
        assert_eq!(to_read(page(19))?, Vec::new(), "after {before} rows");
    }
    Ok(())
}

#[test]
fn letters_without_a_name_spread_evenly_over_a_long_page_are_found() -> Tested<()> {
    let page = |named: &str| {
        let row = format!("0 -3 Td /F1 6 Tf ({named}) Tj /F2 6 Tf <0041> Tj ");
        unnamed(&format!("BT /F1 6 Tf 72 790 Td {} ET", row.repeat(256)))
    };
    assert_eq!(to_read(page("abcd"))?, caused(ReadingCause::Garbled));
    assert_eq!(to_read(page("abcde"))?, Vec::new());
    Ok(())
}

#[test]
fn a_hyphen_at_the_end_of_a_line_is_writing() -> Tested<()> {
    assert_eq!(to_read(Pdf::new().page(&["a-", "b-", "c"]).bytes())?, Vec::new());
    Ok(())
}

#[test]
fn unseen_letters_that_are_no_writing_are_garbled() -> Tested<()> {
    let bytes = mapped_to("FFFD", "a~) Tj 3 Tr 0 -20 Td (bcd");
    assert_eq!(to_read(bytes)?, caused(ReadingCause::Garbled));
    Ok(())
}

#[test]
fn the_pages_to_read_carry_their_numbers_and_a_lost_page_is_passed_over() -> Tested<()> {
    let drawn = page_dictionary(Some(5)).into_bytes();
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R 6 0 R 99 0 R 4 0 R] /Count 4 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        drawn,
        stream("", b"100 100 40 60 re f"),
        page_dictionary(Some(7)).into_bytes(),
        stream("", &content(&["Harbour plan".to_owned()])),
    ];
    let wordless = |number| PageToRead::whole(number, ReadingCause::Wordless);
    assert_eq!(to_read(assembled(&objects, ""))?, vec![wordless(1), wordless(4)]);
    Ok(())
}

#[test]
fn a_file_inside_an_archive_says_which_of_its_pages_need_reading() -> Tested<()> {
    let scan = sheet(PICTURE, WHOLE_PAGE_PICTURE, vec![dot()]);
    let bytes = archive(&[("quay.pdf", &Pdf::new().page(&["Harbour plan"]).bytes()), ("scan.pdf", &scan)])?;
    let read = read_pdf("pack.zip", Sent::Bytes(bytes))?;
    let told: Vec<(&str, usize)> = read.iter().map(|one| (one.name.as_str(), one.to_read.len())).collect();
    assert_eq!(told, vec![("", 0), ("quay.pdf", 0), ("scan.pdf", 1)]);
    Ok(())
}

#[test]
fn letters_between_the_samples_count_once_a_page_is_in_doubt() -> Tested<()> {
    let page = |row: &str| unnamed(&format!("BT 5 TL 36 780 Td {} ET", format!("{row} T* ").repeat(16)));
    let (strange, named) = ("0041".repeat(60), "a".repeat(60));
    let ends = format!("/F1 5 Tf 3 Tr ({}) Tj", "a".repeat(20));
    let garbled = format!("{ends} 0 Tr /F2 5 Tf <{strange}> Tj {ends}");
    assert_eq!(to_read(page(&garbled))?, caused(ReadingCause::Garbled));
    let (mark, side) = ("0 Tr /F2 5 Tf <0041> Tj", format!("0 Tr /F1 5 Tf ({}) Tj", "a".repeat(19)));
    let unseen = format!("{mark} {side} 3 Tr ({named}) Tj {side} {mark}");
    assert_eq!(to_read(page(&unseen))?, caused(ReadingCause::Unseen));
    Ok(())
}

#[test]
fn a_page_is_counted_letter_by_letter_once_more_than_half_of_them_lie_outside_it() -> Tested<()> {
    let page = |outside: usize| {
        let run = |mode: u8, letters: usize| format!("{mode} Tr ({}) Tj ", "a".repeat(letters));
        let inside = [run(0, 3), run(3, 15), run(0, 2)].concat().repeat(8);
        let start = 299_900_usize.saturating_sub(outside.saturating_mul(556));
        let place = format!("{}.{:03}", start / 1_000, start % 1_000);
        let content = format!("BT /F1 1 Tf {place} 500 Td {}{inside} ET", run(0, outside));
        let boxes = "/MediaBox [0 0 612 792] /CropBox [300 0 612 792]";
        Sheet { boxes, resources: "", content: &content, more: Vec::new() }.bytes()
    };
    assert_eq!(to_read(page(160))?, Vec::new());
    assert_eq!(to_read(page(480))?, caused(ReadingCause::Unseen));
    Ok(())
}
