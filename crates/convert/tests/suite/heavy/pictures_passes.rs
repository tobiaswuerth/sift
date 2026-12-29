use crate::office::Tested;
use crate::picture_kit::gray_page;
use crate::picture_kit::tag;
use crate::picture_kit::tiff_of;
use crate::picture_kit::unseen;
use crate::pictures_passes::PROGRESSIVE;
use crate::pictures_passes::TOO_OFTEN;
use crate::pictures_passes::framed;
use crate::pictures_passes::scanned;

const NO_FRAME: &str = "cannot be decoded: its JPEG has no frame";

const STRIPS_AT: u32 = 122;

#[test]
fn the_strips_of_a_tiff_weigh_with_all_their_scans_together() -> Tested<()> {
    let refusal = |scans: usize| -> Tested<String> {
        let jpeg = scanned(framed(PROGRESSIVE, [4_096, 1_024], 1)?, &[1], scans.saturating_sub(1))?;
        let [places, lengths] = [STRIPS_AT, u32::try_from(jpeg.len())?].map(|same| {
            let mut each = vec![same; 16];
            each.push(4);
            each
        });
        let shape = vec![tag(259, &[7]), tag(273, &places), tag(278, &[1_024]), tag(279, &lengths)];
        let mut page = gray_page(4_096, 17 * 1_024, shape)?;
        page.strip = jpeg;
        unseen("a.tif", tiff_of(&[page])?)
    };
    assert_eq!(refusal(32)?, NO_FRAME);
    assert_eq!(refusal(33)?, TOO_OFTEN);
    Ok(())
}
