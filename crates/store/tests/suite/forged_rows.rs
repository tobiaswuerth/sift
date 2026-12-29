use crate::forged_pages::{Forged, broken, document_of};

const COUNTS: usize = 8;

pub(crate) fn noted(refused_by: &[u8]) -> Forged {
    Forged::document(|writer| {
        writer.bytes(refused_by);
        (0..COUNTS).for_each(|_| writer.number(0));
        writer.text("");
    })
}

#[test]
fn the_model_that_refused_a_page_is_named_by_a_whole_hash_or_not_at_all_or_the_row_is_damaged() {
    let named = |hash: &[u8]| document_of(&noted(hash)).map(|row| row.map(|row| row.refused_by.is_some()));
    assert_eq!((named(&[]), named(&[7; 32])), (Ok(Some(false)), Ok(Some(true))));
    for forged in [&[7; 1][..], &[7; 31], &[7; 33]] {
        assert_eq!(document_of(&noted(forged)), Err(broken()), "{forged:?}");
    }
}
