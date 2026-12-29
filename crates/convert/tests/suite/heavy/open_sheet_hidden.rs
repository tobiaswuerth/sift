use crate::office::Tested;
use crate::open_sheet_hidden::cell_with;
use crate::open_sheet_hidden::refused;
use crate::open_sheet_hidden::row_with;

#[test]
fn open_sheets_merge_no_more_ranges_than_the_converter_reads() -> Tested<()> {
    let merged = cell_with("table:number-columns-spanned=\"2\"", "m");
    let expected = "the sheet `S` merges more than 262144 ranges, more than the converter reads";
    assert_eq!(refused(&row_with("table:number-rows-repeated=\"262145\"", &merged))?, expected);
    Ok(())
}
