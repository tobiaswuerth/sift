use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::Body;

use crate::office::{Tested, placed};
use crate::pdf_kit::{assembled, fields, read_pdf, stream};
use crate::pdf_reading::LETTER_PAGE;

const HALF_A_MEBIBYTE: usize = 512 << 10;
const LABELS: &str = "BT /F1 12 Tf 72 720 Td (Name of the ship) Tj 0 -100 Td (Berth) Tj ET";

pub(crate) fn parts(annotations: &[&str], content: &str) -> Vec<Vec<u8>> {
    let numbers = (7_usize..).take(annotations.len()).map(|number| format!("{number} 0 R")).collect::<Vec<_>>();
    let fields = numbers.join(" ");
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R /AcroForm 6 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R {LETTER_PAGE} /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R \
             /Annots [{fields}] >>"
        )
        .into_bytes(),
        stream("", content.as_bytes()),
        format!("<< /Fields [{fields}] /DA (/F1 12 Tf 0 g) /DR << /Font << /F1 3 0 R >> >> >>").into_bytes(),
    ];
    objects.extend(annotations.iter().map(|own| format!("<< /Type /Annot {own} >>").into_bytes()));
    objects
}

pub(crate) fn form(annotations: &[&str], content: &str) -> Vec<u8> {
    assembled(&parts(annotations, content), "")
}

pub(crate) fn field(kind: &str, place: &str, rest: &str) -> String {
    format!("/Subtype /Widget /FT /{kind} /T (field at {place}) /Rect [{place}] {rest}")
}

fn told(annotations: &[&str], content: &str) -> Tested<Vec<Piece>> {
    let all = read_pdf("form.pdf", Sent::Bytes(form(annotations, content)))?;
    match all.into_iter().next().ok_or("a readout")?.body {
        Body::Blocks(pieces) => Ok(pieces),
        other @ (Body::Raw(_) | Body::Refused(_) | Body::Unread(_)) => Err(format!("{other:?}").into()),
    }
}

fn added(annotations: &[&str]) -> Tested<Vec<String>> {
    let (all, bare) = (told(annotations, LABELS)?, told(&[], LABELS)?);
    assert_eq!(all.get(..bare.len()), Some(&bare[..]));
    Ok(all.into_iter().skip(bare.len()).map(|piece| piece.text).collect())
}

#[test]
fn what_a_form_was_filled_with_stands_behind_the_text_of_its_page_from_the_top_down() -> Tested<()> {
    let ship = field("Tx", "72 680 300 700", "/V (Lantern of Northvale)");
    let berth = field("Ch", "72 580 300 600", "/Ff 131072 /Opt [(Quay) (Pier)] /V (Pier)");
    let list = field("Ch", "320 580 500 600", "/Opt [(Spring) (Autumn)] /V (Autumn)");
    let blocks = told(&[&berth, &list, &ship], LABELS)?;
    let expected = [
        placed(1, Kind::Paragraph, "Lantern of Northvale"),
        placed(1, Kind::Paragraph, "Pier"),
        placed(1, Kind::Paragraph, "Autumn"),
    ];
    assert_eq!(blocks.get(blocks.len().saturating_sub(3)..), Some(&expected[..]));
    assert_eq!(added(&[&berth, &list, &ship])?, ["Lantern of Northvale", "Pier", "Autumn"]);
    Ok(())
}

#[test]
fn a_note_typed_on_a_page_is_text_and_a_comment_that_opens_is_not() -> Tested<()> {
    let typed = "/Subtype /FreeText /Rect [72 400 300 440] /DA (/F1 12 Tf 0 g) /Contents (Moved to the north quay)";
    let comment = "/Subtype /Text /Rect [72 300 90 320] /Contents (Is this right?)";
    assert_eq!(added(&[comment, typed])?, ["Moved to the north quay"]);
    Ok(())
}

#[test]
fn fields_that_show_nothing_and_secret_ones_give_nothing() -> Tested<()> {
    let place = "72 680 300 700";
    let cases = [
        field("Tx", place, ""),
        field("Tx", place, "/V ()"),
        field("Tx", place, "/V (  )"),
        field("Tx", place, "/V (hidden) /F 2"),
        field("Tx", place, "/V (for the printer alone) /F 32"),
        field("Tx", place, "/V (secret word) /Ff 8192"),
        field("Btn", place, "/V /Yes /AS /Yes"),
        field("Tx", "700 680 900 700", "/V (beside the page)"),
        "/Subtype /FreeText /Rect [72 400 300 440] /Contents (hidden) /F 2".to_owned(),
    ];
    for case in &cases {
        assert_eq!(added(&[case])?, Vec::<String>::new(), "{case}");
    }
    Ok(())
}

#[test]
fn a_filled_field_of_several_lines_is_one_paragraph_and_equal_ones_are_all_told() -> Tested<()> {
    let lines = field("Tx", "72 600 300 700", "/Ff 4096 /V (Lantern\\r\\rNorthvale)");
    let same = [field("Tx", "72 500 300 520", "/V (12)"), field("Tx", "72 400 300 420", "/V (12)")];
    assert_eq!(added(&[&lines, &same[0], &same[1]])?, ["Lantern\nNorthvale", "12", "12"]);
    Ok(())
}

#[test]
fn a_field_of_formatted_text_gives_its_words_without_the_markup() -> Tested<()> {
    let formatted = "/Ff 33554432 /V (Lantern of Northvale) /RV (<body><p>Lantern <b>of</b> Northvale</p></body>)";
    assert_eq!(added(&[&field("Tx", "72 600 300 700", formatted)])?, ["Lantern of Northvale"]);
    Ok(())
}

fn shared(fields: usize, letter: &str) -> Vec<u8> {
    let place = |at: usize| format!("72 {} 300 {}", at.saturating_add(1), at.saturating_add(3));
    let text = format!("/V {} 0 R", fields.saturating_add(7));
    let widgets: Vec<String> = (0..fields).map(|at| field("Tx", &place(at), &text)).collect();
    let widgets: Vec<&str> = widgets.iter().map(String::as_str).collect();
    let mut objects = parts(&widgets, "");
    objects.push(format!("({})", letter.repeat(HALF_A_MEBIBYTE)).into_bytes());
    assembled(&objects, "")
}

#[test]
fn many_fields_that_share_one_long_text_are_refused_before_the_memory_is_used_up() -> Tested<()> {
    let read = |fields: usize, letter: &str| read_pdf("form.pdf", Sent::Bytes(shared(fields, letter)));
    assert!(
        matches!(read(8, "t")?.as_slice(), [one] if matches!(&one.body, Body::Blocks(pieces) if pieces.len() == 8))
    );
    for letter in ["t", " "] {
        let refused = read(9, letter).err().ok_or("a refusal")?.to_string();
        assert_eq!(refused, "the file holds more text than the converter returns");
    }
    Ok(())
}

#[test]
fn a_page_with_nothing_but_a_filled_form_holds_text() -> Tested<()> {
    let ship = field("Tx", "72 680 300 700", "/V (Lantern)");
    assert_eq!(told(&[&ship], "")?, [placed(1, Kind::Paragraph, "Lantern")]);
    let read = |annotations: &[&str]| read_pdf("form.pdf", Sent::Bytes(form(annotations, "")));
    assert_eq!(read(&[&ship])?.first().map(|one| one.fields.clone()), Some(fields(None, None, 1, 0)));
    assert_eq!(read(&[])?.first().map(|one| one.fields.clone()), Some(fields(None, None, 1, 1)));
    Ok(())
}
