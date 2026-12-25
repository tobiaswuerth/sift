use sift_infer::lines::grey::GreyPage;
use sift_infer::lines::sheet::{DetectorSheet, Print, SheetPlan, SheetSize};
use sift_infer::patches::Raster;
use sift_testkit::seeded::Seeded;

use crate::Tested;

const WHITE: u8 = 255;

pub(crate) fn toned(height: usize, width: usize, tone: impl Fn(usize, usize) -> u8) -> GreyPage {
    let dots = (0..height).flat_map(|row| (0..width).map(move |column| [row, column]));
    let pixels: Vec<u8> = dots.flat_map(|[row, column]| [tone(row, column); 3]).collect();
    GreyPage::of(&Raster { height, width, pixels: &pixels })
}

pub(crate) const fn plan(height: usize, width: usize, print: Print) -> SheetPlan {
    SheetPlan { size: SheetSize { height, width }, print }
}

fn strip_of(bytes: &[u8]) -> GreyPage {
    toned(1, bytes.len(), |_, column| bytes.get(column).copied().unwrap_or(0))
}

pub(crate) fn sheet_of(page: &GreyPage, plan: SheetPlan) -> DetectorSheet {
    let unlaid = DetectorSheet { plan, scale: 0.0, ink: Vec::new() };
    DetectorSheet::laid(page, plan, 1).unwrap_or(unlaid)
}

fn tones(page: &GreyPage, height: usize, width: usize) -> Vec<f32> {
    let sheet = sheet_of(page, plan(height, width, Print::Usual));
    sheet.ink.iter().map(|ink| ((1.0 - ink) * 255.0).round()).collect()
}

#[test]
fn a_page_turns_grey_by_the_share_of_each_colour() {
    let pixels = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 10, 20, 30, 201, 201, 201];
    let page = GreyPage::of(&Raster { height: 2, width: 3, pixels: &pixels });
    assert_eq!(page.bytes(), [76, 150, 29, 255, 18, 201]);
    assert_eq!([page.height(), page.width()], [2, 3]);
}

#[test]
fn a_dim_page_is_lifted_by_its_bright_tone_and_a_clear_one_is_left() {
    assert_eq!(strip_of(&[100, 100, 100, 120]).bytes(), [206, 206, 206, 248]);
    let dim: Vec<u8> = [10, 200].into_iter().chain([100; 38]).collect();
    let lifted: Vec<u8> = [24, 255].into_iter().chain([242; 38]).collect();
    assert_eq!(strip_of(&dim).bytes(), lifted);
    let pages: [[u8; 2]; 8] =
        [[39, 39], [40, 40], [149, 149], [150, 150], [100, 199], [100, 200], [24, 100], [25, 100]];
    let told = pages.map(|[most, few]| {
        let tones: Vec<u8> = [most; 6].into_iter().chain([few; 4]).collect();
        strip_of(&tones).bytes() != tones
    });
    assert_eq!(told, [false, true, true, false, true, false, false, true]);
    assert_eq!(strip_of(&[]).bytes(), [0_u8; 0]);
}

#[test]
fn a_page_is_laid_upright_unless_it_is_clearly_wider_than_high() {
    let usual = |height: usize, width: usize| SheetPlan::usual(&toned(height, width, |_, _| WHITE));
    assert_eq!(usual(20, 23), plan(1024, 768, Print::Usual));
    assert_eq!(usual(20, 24), plan(768, 1024, Print::Usual));
    assert_eq!(usual(0, 0), plan(1024, 768, Print::Usual));
}

#[test]
fn a_page_laid_smaller_is_averaged_by_area_and_the_rest_of_the_sheet_is_white() {
    let page = toned(4, 4, |row, column| if row < 2 && column < 2 { 204 } else { 255 });
    let sheet = sheet_of(&page, plan(2, 3, Print::Usual));
    assert_eq!(
        sheet.ink,
        [0.2, 0.0, 0.0, 0.0, 0.0, 0.0].map(|ink: f32| if ink > 0.0 { 1.0 - 204.0 / 255.0 } else { 0.0 })
    );
    assert_eq!((sheet.scale, sheet.plan), (0.5, plan(2, 3, Print::Usual)));
    assert_eq!(tones(&strip_of(&[30, 90, 255]), 1, 2), [50.0, 200.0]);
    assert_eq!(tones(&strip_of(&[201, 202, 203, 205, 255, 255]), 1, 3), [202.0, 204.0, 255.0]);
    assert_eq!(tones(&strip_of(&[0, 255, 255, 255, 255, 255, 255]), 1, 4), [109.0, 255.0, 255.0, 255.0]);
}

#[test]
fn a_page_laid_larger_is_blended_between_neighbours() {
    let page = toned(2, 2, |row, column| match [row, column] {
        [0, 0] => 0,
        [0, _] => 100,
        [_, 0] => 201,
        _ => 255,
    });
    assert_eq!(tones(&page, 3, 3), [0.0, 50.0, 100.0, 100.0, 139.0, 178.0, 201.0, 228.0, 255.0]);
    assert_eq!(tones(&page, 4, 4).get(..8), Some([0.0, 0.0, 100.0, 100.0, 0.0, 0.0, 100.0, 100.0].as_slice()));
    let wide = tones(&page, 5, 5);
    assert_eq!(wide.get(..5), Some([0.0, 0.0, 50.0, 100.0, 100.0].as_slice()));
}

#[test]
fn a_page_of_any_size_keeps_its_one_tone_and_reaches_a_side_of_the_sheet() -> Tested {
    let mut seeded = Seeded::new(41);
    for _ in 0..60 {
        let mut side = |most: u64| usize::try_from(seeded.below(most).saturating_add(1));
        let [height, width, tall, wide] = [side(40)?, side(40)?, side(50)?, side(50)?];
        let sheet = sheet_of(&toned(height, width, |_, _| 204), plan(tall, wide, Print::Usual));
        let inked: Vec<bool> = sheet.ink.iter().map(|ink| (*ink - 0.2).abs() < 1e-6).collect();
        let columns = inked.iter().take(wide).filter(|cell| **cell).count();
        let rows = inked.iter().step_by(wide).filter(|cell| **cell).count();
        let laid = (0..tall).flat_map(|row| (0..wide).map(move |column| row < rows && column < columns));
        assert_eq!(inked, laid.collect::<Vec<bool>>());
        assert!(rows.saturating_add(1) >= tall || columns.saturating_add(1) >= wide, "{rows} of {tall}, {columns}");
    }
    Ok(())
}

#[test]
fn a_sheet_laid_by_several_hands_is_the_one_a_single_hand_lays() -> Tested {
    let mut seeded = Seeded::new(43);
    let page = toned(700, 90, |row, column| u8::try_from((row * 7 + column * 13).rem_euclid(251)).unwrap_or(0));
    for _ in 0..8 {
        let [height, width] = [seeded.below(900) + 1, seeded.below(120) + 1].map(usize::try_from);
        let plan = plan(height?, width?, Print::Usual);
        let alone = DetectorSheet::laid(&page, plan, 1)?;
        for hands in [2, 3, 8] {
            assert_eq!(DetectorSheet::laid(&page, plan, hands)?, alone);
        }
    }
    Ok(())
}
