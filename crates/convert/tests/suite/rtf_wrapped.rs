use crate::html_text::prose;
use crate::office::Tested;
use crate::rtf_text::rich;

#[test]
fn a_note_that_a_wrapped_page_leaves_out_refuses_nothing() -> Tested<()> {
    assert_eq!(rich(r"\ansicpg1361\fromhtml1 Plain{\footnote \'d0\'65}")?, [prose("Plain")]);
    Ok(())
}

#[test]
fn a_second_fromhtml_word_throws_no_text_of_the_page_away() -> Tested<()> {
    assert_eq!(rich(r"\fromhtml1 <p>Long text</p>\fromhtml1 ")?, [prose("Long text")]);
    Ok(())
}

#[test]
fn a_note_before_the_fromhtml_word_is_kept() -> Tested<()> {
    let read = rich(r"{\footnote Kept}\fromhtml1 x")?;
    let texts: Vec<&str> = read.iter().map(|piece| piece.text.as_str()).collect();
    assert!(texts.concat().contains("Kept"), "{texts:?}");
    Ok(())
}

#[test]
fn a_fromhtml_word_inside_a_skipped_group_does_not_turn_the_text_into_a_web_page() -> Tested<()> {
    assert_eq!(rich(r"{\*\x\fromhtml1}One\par Two\par")?, [prose("One"), prose("Two")]);
    Ok(())
}

#[test]
fn plain_english_under_the_code_page_zero_is_read() -> Tested<()> {
    assert_eq!(rich(r"\ansicpg0 Hello")?, [prose("Hello")]);
    Ok(())
}

#[test]
fn a_second_fromhtml_word_before_any_text_changes_nothing() -> Tested<()> {
    assert_eq!(rich(r"\fromhtml1\fromhtml1 <p>Long text</p>")?, [prose("Long text")]);
    Ok(())
}

#[test]
fn an_empty_note_before_the_fromhtml_word_leaves_the_text_a_web_page() -> Tested<()> {
    assert_eq!(rich(r"{\footnote  }\fromhtml1 <p>Long text</p>")?, [prose("Long text")]);
    Ok(())
}

#[test]
fn a_font_of_the_code_page_zero_keeps_the_page_of_its_character_set() -> Tested<()> {
    assert_eq!(rich(r"{\fonttbl{\f0\fcharset204\cpg0 Sans;}}\f0 \'cf\'f0\'e8")?, [prose("При")]);
    Ok(())
}
