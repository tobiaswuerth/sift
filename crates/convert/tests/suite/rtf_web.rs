use sift_core::text::Kind;

use crate::html_text::{block, prose};
use crate::office::Tested;
use crate::rtf_text::rich;

#[test]
fn a_web_page_wrapped_in_rich_text_is_read_as_the_web_page() -> Tested<()> {
    let read = rich(concat!(
        r"\ansi\fromhtml1{\fonttbl{\f0 Fictional Sans;}}{\info{\title Hidden}}",
        r"{\*\htmltag64 <html><body>}{\*\htmltag64 <h1>}\htmlrtf {\b\htmlrtf0 Harbour\htmlrtf }\htmlrtf0",
        r"{\*\htmltag72 </h1>}{\*\htmltag64 <p>}\htmlrtf {\htmlrtf0 Tides caf\'e9\htmlrtf\par }\htmlrtf0",
        r"{\*\htmltag72 </p>}{\*\htmltag8 </body></html>}",
    ))?;
    assert_eq!(read, vec![block(Kind::Heading(1), "Harbour"), prose("Tides caf\u{e9}")]);
    Ok(())
}

#[test]
fn text_between_htmlrtf_and_its_end_is_left_out() -> Tested<()> {
    let read = rich(r"\fromhtml1{\*\htmltag64 <p>}A\htmlrtf rtf only\par\~\htmlrtf0 B\v  hidden\v0 C")?;
    assert_eq!(read, vec![prose("ABC")]);
    Ok(())
}

#[test]
fn hidden_text_of_a_wrapped_page_is_left_out_with_its_named_characters() -> Tested<()> {
    let read = rich(r"\fromhtml1{\*\htmltag64 <p>}A\v secret\~more\emdash\_\{end\}\par\v0 B{\*\htmltag72 </p>}")?;
    assert_eq!(read, vec![prose("AB")]);
    Ok(())
}

#[test]
fn a_paragraph_end_a_line_and_a_tab_keep_the_words_of_the_page_apart() -> Tested<()> {
    let read = rich(concat!(
        r"\fromhtml1{\*\htmltag64 <p>}one\par two\line three\tab four{\*\htmltag84 &nbsp;\par }five",
        r"{\*\htmltag72 </p>}",
    ))?;
    assert_eq!(read, vec![prose("one two three four five")]);
    Ok(())
}

#[test]
fn markup_in_rich_text_that_wraps_no_web_page_is_left_out() -> Tested<()> {
    assert_eq!(rich(r" A{\*\htmltag64 <p>\par\tab}B\par")?, vec![prose("AB")]);
    Ok(())
}
