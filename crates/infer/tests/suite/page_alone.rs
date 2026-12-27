use sift_infer::patches::Raster;

use crate::Tested;
use crate::page_scans::{Alone, LABEL_SETS, Models, PageBack, REGION_WORDS, TALL, WIDE, page, page_of, text_of};

fn assert_pages_come_back_as_their_regions_read_alone(set: usize) -> Tested {
    let models = Models::new()?;
    let labels = LABEL_SETS.get(set).copied().ok_or("a set of labels")?;
    let pages = [page(5)?, page(6)?, page(7)?];
    let (mut outliner, mut reader) = (models.outliner()?, models.reader()?.bounded(REGION_WORDS));
    let mut kinds = Vec::new();
    let seen = models.scanned(&pages, labels)?;
    for (id, picture) in (1_u64..).zip(&pages) {
        let raster = Raster { height: usize::try_from(TALL)?, width: usize::try_from(WIDE)?, pixels: picture.pixels() };
        let regions = outliner.regions(&[raster])?.into_iter().next().unwrap_or_default();
        kinds.extend(regions.iter().map(|region| region.kind));
        let mut alone = Alone { reader: &mut reader, page: picture, labels, most: REGION_WORDS };
        let read: Result<Vec<PageBack>, _> = regions.iter().map(|region| alone.read(region)).collect();
        let wanted = page_of(read?);
        assert_eq!(text_of(&seen, id), Some(wanted), "page {id} with {labels:?}");
    }
    let single = models.scanned(&pages[..1], labels)?;
    assert_eq!(text_of(&single, 1), text_of(&seen, 1));
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds, [0, 2]);
    Ok(())
}

#[test]
fn a_page_comes_back_as_its_regions_read_one_by_one_in_their_order_whoever_sits_beside_it() -> Tested {
    assert_pages_come_back_as_their_regions_read_alone(0)
}

#[test]
fn a_page_with_charts_and_formulas_comes_back_as_its_regions_read_one_by_one() -> Tested {
    assert_pages_come_back_as_their_regions_read_alone(1)
}

#[test]
fn a_page_with_seals_and_displayed_formulas_comes_back_as_its_regions_read_one_by_one() -> Tested {
    assert_pages_come_back_as_their_regions_read_alone(2)
}

#[test]
fn a_page_with_numbers_and_footers_comes_back_as_its_regions_read_one_by_one() -> Tested {
    assert_pages_come_back_as_their_regions_read_alone(3)
}
