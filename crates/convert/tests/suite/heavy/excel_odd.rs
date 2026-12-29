use crate::excel::book;
use crate::excel::shown;
use crate::office::Tested;
use crate::office::convert;

#[test]
fn excel_a_sheet_of_more_than_256_mib_is_read_though_it_is_passed_twice() -> Tested<()> {
    let row = "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Kept</t></is></c></row>";
    let blanks = format!("{}<x/>", " ".repeat(1 << 20)).repeat(257);
    let bytes = book(&[shown("Wide", &format!("<sheetData>{row}{blanks}</sheetData>"))])?;
    let blocks = convert("wide.xlsx", bytes)?;
    assert_eq!(blocks.iter().map(|block| block.text.as_str()).collect::<Vec<&str>>(), ["| Kept |\n| --- |"]);
    Ok(())
}
