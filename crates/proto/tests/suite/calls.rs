use sift_core::page::DecoderTask;
use sift_core::wire::Damaged;
use sift_proto::agent::{MOST_DEVICES_TOLD, MOST_HOSTINGS_TOLD};
use sift_proto::asks::{MOST_SOUGHT, MOST_TOKEN};
use sift_proto::calls::{
    CallWork, CropAsked, MOST_CROPS, MOST_OUTLINED, MOST_REGION_LABEL, MOST_REGIONS, MOST_ROW_TOKENS, MOST_ROWS,
};
use sift_proto::page::{LEAST_CROP_SIDE, Picture};
use sift_proto::worker::{MOST_LADDER, MOST_PATH, MOST_SIGNED, ModelKind, SIGN_EVERY, VERSION};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn picture(width: u32, height: u32) -> Result<Picture, Damaged> {
    let count = width.saturating_mul(height).saturating_mul(3);
    let pixels = (0..count).map(|byte| u8::try_from(byte % 251).unwrap_or(0)).collect();
    Picture::new(width, height, pixels)
}

#[test]
fn the_bounds_of_the_conversations_keep_their_values() {
    assert_eq!((VERSION, SIGN_EVERY.as_secs(), LEAST_CROP_SIDE), (18, 1, 4));
    assert_eq!([MOST_ROWS, MOST_ROW_TOKENS, MOST_OUTLINED, MOST_REGIONS, MOST_CROPS], [65_536, 65_536, 64, 4_096, 256]);
    assert_eq!((MOST_REGION_LABEL, MOST_PATH, MOST_TOKEN), (64, 4_096, 1_024));
    assert_eq!([MOST_LADDER, MOST_SIGNED, MOST_SOUGHT, MOST_DEVICES_TOLD, MOST_HOSTINGS_TOLD], [16, 64, 16, 64, 1_024]);
}

#[test]
fn a_kind_of_model_is_read_back_from_its_own_byte_and_every_other_byte_is_refused() {
    let kinds = [
        ModelKind::Embedding,
        ModelKind::Ranking,
        ModelKind::Layout,
        ModelKind::Lines,
        ModelKind::Reading,
        ModelKind::Describing,
    ];
    assert_eq!(kinds.map(ModelKind::tag), [0, 1, 2, 3, 4, 5]);
    assert_eq!([0, 1, 2, 3, 4, 5].map(ModelKind::of), kinds.map(Ok));
    for byte in 6..=u8::MAX {
        assert_eq!(ModelKind::of(byte), Err(Damaged), "{byte}");
    }
}

#[test]
fn a_call_of_rows_weighs_its_count_times_its_longest_row_and_holds_a_piece_a_row() {
    let rows = vec![vec![1, 2, 3], vec![4], Vec::new()];
    let encode = CallWork::Encode { rows: rows.clone() };
    let rank = CallWork::Rank { pairs: rows };
    assert_eq!([(encode.units(), encode.pieces()), (rank.units(), rank.pieces())], [(9, 3); 2]);
    let empty = CallWork::Encode { rows: Vec::new() };
    let hollow = CallWork::Rank { pairs: vec![Vec::new(); 5] };
    assert_eq!((empty.units(), empty.pieces(), hollow.units(), hollow.pieces()), (0, 0, 0, 5));
}

#[test]
fn a_call_of_pictures_weighs_and_holds_one_piece_a_picture() -> Tested {
    let one = picture(4, 4)?;
    let crops = (0..3).map(|_| CropAsked { task: DecoderTask::Table, picture: one.clone() }).collect();
    let works = [
        CallWork::Outline { pages: vec![one.clone(); 2], lines: Some(1) },
        CallWork::Read { crops },
        CallWork::Describe { crops: vec![one; 4] },
        CallWork::Describe { crops: Vec::new() },
    ];
    let weighed: Vec<(u64, u32)> = works.iter().map(|work| (work.units(), work.pieces())).collect();
    assert_eq!(weighed, [(2, 2), (3, 3), (4, 4), (0, 0)]);
    Ok(())
}

fn inside(source: &Picture, left: u32, top: u32, width: u32, height: u32) -> Vec<u8> {
    let at = |x: u32, y: u32| {
        let place = y.saturating_mul(source.width()).saturating_add(x).saturating_mul(3);
        usize::try_from(place).unwrap_or(0)
    };
    let row = |y| source.pixels().get(at(left, y)..at(left.saturating_add(width), y)).unwrap_or_default();
    (top..top.saturating_add(height)).flat_map(row).copied().collect()
}

#[test]
fn a_picture_is_cut_to_the_box_around_its_corners_widened_to_whole_pixels() -> Tested {
    let whole = picture(10, 8)?;
    let slanted = [2.5, 1.2, 7.1, 1.0, 7.4, 6.5, 2.2, 6.0];
    let cut = whole.cropped(&slanted).ok_or("a crop")?;
    assert_eq!((cut.width(), cut.height()), (6, 6));
    assert_eq!(cut.pixels(), inside(&whole, 2, 1, 6, 6));
    Ok(())
}

#[test]
fn a_box_past_the_edges_of_a_picture_is_cut_at_them() -> Tested {
    let whole = picture(10, 8)?;
    let beyond = [-30.0, -4.0, 90.0, -4.0, 90.0, 70.0, -30.0, 70.0];
    assert_eq!(whole.cropped(&beyond), Some(whole.clone()));
    let corner = [6.0, 4.0, 40.0, 40.0];
    let cut = whole.cropped(&corner).ok_or("a crop")?;
    assert_eq!((cut.width(), cut.height()), (4, 4));
    assert_eq!(cut.pixels(), inside(&whole, 6, 4, 4, 4));
    Ok(())
}

#[test]
fn a_box_with_a_side_under_four_pixels_or_without_corners_gives_no_picture() -> Tested {
    let whole = picture(10, 8)?;
    let least = whole.cropped(&[1.0, 1.0, 5.0, 5.0]).map(|cut| (cut.width(), cut.height()));
    assert_eq!(least, Some((4, 4)));
    let narrow = [1.0, 1.0, 4.0, 7.0];
    let flat = [1.0, 1.0, 8.0, 4.0];
    let outside = [20.0, 20.0, 40.0, 40.0];
    for corners in [&narrow[..], &flat, &outside, &[], &[3.0]] {
        assert_eq!(whole.cropped(corners), None, "{corners:?}");
    }
    Ok(())
}
