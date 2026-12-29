use crate::office::Tested;
use crate::office::convert;
use crate::open_furniture::MOST_PIECES;
use crate::open_furniture::headed_paragraphs;

#[test]
fn a_header_and_paragraphs_that_together_are_as_many_blocks_as_a_file_may_give_are_read() -> Tested<()> {
    assert_eq!(convert("letter.fodt", headed_paragraphs(MOST_PIECES.saturating_sub(1)))?.len(), MOST_PIECES);
    Ok(())
}
