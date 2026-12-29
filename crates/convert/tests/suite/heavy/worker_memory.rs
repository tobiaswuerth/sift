use sift_convert::ConvertFault;

use crate::office::Tested;
use crate::office::deck;
use crate::office::shown;
use crate::office::word;
use crate::open_kit::refused_by_the_worker;
use crate::worker_memory::ENDLESS;
use crate::worker_memory::OVERSIZE;
use crate::worker_memory::mebibytes;
use crate::worker_memory::merged;
use crate::worker_memory::said;
use crate::worker_memory::too_much;

const MOST_HELD: usize = 40;

#[test]
fn the_runs_of_one_paragraph_are_refused_before_all_of_them_are_held() -> Tested<()> {
    let run = format!("<w:r><w:t>{}</w:t></w:r>", mebibytes("a", 1));
    let paragraph = format!("<w:p>{}</w:p>", run.repeat(ENDLESS.saturating_mul(2)));
    assert_eq!(refused_by_the_worker("runs.docx", word(&paragraph)?)?, Some(too_much()));
    Ok(())
}

#[test]
fn the_runs_of_one_line_of_a_slide_are_refused_before_all_of_them_are_held() -> Tested<()> {
    let run = format!("<a:r><a:t>{}</a:t></a:r>", mebibytes("a", 1));
    let line = format!("<p:sp><p:txBody><a:p>{}</a:p></p:txBody></p:sp>", run.repeat(ENDLESS.saturating_mul(2)));
    assert_eq!(refused_by_the_worker("runs.pptx", deck(&[shown(&line)])?)?, Some(too_much()));
    Ok(())
}

#[test]
fn a_text_written_as_references_is_held_to_what_a_file_may_hold() -> Tested<()> {
    let parts = format!("{}&amp;", mebibytes("a", 1)).repeat(ENDLESS.saturating_mul(2));
    let node = said(&parts);
    assert_eq!(refused_by_the_worker("parts.docx", word(&node)?)?, Some(too_much()));
    Ok(())
}

#[test]
fn a_merged_table_whose_signs_outgrow_the_memory_of_the_worker_is_refused_while_it_is_written() -> Tested<()> {
    let signs = merged(&mebibytes("\"", MOST_HELD / 2))?;
    assert_eq!(refused_by_the_worker("signs.docx", signs)?, Some(ConvertFault::Refused(OVERSIZE.to_owned())));
    Ok(())
}
