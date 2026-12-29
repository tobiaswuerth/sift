use crate::office::Tested;
use crate::picture_kit::seen;
use crate::picture_kit::without_text;
use crate::pictures_tiff::paged;
use crate::pictures_tiff::told;

#[test]
fn a_tiff_of_20000_pages_is_read_and_smaller_copies_count_among_them() -> Tested<()> {
    let refusal = Some("holds more than 20,000 pages: split it");
    assert_eq!(seen("a.tif", paged(20_000, 0)?)?, vec![without_text("", 20_000)]);
    assert_eq!(seen("a.tif", paged(1, 19_999)?)?, vec![without_text("", 1)]);
    assert_eq!(told(paged(1, 20_000)?).as_deref(), refusal);
    Ok(())
}
