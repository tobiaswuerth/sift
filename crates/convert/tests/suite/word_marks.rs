use sift_core::text::Kind;

use crate::office::{Tested, paragraph, placed};
use crate::word_numbers::{entry, list, outline, read, scheme};

fn marked(mark: &str, runs: &str) -> String {
    format!(
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr><w:rPr>{mark}</w:rPr></w:pPr>\
         {runs}</w:p>"
    )
}

#[test]
fn a_paragraph_that_was_deleted_moved_or_hidden_does_not_count_and_one_that_shows_words_does() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let gone = "<w:del w:id=\"1\"><w:r><w:delText>Fees</w:delText></w:r></w:del>";
    let moved = "<w:moveFrom w:id=\"1\"><w:r><w:t>Fees</w:t></w:r></w:moveFrom>";
    let hidden = "<w:r><w:rPr><w:vanish/></w:rPr><w:t>Fees</w:t></w:r>";
    let shown = "<w:r><w:t>Fees</w:t></w:r>";
    let cases = [
        (marked("<w:del w:id=\"2\"/>", gone), vec!["1 Term", "2 Notice", "3 Dues"]),
        (marked("<w:moveFrom w:id=\"2\"/>", moved), vec!["1 Term", "2 Notice", "3 Dues"]),
        (marked("<w:vanish/>", hidden), vec!["1 Term", "2 Notice", "3 Dues"]),
        (marked("<w:vanish/>", shown), vec!["1 Term", "2 Fees", "3 Notice", "4 Dues"]),
        (
            marked("<w:vanish/>", &format!("{shown}<w:r><w:lastRenderedPageBreak/></w:r>")),
            vec!["1 Term", "2 Fees", "3 Notice", "4 Dues"],
        ),
        (marked("<w:vanish w:val=\"0\"/>", hidden), vec!["1 Term", "3 Notice", "4 Dues"]),
        (marked("<w:ins w:id=\"2\"/>", shown), vec!["1 Term", "2 Fees", "3 Notice", "4 Dues"]),
        (marked("<w:del w:id=\"2\"/><w:vanish/>", gone), vec!["1 Term", "2 Notice", "3 Dues"]),
        (marked("<w:b/>", gone), vec!["1 Term", "3 Notice", "4 Dues"]),
    ];
    for (between, expected) in cases {
        let body = [entry(1, 0, "Term"), between.clone(), entry(1, 0, "Notice"), entry(1, 0, "Dues")].concat();
        let said: Vec<_> = read(&body, &numbers)?.into_iter().map(|piece| piece.text).collect();
        assert_eq!(said, expected, "{between}");
    }
    Ok(())
}

#[test]
fn paragraphs_that_a_deleted_mark_joins_are_one_with_the_number_of_the_mark_that_stays() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let del = "<w:del w:id=\"2\"/>";
    let shown = "<w:r><w:t xml:space=\"preserve\">Fees </w:t></w:r>";
    let gone = "<w:del w:id=\"1\"><w:r><w:delText>Fees</w:delText></w:r></w:del>";
    let loose = |mark: &str, text: &str| {
        format!("<w:p><w:pPr><w:rPr>{mark}</w:rPr></w:pPr><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
    };
    let boxed = "<w:r><w:pict><w:txbxContent><w:p><w:r><w:t>inside</w:t></w:r></w:p></w:txbxContent></w:pict></w:r>";
    let bookmark = "<w:bookmarkStart w:id=\"1\" w:name=\"a\"/><w:bookmarkEnd w:id=\"1\"/>";
    let held = |inner: &str| format!("<w:sdt><w:sdtContent>{inner}</w:sdtContent></w:sdt>");
    let (one, two) = (|kind, text: &str| placed(1, kind, text), entry(1, 0, "Dues"));
    let item = |text: &str| one(Kind::Item, text);
    let cases = [
        ([marked(del, shown), entry(1, 0, "due")].concat(), vec![item("1 Fees due"), item("2 Dues")]),
        (
            [marked(del, shown), marked(del, gone), entry(1, 0, "due")].concat(),
            vec![item("1 Fees due"), item("2 Dues")],
        ),
        ([marked(del, shown), marked("", gone)].concat(), vec![item("1 Fees"), item("2 Dues")]),
        (
            [marked(del, &format!("{shown}{boxed}")), entry(1, 0, "due")].concat(),
            vec![item("1 Fees due"), one(Kind::Paragraph, "inside"), item("2 Dues")],
        ),
        (
            [marked("<w:del w:id=\"2\"/><w:vanish/>", shown), entry(1, 0, "due")].concat(),
            vec![item("1 Fees due"), item("2 Dues")],
        ),
        ([loose(del, "See "), entry(1, 0, "below")].concat(), vec![item("1 See below"), item("2 Dues")]),
        ([marked(del, shown), loose("", "due")].concat(), vec![one(Kind::Paragraph, "Fees due"), item("1 Dues")]),
        ([marked(del, shown), paragraph("due")].concat(), vec![one(Kind::Paragraph, "Fees due"), item("1 Dues")]),
        (
            [marked(del, shown), bookmark.to_owned(), held(&entry(1, 0, "due"))].concat(),
            vec![item("1 Fees due"), item("2 Dues")],
        ),
        (
            format!("{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>", marked(del, shown), entry(1, 0, "x")),
            vec![item("1 Fees"), one(Kind::Table, "| 2 x |\n| --- |"), item("3 Dues")],
        ),
        (
            format!("<w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>", marked(del, shown), entry(1, 0, "x")),
            vec![one(Kind::Table, "| 1 Fees | 2 x |\n| --- | --- |"), item("3 Dues")],
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(read(&[body.clone(), two.clone()].concat(), &numbers)?, expected, "{body}");
    }
    let last = [entry(1, 0, "Dues"), marked(del, shown)].concat();
    assert_eq!(read(&last, &numbers)?, [item("1 Dues"), item("2 Fees")]);
    Ok(())
}

#[test]
fn the_entries_of_a_deleted_row_do_not_count() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let row = |properties: &str| format!("<w:tr>{properties}<w:tc>{}</w:tc></w:tr>", entry(1, 0, "x"));
    let table = [row(""), row("<w:trPr><w:del w:id=\"1\"/></w:trPr>"), row("")].concat();
    let body = format!("<w:tbl>{table}</w:tbl>{}", entry(1, 0, "x"));
    let said: Vec<_> = read(&body, &numbers)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(said, ["| 1 x |\n| --- |\n| 2 x |", "3 x"]);
    Ok(())
}

#[test]
fn a_sign_before_the_words_stands_behind_the_number() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let sign = "<w:r><w:sym w:font=\"Symbol\" w:char=\"F0B3\"/></w:r>";
    let body = [marked("", &format!("{sign}<w:r><w:t> 5 mg</w:t></w:r>")), marked("", sign)].concat();
    let said: Vec<_> = read(&body, &numbers)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(said, ["1 ≥ 5 mg", "2 ≥"]);
    Ok(())
}

#[test]
fn a_paragraph_that_ends_a_section_is_not_joined_so_that_the_pages_behind_it_stay_right() -> Tested<()> {
    let ending = |mark: &str, text: &str| {
        format!("<w:p><w:pPr><w:rPr>{mark}</w:rPr><w:sectPr/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
    };
    let body = [ending("<w:del w:id=\"1\"/>", "One"), ending("", "Two"), paragraph("Three")].concat();
    let expected = [(1, "One"), (2, "Two"), (3, "Three")];
    assert_eq!(read(&body, "")?, expected.map(|(page, text)| placed(page, Kind::Paragraph, text)));
    Ok(())
}

#[test]
fn a_page_break_in_the_first_of_two_joined_paragraphs_keeps_its_place() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let broken = "<w:r><w:t>Fees</w:t><w:lastRenderedPageBreak/><w:t xml:space=\"preserve\">and </w:t></w:r>";
    let body = [marked("<w:del w:id=\"1\"/>", broken), entry(1, 0, "dues")].concat();
    assert_eq!(read(&body, &numbers)?, [placed(1, Kind::Item, "1 Fees"), placed(2, Kind::Item, "and dues")]);
    Ok(())
}
