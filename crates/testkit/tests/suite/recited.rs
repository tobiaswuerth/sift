use sift_testkit::recited::{PromptToken, TokenSight, next_word, recited};
use sift_testkit::tiny_reader::{READER_HIDDEN, published};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn words(ids: &[u32]) -> Vec<PromptToken> {
    ids.iter().zip(0_u32..).map(|(id, place)| PromptToken { sight: TokenSight::Word(*id), place: [place; 3] }).collect()
}

#[test]
fn the_reference_decoder_writes_the_same_words_however_many_are_asked_for() -> Tested {
    let folder = tempfile::tempdir()?;
    let reader = published(folder.path())?;
    let prompt = words(&[5, 9, 3, 17]);
    let long = recited(&reader, &prompt, 6);
    assert_eq!(long, PINNED);
    assert_eq!(recited(&reader, &prompt, 3), long.get(..3).unwrap_or_default());
    assert_eq!(next_word(&reader, &prompt), long.first().copied());
    assert_eq!(next_word(&reader, &[]), None);
    Ok(())
}

const PINNED: [u32; 6] = [19, 27, 19, 27, 27, 12];

#[test]
fn a_picture_whose_features_are_a_word_s_row_reads_like_that_word() -> Tested {
    let folder = tempfile::tempdir()?;
    let reader = published(folder.path())?;
    let table = reader.weight("model.embed_tokens.weight");
    let row = table.chunks(READER_HIDDEN).nth(9).unwrap_or_default().to_vec();
    let mut pictured = words(&[5, 9, 3, 17]);
    if let Some(second) = pictured.get_mut(1) {
        second.sight = TokenSight::Picture(row);
    }
    assert_eq!(recited(&reader, &pictured, 4), recited(&reader, &words(&[5, 9, 3, 17]), 4));
    Ok(())
}

#[test]
fn where_a_token_stands_changes_what_is_written() -> Tested {
    let folder = tempfile::tempdir()?;
    let reader = published(folder.path())?;
    let mut moved = words(&[5, 9, 3, 17]);
    if let Some(second) = moved.get_mut(1) {
        second.place = [1, 7, 2];
    }
    assert_eq!(recited(&reader, &moved, 6), MOVED);
    Ok(())
}

const MOVED: [u32; 6] = [27, 27, 19, 11, 11, 11];
