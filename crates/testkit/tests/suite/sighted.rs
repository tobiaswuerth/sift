use sift_testkit::recited::{PromptToken, TokenSight, recited};
use sift_testkit::sighted::{PictureGiven, sighted};
use sift_testkit::tiny_reader::{READER_HIDDEN, SIGHT_COLOURS, SIGHT_PATCH, TinyReader, published};

type Tested = Result<(), Box<dyn std::error::Error>>;

const ROWS: usize = 4;
const COLUMNS: usize = 6;

fn reader() -> Result<TinyReader, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    published(kept.path())
}

fn pixels(rows: usize, columns: usize) -> Vec<u8> {
    let count = rows.saturating_mul(columns).saturating_mul(SIGHT_PATCH * SIGHT_PATCH * SIGHT_COLOURS);
    (0..count).map(|at| u8::try_from(at.saturating_mul(37).saturating_add(11) % 251).unwrap_or(0)).collect()
}

fn prompt(features: Vec<Vec<f32>>) -> Vec<PromptToken> {
    let word = |id: u32, place: u32| PromptToken { sight: TokenSight::Word(id), place: [place; 3] };
    let blocks = (0_u32..2).flat_map(|row| (0_u32..3).map(move |column| [1, row, column]));
    let seen =
        features.into_iter().zip(blocks).map(|(row, place)| PromptToken { sight: TokenSight::Picture(row), place });
    std::iter::once(word(5, 0)).chain(seen).chain(std::iter::once(word(9, 3))).collect()
}

#[test]
fn a_picture_gives_one_row_of_features_for_each_block_of_its_patches() -> Tested {
    let reader = reader()?;
    let pixels = pixels(ROWS, COLUMNS);
    let features = sighted(&reader, &PictureGiven { rows: ROWS, columns: COLUMNS, pixels: &pixels });
    assert_eq!(features.iter().map(Vec::len).collect::<Vec<usize>>(), vec![READER_HIDDEN; 6]);
    assert_eq!(recited(&reader, &prompt(features), 6), [13, 20, 22, 22, 36, 9]);
    Ok(())
}

#[test]
fn the_same_pixels_cut_into_another_grid_read_differently() -> Tested {
    let reader = reader()?;
    let pixels = pixels(ROWS, COLUMNS);
    let wide = sighted(&reader, &PictureGiven { rows: ROWS, columns: COLUMNS, pixels: &pixels });
    let tall = sighted(&reader, &PictureGiven { rows: COLUMNS, columns: ROWS, pixels: &pixels });
    assert_eq!(tall.len(), wide.len());
    assert_ne!(tall, wide);
    Ok(())
}
