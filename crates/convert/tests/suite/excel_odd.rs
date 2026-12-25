use crate::excel::{book, book_with, shared_xml, shown};
use crate::office::{Tested, convert};

#[test]
fn excel_a_cell_as_long_as_excel_lets_it_be_is_read_however_it_is_written() -> Tested<()> {
    let longest = 32_767;
    let wide = "\u{6f6e}".repeat(longest);
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData>";
    for (written, shown_as) in [(wide.clone(), wide), ("_x0041_".repeat(longest), "A".repeat(longest))] {
        let strings = shared_xml(&format!("<si><t>{written}</t></si>"));
        let blocks = convert("long.xlsx", book_with(&[shown("Long", body)], Some(&strings), None)?)?;
        let Some(block) = blocks.first() else { return Err("a table".into()) };
        assert_eq!(block.text, format!("| {shown_as} |\n| --- |"));
    }
    Ok(())
}

#[test]
fn excel_what_no_number_says_is_shown_as_it_is_written_and_costs_no_other_cell() -> Tested<()> {
    let body = concat!(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>NaN</v></c><c r=\"B1\"><v> abc </v></c>",
        "<c r=\"C1\" t=\"b\"><v>maybe</v></c><c r=\"D1\"><v>7</v></c><c r=\"E1\"><v>1e999</v></c></row></sheetData>",
        "<mergeCells><mergeCell ref=\"A1\"/></mergeCells>",
    );
    let blocks = convert("odd.xlsx", book(&[shown("Odd", body)])?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| NaN | abc | maybe | 7 | 1e999 |\n| --- | --- | --- | --- | --- |");
    Ok(())
}

#[test]
fn excel_a_cell_of_exactly_256_kib_is_read_wherever_it_is_written() -> Tested<()> {
    let longest = "x".repeat(256 << 10);
    let cell = |kind: &str, held: &str| {
        format!("<sheetData><row r=\"1\"><c r=\"A1\" t=\"{kind}\">{held}</c></row></sheetData>")
    };
    let strings = shared_xml(&format!("<si><t>{longest}</t></si>"));
    for body in [
        cell("s", "<v>0</v>"),
        cell("inlineStr", &format!("<is><t>{longest}</t></is>")),
        cell("str", &format!("<v>{longest}</v>")),
    ] {
        let blocks = convert("long.xlsx", book_with(&[shown("Long", &body)], Some(&strings), None)?)?;
        assert_eq!(blocks.first().map(|block| block.text.matches('x').count()), Some(256 << 10));
    }
    Ok(())
}

#[test]
fn excel_a_raised_figure_leaves_the_code_of_a_sign_beside_it_whole() -> Tested<()> {
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData>";
    let raised = "<r><rPr><vertAlign val=\"superscript\"/></rPr><phonetic><t>x</t></phonetic><t>2_x0041_</t></r>";
    let strings = shared_xml(&format!("<si><r><t>10</t></r>{raised}<r><t>_x005F_x0042_</t></r></si>"));
    let blocks = convert("raised.xlsx", book_with(&[shown("Odd", body)], Some(&strings), None)?)?;
    assert_eq!(blocks.first().map(|block| block.text.as_str()), Some("| 10²A_x0042_ |\n| --- |"));
    Ok(())
}

#[test]
fn excel_a_cell_that_grows_past_its_bound_piece_by_piece_is_refused() -> Tested<()> {
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData>";
    let piece = format!("<t>{}</t>", "tide".repeat(8 << 10));
    let read = |entry: &str| convert("grown.xlsx", book_with(&[shown("Odd", body)], Some(&shared_xml(entry)), None)?);
    for (open, close) in [("", ""), ("<r>", "</r>")] {
        let entry = |pieces: usize| format!("<si>{open}{}{close}</si>", piece.repeat(pieces));
        assert_eq!(read(&entry(8))?.len(), 1, "{open}");
        assert!(read(&entry(9)).is_err_and(|refusal| refusal.to_string().contains("more than 262144 bytes")), "{open}");
    }
    Ok(())
}

#[test]
fn excel_a_sheet_of_more_than_256_mib_is_read_though_it_is_passed_twice() -> Tested<()> {
    let row = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Kept</t></is></c></row>";
    let blanks = format!("{}<x/>", " ".repeat(1 << 20)).repeat(257);
    let bytes = book(&[shown("Wide", &format!("<sheetData>{row}{blanks}</sheetData>"))])?;
    let blocks = convert("wide.xlsx", bytes)?;
    assert_eq!(blocks.iter().map(|block| block.text.as_str()).collect::<Vec<&str>>(), ["| Kept |\n| --- |"]);
    Ok(())
}
