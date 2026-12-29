use sift_core::text::headed;
use sift_index::snapshot::Opened;
use sift_index::texts::passages;

use crate::rig::{Rig, Tested, lex_path, segment};

#[test]
fn passages_of_several_contents_are_each_read_under_the_headings_of_their_own_content() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(
        &collection,
        &["# Alpha\nfirst\n\n## Inner\nsecond\n", "# Beta\nthird\n\n## Deep\nfourth\n", "# Gamma\nfifth\n"],
    )?;
    let (rows, words) = rig.opened(&lex_path(made.id).to_string_lossy())?;
    let opened = Opened { id: made.id, texts: rig.texts(made.id)?, rows, words };
    let io = rig.io();
    let spans = opened.rows.spans(io, 0..opened.rows.count())?;
    assert_eq!(spans.iter().map(|span| span.content).collect::<Vec<_>>(), [0, 0, 1, 1, 2]);
    let mut expected = Vec::new();
    for span in &spans {
        let under = opened.texts.under(io, span.content, span.first_line)?;
        expected.push(headed(&under, &passages(&opened.texts, io, &[*span])?.concat()));
    }
    assert_eq!(opened.passages(io, &spans)?, expected);
    let again = opened.passages(io, &spans.iter().rev().copied().collect::<Vec<_>>())?;
    assert_eq!(again, expected.iter().rev().cloned().collect::<Vec<_>>());
    Ok(())
}
