use sift_proto::reading::SCAN_LONGEST;

use crate::office::Tested;
use crate::pdf_kit::undrawn;
use crate::picture_kit::Bitmap;
use crate::picture_kit::answers;
use crate::picture_kit::picture;

#[test]
fn a_picture_too_narrow_at_the_size_asked_for_is_not_drawn_and_a_larger_one_shrinks_to_4194304_pixels() -> Tested<()> {
    let line = Bitmap::plain(200, 1, 24, vec![0; 600]).bytes()?;
    let narrow = "is less than one pixel wide at the size asked for";
    assert_eq!(answers("a.bmp", line.clone(), &[1], 99)?, vec![undrawn(1, narrow)]);
    assert_eq!(answers("a.bmp", line.clone(), &[1], 0)?, vec![undrawn(1, narrow)]);
    assert_eq!(picture("a.bmp", line.clone(), 100)?.pixels.len(), 300);
    assert_eq!(picture("a.bmp", line, 200)?.pixels.len(), 600);
    let scan = Bitmap::plain(1760, 2432, 1, vec![0; 220 * 2432]).bytes()?;
    let page = picture("a.bmp", scan, SCAN_LONGEST)?;
    assert_eq!((page.width, page.height), (1742, 2407));
    Ok(())
}
