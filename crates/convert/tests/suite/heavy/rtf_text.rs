use crate::office::Tested;
use crate::office::joined;
use crate::rtf_text::refused;

const MOST_BLOCKS: usize = 1 << 18;

#[test]
fn a_file_with_more_paragraphs_than_the_converter_returns_is_refused() -> Tested<()> {
    let body = joined(0..=MOST_BLOCKS, |_| r"a\par ".to_owned());
    let said = refused(format!("{{\\rtf1 {body}}}").into_bytes())?;
    assert_eq!(said, "the file holds more blocks than the converter returns");
    Ok(())
}
