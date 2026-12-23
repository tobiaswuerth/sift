use crate::html_text::prose;
use crate::office::{Tested, convert, joined};
use crate::rtf_text::{refused, rich};

const MOST_FONTS: usize = 1 << 12;
const FONTS: &str = concat!(
    r"{\fonttbl{\f0\fcharset0 Plain;}{\f1\fcharset238 Central;}{\f2\fcharset204 Cyrillic;}",
    r"{\f3\fcharset161 Greek;}{\f4\fcharset77 Mac;}{\f5\cpg866 Dos;}}",
);
const UNREAD_JOHAB: &str = "holds text in the code page 1361, which is not read";

fn assert_read(body: &str, expected: &str) -> Tested<()> {
    assert_eq!(rich(body)?, vec![prose(expected)], "{body}");
    Ok(())
}

#[test]
fn named_characters_are_written_as_the_characters_they_name() -> Tested<()> {
    let body = r" a\emdash b\endash c\bullet d\lquote e\rquote f\ldblquote g\rdblquote h";
    assert_eq!(rich(body)?, vec![prose("a\u{2014}b\u{2013}c\u{2022}d\u{2018}e\u{2019}f\u{201c}g\u{201d}h")]);
    assert_read(r" a\emspace b\enspace c\qmspace d", "a b c d")
}

#[test]
fn escaped_symbols_are_written_and_an_optional_hyphen_is_nothing() -> Tested<()> {
    assert_read(r" a\~b\_c\-d\\e\{f\}g\:h", "a\u{a0}b-cd\\e{f}gh")
}

#[test]
fn a_unicode_number_gives_its_character_and_skips_one_fallback() -> Tested<()> {
    assert_eq!(rich(r" Gr\u252?n \u-3913?x")?, vec![prose("Gr\u{fc}n \u{f0b7}x")]);
    assert_read(r" a\u ?b", "ab")
}

#[test]
fn two_unicode_numbers_of_a_surrogate_pair_give_one_character() -> Tested<()> {
    assert_eq!(rich(r" \u55357?\u56832? ok")?, vec![prose("\u{1f600} ok")]);
    assert_read(r" a\u55357?b", "a\u{fffd}b")
}

#[test]
fn a_fallback_may_be_a_byte_a_word_or_a_symbol() -> Tested<()> {
    assert_read(r" \u233\'65x", "\u{e9}x")?;
    assert_read(r" \u233\emdash x", "\u{e9}x")?;
    assert_read(r" \u233\~x", "\u{e9}x")
}

#[test]
fn the_number_of_fallback_characters_to_skip_is_the_one_last_set_in_the_group() -> Tested<()> {
    assert_read(r" \uc0\u233 x", "\u{e9}x")?;
    assert_read(r" \uc2\u233 ??x", "\u{e9}x")?;
    assert_read(r" \uc3\u233 ab\'63d", "\u{e9}d")?;
    assert_read(r" \uc5\u233 ab\'63\'64\'65f", "\u{e9}f")?;
    assert_read(r" \uc0\uc\u233 ?x", "\u{e9}x")?;
    assert_read(r" \uc-2\u233 x", "\u{e9}x")?;
    assert_read(r" {\uc0\u233 x}\u233 ?y", "\u{e9}x\u{e9}y")
}

#[test]
fn skipping_fallback_characters_ends_with_the_group() -> Tested<()> {
    assert_read(r" {\uc5\u233 ab}cd", "\u{e9}cd")?;
    assert_read(r" \uc5\u233 ab{cd}", "\u{e9}cd")
}

#[test]
fn a_unicode_number_in_hidden_text_is_left_out() -> Tested<()> {
    assert_read(r" a{\v\u233 ?}b", "ab")
}

#[test]
fn a_byte_is_read_in_the_western_code_page_when_none_is_named() -> Tested<()> {
    assert_read(r" caf\'e9 \'93hi\'94", "caf\u{e9} \u{201c}hi\u{201d}")
}

#[test]
fn the_ansi_code_page_is_the_default_one() -> Tested<()> {
    assert_read(r"\ansi\ansicpg1250 \'e8\'9a", "\u{10d}\u{161}")?;
    assert_read(r"\ansicpg-3 \'e9", "\u{e9}")?;
    assert_read(r"\ansicpg \'e9", "\u{e9}")
}

#[test]
fn each_font_is_read_in_the_code_page_of_its_table_entry() -> Tested<()> {
    let body = format!("{FONTS} \\'e9 \\f1\\'e8 \\f2\\'cf\\'f0 \\f3\\'e1 \\f4\\'8a \\f5\\'80 \\f0\\'e9 \\f\\'e9");
    assert_read(&body, "\u{e9} \u{10d} \u{41f}\u{440} \u{3b1} \u{e4} \u{410} \u{e9} \u{e9}")
}

#[test]
fn a_font_chosen_in_a_group_ends_with_the_group() -> Tested<()> {
    let body = format!("{FONTS} {{\\f2\\'c0}}\\'c0");
    assert_read(&body, "\u{410}\u{c0}")
}

#[test]
fn the_default_font_is_used_until_another_is_chosen_and_again_after_plain() -> Tested<()> {
    let body = format!("\\deff2{FONTS} \\'c0\\f0 \\'c0\\plain \\'c0");
    assert_read(&body, "\u{410}\u{c0}\u{410}")
}

#[test]
fn a_font_entry_that_names_no_known_page_leaves_the_default_one() -> Tested<()> {
    let body = r"\ansicpg1250{\fonttbl{\f1\fcharset999 A;}{\f2\fcharset B;}}\f1\'e8\f2\'e8";
    assert_read(body, "\u{10d}\u{10d}")?;
    assert_read(r"\cpg1251\fcharset204 \'e9", "\u{e9}")
}

#[test]
fn the_mac_and_dos_words_name_their_code_pages() -> Tested<()> {
    assert_read(r"\mac \'8a", "\u{e4}")?;
    assert_read(r"\pc \'9b", "\u{a2}")?;
    assert_read(r"\pca \'9b", "\u{f8}")
}

#[test]
fn utf_8_and_utf_16_code_pages_read_the_bytes_as_such() -> Tested<()> {
    assert_read(r"\ansicpg65001 Z\'c3\'bcrich", "Z\u{fc}rich")?;
    assert_read("\\ansicpg65001 Z\u{fc}rich", "Z\u{fc}rich")?;
    assert_read(r"\ansicpg1200 \'ac\'20", "\u{20ac}")
}

#[test]
fn ascii_text_in_a_code_page_that_is_not_read_is_read() -> Tested<()> {
    assert_read(r"\deff0{\fonttbl{\f0\fcharset128 Mincho;}}\f0 plain words", "plain words")
}

#[test]
fn other_text_in_a_code_page_that_is_not_read_refuses_the_file_naming_the_page() -> Tested<()> {
    let endings = ["}", r"\par}", "{a}}", r"\~}", r"\u233 ?}", ""];
    for ending in endings {
        let body = format!(r"{{\rtf1\ansicpg1361 \'d0\'65{ending}");
        assert_eq!(refused(body.into_bytes())?, UNREAD_JOHAB, "{ending}");
    }
    let font = br"{\rtf1{\fonttbl{\f0\fcharset130 Johab;}}\f0\'d0\'65}".to_vec();
    assert_eq!(refused(font)?, UNREAD_JOHAB);
    Ok(())
}

#[test]
fn fonts_beyond_the_most_the_reader_keeps_use_the_default_page() -> Tested<()> {
    let table = joined(0..=MOST_FONTS, |number| format!("{{\\f{number}\\fcharset204 X;}}"));
    let body = format!("{{\\rtf1{{\\fonttbl{table}{{\\f0\\fcharset238 Y;}}}}\\f4096\\'c0 \\f4095\\'c0 \\f0\\'c0}}");
    assert_eq!(convert("note.rtf", body.into_bytes())?, vec![prose("\u{c0} \u{410} \u{154}")]);
    Ok(())
}
