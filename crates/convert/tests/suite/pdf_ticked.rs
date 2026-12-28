use sift_core::text::Kind;
use sift_proto::converting::Sent;
use sift_proto::readout::Body;

use crate::office::{Tested, placed};
use crate::pdf_filled::{field, form, parts};
use crate::pdf_kit::{assembled, read_pdf};

const STATUS: &str = "BT /F1 12 Tf 90 700 Td (Single) Tj 100 0 Td (Married) Tj -118 -40 Td (Yes) Tj 60 0 Td (No) Tj ET";
const APPEARANCES: &str = "/AP << /N << /On 5 0 R /Off 5 0 R >> >>";

fn ticked(place: &str, state: &str, rest: &str) -> String {
    field("Btn", place, &format!("/V /{state} /AS /{state} {APPEARANCES} {rest}"))
}

fn lines(annotations: &[String], content: &str) -> Tested<Vec<String>> {
    let annotations: Vec<&str> = annotations.iter().map(String::as_str).collect();
    lines_of(form(&annotations, content))
}

fn lines_of(bytes: Vec<u8>) -> Tested<Vec<String>> {
    let read = read_pdf("form.pdf", Sent::Bytes(bytes))?;
    match read.into_iter().next().ok_or("a readout")?.body {
        Body::Blocks(pieces) => {
            assert!(pieces.iter().all(|piece| *piece == placed(1, Kind::Paragraph, &piece.text)), "{pieces:?}");
            Ok(pieces.iter().flat_map(|piece| piece.text.lines().map(str::to_owned)).collect())
        }
        other @ (Body::Raw(_) | Body::Refused(_) | Body::Unread(_)) => Err(format!("{other:?}").into()),
    }
}

#[test]
fn a_box_to_tick_stands_in_its_line_beside_its_label() -> Tested<()> {
    let boxes = [ticked("72 698 84 710", "Off", ""), ticked("172 698 184 710", "On", "")];
    assert_eq!(lines(&boxes, STATUS)?, ["☐ Single ☒ Married", "Yes No"]);
    let behind = [ticked("96 658 108 670", "On", ""), ticked("152 658 164 670", "Off", "")];
    assert_eq!(lines(&behind, STATUS)?, ["Single Married", "Yes ☒ No ☐"]);
    let chosen = [ticked("72 698 84 710", "On", "/Ff 32768"), ticked("172 698 184 710", "Off", "/Ff 32768")];
    assert_eq!(lines(&chosen, STATUS)?, ["☒ Single ☐ Married", "Yes No"]);
    Ok(())
}

#[test]
fn a_box_without_a_line_a_hidden_one_and_a_button_change_nothing() -> Tested<()> {
    let boxes = [
        ticked("72 500 84 512", "On", ""),
        ticked("72 698 84 710", "On", "/F 2"),
        field("Btn", "172 698 184 710", "/Ff 65536"),
        ticked("700 698 712 710", "On", ""),
        ticked("93 698 105 710", "On", ""),
        ticked("88 698 102 710", "On", ""),
    ];
    for annotation in boxes {
        assert_eq!(lines(std::slice::from_ref(&annotation), STATUS)?, ["Single Married", "Yes No"], "{annotation}");
    }
    assert_eq!(lines(&[ticked("72 698 84 710", "On", "")], "")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn more_boxes_than_are_placed_leave_the_text_whole() -> Tested<()> {
    let every: Vec<String> = (0..1_100).map(|_| ticked("72 698 84 710", "On", "")).collect();
    let read = lines(&every, STATUS)?;
    assert_eq!(read.concat().matches('☒').count(), 1_024);
    assert_eq!(read.concat().replace("☒ ", ""), "Single MarriedYes No");
    Ok(())
}

#[test]
fn a_list_shows_the_words_of_what_is_chosen_and_not_its_code() -> Tested<()> {
    let options = "/Opt [[(DE) (Germany)] [(NO) (Norway)] [(SE) (Sweden)]]";
    let cases = [
        (format!("/Ff 131072 {options} /V (NO) /I [1]"), "Norway"),
        (format!("/Ff 2097152 {options} /V [(DE) (SE)] /I [0 2]"), "Germany, Sweden"),
    ];
    for (rest, shown) in cases {
        let list = field("Ch", "72 580 300 600", &rest);
        assert_eq!(lines(&[list], STATUS)?, ["Single Married", "Yes No", shown], "{rest}");
    }
    Ok(())
}

#[test]
fn a_box_is_ticked_by_whatever_name_its_state_has() -> Tested<()> {
    let place = "72 698 84 710";
    let cases = [
        (ticked(place, "Yes", ""), "☒ Single Married"),
        (ticked(place, "Ja", ""), "☒ Single Married"),
        (ticked(place, "1", "/Ff 32768"), "☒ Single Married"),
        (ticked(place, "Off", "/Ff 32768"), "☐ Single Married"),
        (field("Btn", place, "/V /On /AS ()"), "Single Married"),
        (field("Btn", place, "/V /On"), "Single Married"),
        (field("Btn", place, "/V /On /Ff 32768"), "Single Married"),
    ];
    for (tick, shown) in cases {
        assert_eq!(lines(std::slice::from_ref(&tick), STATUS)?, [shown, "Yes No"], "{tick}");
    }
    Ok(())
}

#[test]
fn a_box_behind_its_label_does_not_go_to_a_column_far_to_the_right() -> Tested<()> {
    let columns = "BT /F1 12 Tf 72 700 Td (Agreed) Tj 0 -40 Td (Signed) Tj 328 40 Td (Berth) Tj 0 -40 Td (Pier) Tj ET";
    let bare = lines(&[], columns)?;
    assert_eq!(bare, ["Agreed", "Signed", "Berth", "Pier"]);
    assert_eq!(lines(&[ticked("130 698 142 710", "On", "")], columns)?, ["Agreed ☒", "Signed", "Berth", "Pier"]);
    assert_eq!(lines(&[ticked("370 698 382 710", "On", "")], columns)?, ["Agreed", "Signed", "☒ Berth", "Pier"]);
    let beside = columns.replace("328 40 Td", "90 40 Td");
    assert_eq!(lines(&[ticked("130 698 142 710", "On", "")], &beside)?, ["Agreed", "Signed", "☒ Berth", "Pier"]);
    let narrow = columns.replace("328 40 Td", "88 40 Td");
    assert_eq!(lines(&[ticked("120 698 132 710", "On", "")], &narrow)?, ["Agreed ☒", "Signed", "Berth", "Pier"]);
    assert_eq!(lines(&[ticked("380 698 392 710", "On", "")], columns)?, ["Agreed", "Signed", "☒ Berth", "Pier"]);
    assert_eq!(lines(&[ticked("300 698 312 710", "On", "")], columns)?, ["Agreed", "Signed", "☒ Berth", "Pier"]);
    Ok(())
}

#[test]
fn a_box_on_a_turned_page_is_left_out_rather_than_put_beside_another_line() -> Tested<()> {
    let upward = "BT /F1 12 Tf 0 1 -1 0 100 72 Tm (A b c d e f) Tj 0 -40 Td (G h i j k l) Tj ET";
    let tick = ticked("60 70 72 100", "On", "");
    let mut objects = parts(&[&tick], upward);
    let page = objects.get_mut(3).ok_or("the page")?;
    *page = String::from_utf8(page.clone())?.replacen("/Type /Page ", "/Type /Page /Rotate 90 ", 1).into_bytes();
    let read = lines_of(assembled(&objects, ""))?.concat();
    assert_eq!(read, "A b c d e fG h i j k l");
    Ok(())
}

#[test]
fn a_box_taller_than_its_line_goes_to_the_line_it_stands_on() -> Tested<()> {
    let close = "BT /F1 12 Tf 90 700 Td (Single) Tj 0 -12 Td (Married) Tj 0 -12 Td (Widowed) Tj ET";
    let tick = |bottom: u32| ticked(&format!("70 {bottom} 88 {}", bottom.saturating_add(20)), "On", "");
    assert_eq!(lines(&[tick(696)], close)?, ["☒ Single", "Married", "Widowed"]);
    assert_eq!(lines(&[tick(684)], close)?, ["Single", "☒ Married", "Widowed"]);
    assert_eq!(lines(&[tick(672)], close)?, ["Single", "Married", "☒ Widowed"]);
    assert_eq!(lines(&[ticked("72 702 84 714", "On", "")], close)?, ["☒ Single", "Married", "Widowed"]);
    let uneven = "BT /F1 12 Tf 72 700.6 Td (Agreed) Tj 0 -40.6 Td (Signed) Tj 80 40 Td (Berth) Tj ET";
    assert_eq!(lines(&[ticked("130 698 142 710", "On", "")], uneven)?, ["Agreed", "Signed", "☒ Berth"]);
    Ok(())
}

#[test]
fn a_box_over_a_printed_square_takes_its_place() -> Tested<()> {
    let squares = "BT /F1 12 Tf 74 700 Td (\\267 Single) Tj 100 0 Td (\\267 Married) Tj ET";
    assert_eq!(lines(&[], squares)?, ["• Single • Married"]);
    let boxes = [ticked("70 698 84 712", "Off", ""), ticked("170 698 184 712", "On", "")];
    assert_eq!(lines(&boxes, squares)?, ["☐ Single ☒ Married"]);
    let twice =
        [ticked("70 698 84 712", "On", ""), ticked("72 698 73.5 712", "On", ""), ticked("70 698 84 712", "On", "")];
    assert_eq!(lines(&twice, "BT /F1 12 Tf 74 700 Td (\\267 Single) Tj ET")?.concat().replace(' ', ""), "☒☒☒Single");
    let cases = [
        ("70 698 140 712", "(Single)", "(Single)"),
        ("70 698 84 712", "(Single)", "(Single)"),
        ("108 698 122 712", "(Single)", "(Single) ☒"),
        ("70 698 84 712", "A     b", "A ☒     b"),
    ];
    for (place, words, shown) in cases {
        let words = words.replace('(', "\\(").replace(')', "\\)");
        let read = lines(&[ticked(place, "On", "")], &format!("BT /F1 12 Tf 74 700 Td ({words}) Tj ET"))?.concat();
        assert_eq!(
            read.split_whitespace().collect::<Vec<_>>(),
            shown.split_whitespace().collect::<Vec<_>>(),
            "{place}"
        );
    }
    Ok(())
}

#[test]
fn the_boxes_of_a_page_of_very_much_text_are_left_out() -> Tested<()> {
    let words = "tide and quay and pier and dock ".repeat(16);
    let row = |mode: u32| format!("{mode} Tr 0 -4 Td ({words}) Tj ");
    for mode in [0, 3] {
        let long = format!("BT /F1 1 Tf 90 700 Td (Single) Tj {}{}ET", row(mode).repeat(70), row(0).repeat(70));
        let read = lines(&[ticked("72 698 84 710", "On", "")], &long)?.concat();
        assert!(read.starts_with("Single"), "{mode}: {read:.40}");
    }
    let short =
        lines(&[ticked("72 698 84 710", "On", "")], "BT /F1 12 Tf 90 700 Td (Single) Tj 3 Tr 0 -40 Td (x) Tj ET")?;
    assert_eq!(short.first().map(String::as_str), Some("☒ Single"));
    Ok(())
}

#[test]
fn several_boxes_before_one_word_stand_as_they_stand_on_the_page() -> Tested<()> {
    let boxes = [ticked("74 698 84 708", "On", ""), ticked("60 698 70 708", "Off", "")];
    assert_eq!(lines(&boxes, STATUS)?, ["☐ ☒ Single Married", "Yes No"]);
    Ok(())
}

#[test]
fn a_list_is_read_up_to_its_bounds() -> Tested<()> {
    let long = |chosen: &str| {
        let options = "(o) ".repeat((16 << 10) - 1);
        let list = field("Ch", "72 580 300 600", &format!("/Ff 2097152 /Opt [{options}(last) (beyond)] /V ({chosen})"));
        lines(&[list], STATUS)
    };
    assert_eq!(long("last")?, ["Single Married", "Yes No", "last"]);
    assert_eq!(long("beyond")?, ["Single Married", "Yes No"]);
    let list = field("Ch", "72 580 300 600", &format!("/Ff 2097152 /Opt [{}] /V 8 0 R", "8 0 R ".repeat(4_000)));
    let mut objects = parts(&[&list], STATUS);
    objects.push(format!("({})", "tide".repeat(128 << 10)).into_bytes());
    let refused = read_pdf("form.pdf", Sent::Bytes(assembled(&objects, ""))).err().ok_or("a refusal")?.to_string();
    assert_eq!(refused, "the file holds more text than the converter returns");
    Ok(())
}
