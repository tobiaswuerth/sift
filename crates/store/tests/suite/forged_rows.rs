use sift_core::num::wide;

use crate::forged_pages::{Forged, broken, document_of};
use crate::layering::Tested;

pub(crate) fn waiting(spans: &[[u64; 3]]) -> Forged {
    noted(spans, &[])
}

fn noted(spans: &[[u64; 3]], figures: &[[u64; 6]]) -> Forged {
    Forged::document(|writer| {
        (0..8).for_each(|_| writer.number(0));
        writer.text("");
        writer.number(wide(spans.len()));
        for [first, last, cause] in spans {
            writer.number(*first);
            writer.number(*last);
            writer.byte(u8::try_from(*cause).unwrap_or(u8::MAX));
        }
        writer.number(wide(figures.len()));
        for [page, part, edges @ ..] in figures {
            writer.number(*page);
            writer.number(*part);
            writer.raw(&edges.map(|edge| u8::try_from(edge).unwrap_or(u8::MAX)));
        }
    })
}

#[test]
fn figures_that_wait_ascend_and_name_a_page_a_part_and_an_area_or_are_damaged() -> Tested {
    let sound = [[1, 1, 0, 0, 9, 9], [1, 2, 0, 0, 128, 128], [2, 1, 5, 5, 6, 6]];
    let whole = document_of(&noted(&[[1, 3, 0]], &sound))?.ok_or("a row")?;
    assert_eq!(whole.figures.iter().map(|view| [view.page, view.part]).collect::<Vec<_>>(), [[1, 1], [1, 2], [2, 1]]);
    let forged = [
        &[[0, 1, 0, 0, 9, 9]][..],
        &[[1, 0, 0, 0, 9, 9]],
        &[[1, 1, 9, 0, 9, 9]],
        &[[1, 1, 0, 0, 9, 129]],
        &[[1, 2, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[2, 1, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[1, 1, 0, 0, 9, 9], [1, 1, 0, 0, 9, 9]],
        &[[u64::from(u32::MAX) + 1, 1, 0, 0, 9, 9]],
    ];
    for figures in forged {
        assert_eq!(document_of(&noted(&[], figures)), Err(broken()), "{figures:?}");
    }
    Ok(())
}

#[test]
fn spans_of_waiting_pages_ascend_name_a_page_and_a_known_cause_or_are_damaged() -> Tested {
    let whole = document_of(&waiting(&[[1, 3, 0], [4, 4, 1]]))?.ok_or("a row")?;
    assert_eq!(whole.waiting.iter().map(|span| [span.first, span.last]).collect::<Vec<[u32; 2]>>(), [[1, 3], [4, 4]]);
    let forged = [
        &[[0, 3, 0]][..],
        &[[3, 2, 0]],
        &[[1, 3, 0], [3, 4, 0]],
        &[[5, 6, 0], [1, 2, 0]],
        &[[1, 1, 9]],
        &[[1, u64::from(u32::MAX) + 1, 0]],
    ];
    for spans in forged {
        assert_eq!(document_of(&waiting(spans)), Err(broken()), "{spans:?}");
    }
    Ok(())
}
