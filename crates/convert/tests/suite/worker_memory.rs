use sift_convert::ConvertFault;

use crate::office::Tested;
use crate::office::convert;
use crate::office::word;
use crate::open_kit::refusal_of;
use crate::open_kit::refused_by_the_worker;

pub(crate) const TOO_MUCH: &str = "the file holds more text than the converter returns";
pub(crate) const ENDLESS: usize = 192;
pub(crate) const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";

pub(crate) fn mebibytes(letter: &str, count: usize) -> String {
    letter.repeat(count << 20)
}

pub(crate) fn too_much() -> ConvertFault {
    ConvertFault::Refused(TOO_MUCH.to_owned())
}

pub(crate) fn merged(text: &str) -> Tested<Vec<u8>> {
    let cell = format!("<w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr>{}</w:tc>", said(text));
    word(&format!("<w:tbl><w:tr>{cell}{cell}</w:tr></w:tbl>"))
}

pub(crate) fn said(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn one_text_between_two_tags_is_refused_before_all_of_it_is_held() -> Tested<()> {
    let node = said(&mebibytes("a", ENDLESS));
    assert_eq!(refused_by_the_worker("node.docx", word(&node)?)?, Some(too_much()));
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
