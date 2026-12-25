use sift_convert::ConverterKind;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, prose};
use crate::office::{Tested, convert, joined};

const MOST_GROUPS: usize = 256;
const MOST_BLOCKS: usize = 1 << 18;
const NOT_RICH: &str = "is not rich text that can be read";

pub(crate) fn rich(body: &str) -> Tested<Vec<Piece>> {
    convert("note.rtf", format!("{{\\rtf1{body}}}").into_bytes())
}

pub(crate) fn refused(bytes: Vec<u8>) -> Tested<String> {
    Ok(convert("note.rtf", bytes).err().ok_or("a refusal")?.to_string())
}

fn nested(groups: usize) -> Vec<u8> {
    let inner = groups.saturating_sub(1);
    format!("{{\\rtf1 {}deep{}}}", "{".repeat(inner), "}".repeat(inner)).into_bytes()
}

#[test]
fn a_name_ending_in_rtf_in_any_case_is_read_as_rich_text() {
    let kinds = ["note.rtf", "NOTE.RTF", "note.rtf.bak"].map(sift_convert::kind);
    let rich = Some(ConverterKind { name: "rich-text".to_owned(), version: 13, nests: false });
    assert_eq!(kinds, [rich.clone(), rich, None]);
}

#[test]
fn a_file_that_does_not_begin_as_rich_text_is_refused() -> Tested<()> {
    for bytes in [b"".to_vec(), b"Harbour".to_vec(), b"{\\rt".to_vec(), b"x{\\rtf1 a}".to_vec()] {
        assert_eq!(refused(bytes)?, NOT_RICH);
    }
    Ok(())
}

#[test]
fn rich_text_without_text_gives_no_blocks() -> Tested<()> {
    assert_eq!(rich("")?, Vec::<Piece>::new());
    assert_eq!(rich(r"\ansi\par\par   \par")?, Vec::<Piece>::new());
    Ok(())
}

#[test]
fn a_paragraph_ends_at_par_at_sect_at_an_escaped_line_end_and_at_the_end() -> Tested<()> {
    let read = rich("\\ansi One\\par Two\\\nThree\\\rFour\\sect Five")?;
    assert_eq!(read, vec![prose("One"), prose("Two"), prose("Three"), prose("Four"), prose("Five")]);
    Ok(())
}

#[test]
fn line_ends_and_null_bytes_in_the_source_are_ignored() -> Tested<()> {
    assert_eq!(rich(" Har\r\nbour\n lan\0terns\\par")?, vec![prose("Harbour lanterns")]);
    assert_eq!(rich(" One\\par-x\\par")?, ["One", "-x"].map(prose));
    Ok(())
}

#[test]
fn a_line_and_a_tab_stay_inside_a_block() -> Tested<()> {
    assert_eq!(rich(r" one\line two\tab three\par")?, vec![prose("one\ntwo\tthree")]);
    Ok(())
}

#[test]
fn a_page_and_a_column_break_are_line_breaks_inside_the_paragraph() -> Tested<()> {
    assert_eq!(rich(r" one\page two\par")?, vec![prose("one\ntwo")]);
    assert_eq!(rich(r" one\column two\par")?, vec![prose("one\ntwo")]);
    Ok(())
}

#[test]
fn an_outline_level_makes_a_heading_down_to_the_sixth() -> Tested<()> {
    let read = rich(concat!(
        r"\pard\outlinelevel0 A\par\pard\outlinelevel1 B\par\pard\outlinelevel5 C\par",
        r"\pard\outlinelevel8 D\par\pard\outlinelevel9 E\par\pard\outlinelevel-1 F\par\pard\outlinelevel G\par",
    ))?;
    let expected = vec![
        block(Kind::Heading(1), "A"),
        block(Kind::Heading(2), "B"),
        block(Kind::Heading(6), "C"),
        block(Kind::Heading(6), "D"),
        prose("E"),
        prose("F"),
        prose("G"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn a_heading_lasts_until_the_paragraph_is_reset() -> Tested<()> {
    let read = rich(r"\outlinelevel0 A\par B\par\pard C\par")?;
    assert_eq!(read, vec![block(Kind::Heading(1), "A"), block(Kind::Heading(1), "B"), prose("C")]);
    Ok(())
}

#[test]
fn a_style_named_heading_makes_its_paragraphs_headings_of_that_level() -> Tested<()> {
    let read = rich(concat!(
        r"{\stylesheet{\s1 heading 1;}{\s2\b Heading 2;}{\s3 heading 0;}{\s4 heading 9;}",
        r"{\s5 heading x;}{\s6 heading 10;}{\s7 Quote;}{\s8{\*\keycode k}heading 3;}}",
        r"\pard\s1 A\par\pard\s2 B\par\pard\s3 C\par\pard\s4 D\par\pard\s5 E\par",
        r"\pard\s6 F\par\pard\s7 G\par\pard\s8 H\par\pard\s99 I\par\pard\s J\par",
    ))?;
    let expected = vec![
        block(Kind::Heading(1), "A"),
        block(Kind::Heading(2), "B"),
        block(Kind::Heading(1), "C"),
        block(Kind::Heading(6), "D"),
        prose("E"),
        prose("F"),
        prose("G"),
        block(Kind::Heading(3), "H"),
        prose("I"),
        prose("J"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn a_heading_style_is_known_after_a_style_without_a_number() -> Tested<()> {
    let read = rich(r"{\stylesheet{\ql\snext0 Normal;}{\s1\snext0 heading 1;}}\pard\s1 Harbour\par")?;
    assert_eq!(read, vec![block(Kind::Heading(1), "Harbour")]);
    Ok(())
}

#[test]
fn a_paragraph_of_a_list_is_an_item_with_its_number_and_without_a_bullet() -> Tested<()> {
    let read = rich(concat!(
        r"{\listtext 1.\tab}\ls1 First\par{\pntext\'b7\tab}\ls1 Second\par",
        r"\pard After\par\ls1\outlinelevel0 Titled\par",
    ))?;
    let expected = vec![
        block(Kind::Item, "1. First"),
        block(Kind::Item, "Second"),
        prose("After"),
        block(Kind::Heading(1), "Titled"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn hidden_and_deleted_text_is_left_out() -> Tested<()> {
    let read = rich(concat!(
        r" A{\v  hidden}B\par C\v  hidden\v0 D\par E\deleted  gone\deleted0 F\par",
        r" G\v  hidden\plain H\par",
    ))?;
    assert_eq!(read, vec![prose("AB"), prose("CD"), prose("EF"), prose("GH")]);
    Ok(())
}

#[test]
fn destinations_that_are_not_text_are_left_out() -> Tested<()> {
    let read = rich(concat!(
        r"{\fonttbl{\f0{\*\falt Other}Fictional Sans;}}{\colortbl;\red0;}{\info{\title Secret}}{\pict 0102}",
        r"{\header H}{\headerl H}{\headerr H}{\headerf H}{\footer F}{\footerl F}{\footerr F}{\footerf F}",
        r"{\objdata 01}{\objclass X}{\objname X}{\tc X}{\xe X}{\rxe X}{\txe X}{\nonshppict X}{\shprslt X}",
        r"{\sp{\sn X}}{\*\generator Fictional;}{\*\unknown X{\b Y}}{\header{\footnote Z}}{\unknown Shown}\par",
    ))?;
    assert_eq!(read, vec![prose("Shown")]);
    Ok(())
}

#[test]
fn a_field_shows_its_result_and_not_its_instruction() -> Tested<()> {
    let read = rich(r#" See {\field{\*\fldinst HYPERLINK "http://example.org/"}{\fldrslt the site}} now.\par"#)?;
    assert_eq!(read, vec![prose("See the site now.")]);
    Ok(())
}

#[test]
fn hidden_and_deleted_text_of_a_footnote_and_of_a_text_box_is_left_out() -> Tested<()> {
    let note = rich(r" One{\footnote kept {\deleted removed}{\v secret}too} end.\par")?;
    assert_eq!(note, vec![prose("One end."), prose("kept too")]);
    let boxed = rich(r" One{\shp{\*\shpinst{\shptxt Boxed {\v secret}{\deleted removed}words\par}}} end.\par")?;
    assert_eq!(boxed, rich(r" One{\shp{\*\shpinst{\shptxt Boxed words\par}}} end.\par")?);
    assert_eq!(rich(r" One{\v{\footnote secret}} end.\par")?, vec![prose("One end.")]);
    assert_eq!(rich(r" One{\v{\footnote\plain shown}} end.\par")?, vec![prose("One end."), prose("shown")]);
    Ok(())
}

#[test]
fn a_footnote_is_a_paragraph_of_its_own_after_the_one_it_stands_in() -> Tested<()> {
    let read = rich(concat!(
        r" One{\super\chftn{\footnote\pard\plain\chftn  First{\i  note}.\par More{\header X}.}} end.\par",
        r" Two\par",
    ))?;
    assert_eq!(read, vec![prose("One end."), prose("First note.\nMore."), prose("Two")]);
    Ok(())
}

#[test]
fn a_text_box_is_a_paragraph_of_its_own_after_the_one_it_stands_in() -> Tested<()> {
    let read = rich(concat!(
        r" Before{\shp{\*\shpinst{\sp{\sn fillColor}{\sv 255}}{\shptxt Boxed words\par}}",
        r"{\shprslt Again\par}} after.\par",
    ))?;
    assert_eq!(read, vec![prose("Before after."), prose("Boxed words")]);
    Ok(())
}

#[test]
fn raw_bytes_announced_by_bin_are_skipped() -> Tested<()> {
    assert_eq!(rich(r" A{\pict\bin3 }}{}B\par")?, vec![prose("AB")]);
    assert_eq!(rich(r" A\bin B\bin-3 Cde\par")?, vec![prose("ABCde")]);
    assert_eq!(convert("note.rtf", br"{\rtf1 A\bin999999 BC}".to_vec())?, vec![prose("A")]);
    Ok(())
}

#[test]
fn groups_nested_up_to_the_limit_are_read() -> Tested<()> {
    assert_eq!(convert("note.rtf", nested(MOST_GROUPS))?, vec![prose("deep")]);
    Ok(())
}

#[test]
fn groups_nested_deeper_than_the_limit_are_refused() -> Tested<()> {
    let said = refused(nested(MOST_GROUPS.saturating_add(1)))?;
    assert_eq!(said, "is not rich text that can be read: it nests deeper than 256 groups");
    Ok(())
}

#[test]
fn a_file_with_more_paragraphs_than_the_converter_returns_is_refused() -> Tested<()> {
    let body = joined(0..=MOST_BLOCKS, |_| r"a\par ".to_owned());
    let said = refused(format!("{{\\rtf1 {body}}}").into_bytes())?;
    assert_eq!(said, "the file holds more blocks than the converter returns");
    Ok(())
}

#[test]
fn a_paragraph_of_rich_text_longer_than_a_block_is_cut_at_the_ends_of_its_lines() -> Tested<()> {
    let line = "tide ".repeat(20);
    let read = rich(&format!("{}\\par after", format!("{line}\\line ").repeat(12_000)))?;
    let (last, cut) = read.split_last().ok_or("blocks")?;
    assert_eq!((last, cut.len()), (&prose("after"), 3));
    assert_eq!(cut.iter().map(|piece| piece.text.lines().count()).sum::<usize>(), 12_000);
    Ok(())
}

const SIGN_FONTS: &str = "{\\fonttbl{\\f0 Calibri;}{\\f3\\fnil\\fcharset2{\\*\\panose 05}Symbol;}\
                          {\\f4\\fcharset2 Wingdings{\\*\\falt Symbol};}{\\f5\\fcharset2 Harbour;}{\\f6 Webdings;}}\\f0 ";

#[test]
fn letters_in_a_font_of_signs_are_read_as_the_signs_they_show() -> Tested<()> {
    let cases = [
        (r"Dose {\f3\'b3} 5 {\f3 m}g\par", "Dose ≥ 5 μg"),
        (r"Dose {\f3\u-3917\'b3} 5 mg\par", "Dose ≥ 5 mg"),
        (r"{\f4\'fc} done {\f4 Z}\par", "✓ done \u{fffd}"),
        (r"{\f5 ok} {\f6 x} {\f0\'b3}\par", "ok \u{fffd} ³"),
        (r"{\f0\u-3917\'b3}\par", "\u{f0b3}"),
        (r"Yes{\f4  }no\par", "Yes no"),
        (r"Fare {\f3\'a0}5\par", "Fare €5"),
    ];
    for (body, shown) in cases {
        assert_eq!(rich(&format!("{SIGN_FONTS}{body}"))?, [prose(shown)], "{body}");
    }
    Ok(())
}

#[test]
fn a_field_that_inserts_a_sign_shows_it_once() -> Tested<()> {
    let field = |instruction: &str, result: &str| {
        format!("{SIGN_FONTS}Dose {{\\field{{\\*\\fldinst {instruction}}}{{\\fldrslt{result}}}}} 5\\par")
    };
    let cases = [
        (field(r#"{SYMBOL 179 \\f "Symbol" \\s 11}"#, r"\f3\fs22"), "Dose ≥ 5"),
        (field(r#" symbol 0xB3 \\f "Symbol""#, r"{\f3\fs22}"), "Dose ≥ 5"),
        (field(r#"SYMBOL 179 \\f "Symbol""#, r" {\f3\'b3}"), "Dose ≥ 5"),
        (field(r"SYMBOL 65", ""), "Dose A 5"),
        (field(r"SYMBOL 183 \\f Symbol \\s 10", ""), "Dose • 5"),
        (
            format!(r#"{SIGN_FONTS}a {{\f4{{\field{{\*\fldinst SYMBOL 179 \\f "Symbol"}}{{\fldrslt}}}}}} b\par"#),
            "a ≥ b",
        ),
        (field(r#"SYMBOL 40 \\f "Wingdings 2" \\s 9"#, ""), "Dose \u{fffd} 5"),
        (field(&format!(r#"SYMBOL 179 \\f "Symbol" {{{}}}{{x}}"#, "a".repeat(2000)), ""), "Dose ≥ 5"),
        (field("PAGE 7", ""), "Dose  5"),
        (field("SYMBOL", ""), "Dose  5"),
        (format!(r#"{SIGN_FONTS}a{{\v{{\field{{\*\fldinst SYMBOL 179 \\f "Symbol"}}{{\fldrslt}}}}}}b\par"#), "ab"),
    ];
    for (body, shown) in cases {
        assert_eq!(rich(&body)?, [prose(shown)], "{body}");
    }
    Ok(())
}

#[test]
fn a_smiley_in_a_web_page_kept_as_rich_text_leaves_the_markup_around_it_whole() -> Tested<()> {
    let body = concat!(
        r"\ansi\fromhtml1{\fonttbl{\f0 Calibri;}{\f3\fcharset2 Wingdings;}}\f0 {\*\htmltag64 <p>}Fine ",
        r"{\*\htmltag148 <span style='font-family:Wingdings'>}\htmlrtf {\f3 \htmlrtf0 J",
        r"{\*\htmltag148 <i style='display:none'>}secret{\*\htmltag156 </i></span>}\htmlrtf }\htmlrtf0  next",
        r"{\*\htmltag72 </p>}",
    );
    assert_eq!(rich(body)?, [prose("Fine ☺ next")]);
    Ok(())
}

#[test]
fn signs_in_a_footnote_are_read_and_a_field_of_a_kept_web_page_adds_none() -> Tested<()> {
    let sign = r#"{\field{\*\fldinst SYMBOL 179 \\f "Symbol"}{\fldrslt}}"#;
    let noted = format!(r"{SIGN_FONTS}Dose{{\footnote at {{\f3\'a3}} 5 {sign}}}\par");
    assert_eq!(rich(&noted)?, [prose("Dose"), prose("at ≤ 5 ≥")]);
    let kept = concat!(
        r"\ansi\fromhtml1{\fonttbl{\f0 Calibri;}}\f0 {\*\htmltag64 <p>}Dose ",
        r#"{\field{\*\fldinst SYMBOL 179 \\f "Symbol"}{\fldrslt here}}{\*\htmltag72 </p>}"#,
    );
    assert_eq!(rich(kept)?, [prose("Dose here")]);
    Ok(())
}

#[test]
fn the_usual_font_may_be_one_of_signs_and_a_font_named_anew_is_what_it_is_named_last() -> Tested<()> {
    assert_eq!(rich(r"\deff3{\fonttbl{\f0 Calibri;}{\f3 Symbol;}}m {\f0 m}\par")?, [prose("μ m")]);
    assert_eq!(rich(r"{\fonttbl{\f3 Symbol;}{\f3 Calibri;}}{\f3 m}\par")?, [prose("m")]);
    assert_eq!(rich(r"{\fonttbl{\f3}}Symbol;{\f3 m}\par")?, [prose("Symbol;m")]);
    Ok(())
}

#[test]
fn a_font_table_of_very_many_fonts_of_signs_keeps_the_first_4096() -> Tested<()> {
    let fonts = joined(1..=5000, |font| format!(r"\f{font} Symbol;"));
    let read = rich(&format!(r"{{\fonttbl{fonts}}}{{\f4096 m}}{{\f4097 m}}\par"))?;
    assert_eq!(read, [prose("μm")]);
    Ok(())
}
