use sift_convert::ConvertFault;

use crate::office::{Tested, convert, deck, shown, word};
use crate::open_kit::{refusal_of, refused_by_the_worker};

const TOO_MUCH: &str = "the file holds more text than the converter returns";
const ENDLESS: usize = 192;
const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";
const MOST_HELD: usize = 40;

fn mebibytes(letter: &str, count: usize) -> String {
    letter.repeat(count << 20)
}

fn too_much() -> ConvertFault {
    ConvertFault::Refused(TOO_MUCH.to_owned())
}

fn merged(text: &str) -> Tested<Vec<u8>> {
    let cell = format!("<w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>{}</w:tc>", said(text));
    word(&format!("<w:tbl><w:tr>{cell}{cell}</w:tr></w:tbl>"))
}

fn said(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn one_text_between_two_tags_is_refused_before_all_of_it_is_held() -> Tested<()> {
    let node = said(&mebibytes("a", ENDLESS));
    assert_eq!(refused_by_the_worker("node.docx", word(&node)?)?, Some(too_much()));
    Ok(())
}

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

#[test]
fn a_merged_table_is_read_up_to_the_bytes_of_one_block() -> Tested<()> {
    let around = "<table>\n<tr><td colspan=\"2\"></td><td colspan=\"2\"></td></tr>\n</table>".len();
    let room = (1_usize << 20).saturating_sub(around) / 2;
    let read = convert("letters.docx", merged(&"w".repeat(room))?)?;
    assert_eq!(read.iter().map(|piece| piece.text.len()).collect::<Vec<usize>>(), [1 << 20]);
    assert_eq!(refusal_of("letters.docx", merged(&"w".repeat(room.saturating_add(1)))?)?, OVERSIZE);
    Ok(())
}
