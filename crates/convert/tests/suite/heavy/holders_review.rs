use crate::holders_review::MOST_PIECES;
use crate::holders_review::empty_rows;
use crate::html_text::page;
use crate::office::Tested;

#[test]
fn a_web_table_of_one_column_with_as_many_empty_rows_as_a_file_may_give_blocks_is_read() -> Tested<()> {
    assert_eq!(page(&empty_rows(MOST_PIECES))?, Vec::new());
    Ok(())
}
