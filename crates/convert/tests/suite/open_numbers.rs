use sift_core::text::Kind;

use crate::html_text::{block, prose};
use crate::office::{Files, Tested, convert, joined};
use crate::open_kit::{boxed, content, grid, line, slideshow, text_document, veil, words};

struct Level<'a> {
    form: &'a str,
    rest: &'a str,
}

const fn level<'a>(form: &'a str, rest: &'a str) -> Level<'a> {
    Level { form, rest }
}

fn levels(element: &str, levels: &[Level<'_>]) -> String {
    joined((1..).zip(levels), |(number, Level { form, rest })| {
        format!("<text:{element} text:level=\"{number}\" style:num-format=\"{form}\" {rest}/>")
    })
}

fn scheme(name: &str, inner: &str) -> String {
    format!("<text:list-style style:name=\"{name}\">{inner}</text:list-style>")
}

fn counted() -> String {
    let inner = [
        level("1", "style:num-suffix=\".\""),
        level("1", "style:num-suffix=\".\" text:display-levels=\"2\""),
        level("a", "style:num-prefix=\"(\" style:num-suffix=\")\""),
    ];
    scheme("L1", &levels("list-level-style-number", &inner))
}

fn list(rest: &str, entries: &str) -> String {
    format!("<text:list {rest}>{entries}</text:list>")
}

fn entry(inner: &str) -> String {
    format!("<text:list-item>{inner}</text:list-item>")
}

fn simple(rest: &str, count: usize) -> String {
    list(rest, &entry(&words("x")).repeat(count))
}

fn labels(automatic: &str, inner: &str) -> Tested<Vec<String>> {
    let told = text_document(automatic, inner)?;
    Ok(told.iter().map(|piece| piece.text.strip_suffix('x').unwrap_or(&piece.text).trim_end().to_owned()).collect())
}

fn outlined(inner: &str) -> Tested<Vec<u8>> {
    let outline = levels(
        "outline-level-style",
        &[
            level("1", ""),
            level("1", "text:display-levels=\"2\""),
            level("", "text:display-levels=\"3\""),
            level("1", "text:display-levels=\"4\""),
        ],
    );
    let styles = content("", "").replace("document-content", "document-styles").replace(
        "<office:automatic-styles>",
        &format!(
            "<office:styles><text:outline-style style:name=\"Outline\">{outline}</text:outline-style></office:styles>\
             <office:automatic-styles>"
        ),
    );
    let text = content(&counted(), &format!("<office:text>{inner}</office:text>"));
    Files::new().with("content.xml", &text).with("styles.xml", &styles).zipped()
}

fn heading(level: u32, rest: &str) -> String {
    format!("<text:h text:outline-level=\"{level}\" {rest}>x</text:h>")
}

#[test]
fn the_entries_of_an_open_list_carry_the_numbers_of_its_style() -> Tested<()> {
    let deeper = list("", &[entry(&words("the jib")), entry(&words("the main"))].concat());
    let deepest = list("", &entry(&list("", &entry(&words("dry")))));
    let entries = [
        entry(&words("Cast off")),
        entry(&[words("Haul in"), words("at once"), deeper].concat()),
        entry(&[words("Fold"), deepest].concat()),
    ];
    let expected = [
        block(Kind::Item, "1. Cast off"),
        block(Kind::Item, "2. Haul in"),
        block(Kind::Item, "at once"),
        block(Kind::Item, "2.1. the jib"),
        block(Kind::Item, "2.2. the main"),
        block(Kind::Item, "3. Fold"),
        block(Kind::Item, "(a) dry"),
    ];
    assert_eq!(text_document(&counted(), &list("text:style-name=\"L1\"", &entries.concat()))?, expected);
    Ok(())
}

#[test]
fn numbered_open_headings_carry_the_numbers_of_the_outline() -> Tested<()> {
    let body = [
        heading(1, ""),
        heading(2, ""),
        heading(2, ""),
        heading(3, ""),
        heading(4, ""),
        heading(1, "text:is-list-header=\"true\""),
        heading(1, ""),
        heading(2, "text:restart-numbering=\"true\" text:start-value=\"4\""),
        heading(2, "text:start-value=\"9\""),
        heading(1, "text:restart-numbering=\"true\""),
        heading(12, ""),
        list("text:style-name=\"L1\"", &entry(&heading(2, ""))),
        list("text:style-name=\"Outline\"", &entry(&heading(2, ""))),
    ];
    let read = convert("plan.odt", outlined(&body.concat())?)?;
    let said: Vec<_> = read.iter().map(|piece| (piece.kind, piece.text.as_str())).collect();
    let expected = [
        (Kind::Heading(1), "1 x"),
        (Kind::Heading(2), "1.1 x"),
        (Kind::Heading(2), "1.2 x"),
        (Kind::Heading(3), "x"),
        (Kind::Heading(4), "1.2.1 x"),
        (Kind::Heading(1), "x"),
        (Kind::Heading(1), "2 x"),
        (Kind::Heading(2), "2.4 x"),
        (Kind::Heading(2), "2.5 x"),
        (Kind::Heading(1), "1 x"),
        (Kind::Heading(6), "x"),
        (Kind::Heading(2), "1. x"),
        (Kind::Heading(2), "1.1 x"),
    ];
    assert_eq!(said, expected);
    Ok(())
}

#[test]
fn each_open_form_of_a_number_is_written_as_it_is_shown() -> Tested<()> {
    let cases = [
        ("1", "", "28"),
        ("a", "", "ab"),
        ("A", "", "AB"),
        ("a", "style:num-letter-sync=\"true\"", "bb"),
        ("A", "style:num-letter-sync=\"true\"", "BB"),
        ("i", "style:num-suffix=\")\"", "xxviii)"),
        ("I", "style:num-prefix=\"Part \"", "Part XXVIII"),
        ("1", "text:display-levels=\"0\"", "28"),
        ("", "", ""),
        ("", "style:num-prefix=\"§\"", "§"),
        ("一", "", "28"),
        ("1", "style:num-prefix=\"100%\"", "100%28"),
    ];
    let (within, beyond) = (["a".repeat(126), "a".repeat(129)], "style:num-prefix");
    let long = within.map(|affix| format!("{beyond}=\"{affix}\""));
    let [kept, dropped] = &long;
    let longest = format!("{}28", "a".repeat(126));
    let cases = cases.into_iter().chain([("1", kept.as_str(), longest.as_str()), ("1", dropped.as_str(), "28")]);
    for (form, rest, shown) in cases {
        let rest = format!("text:start-value=\"28\" {rest}");
        let style = scheme("L1", &levels("list-level-style-number", &[level(form, &rest)]));
        assert_eq!(labels(&style, &simple("text:style-name=\"L1\"", 1))?, [shown], "{form} {rest}");
    }
    let bullet = "<text:list-level-style-bullet text:level=\"1\" text:bullet-char=\"o\" style:num-format=\"1\"/>";
    assert_eq!(labels(&scheme("L1", bullet), &simple("text:style-name=\"L1\"", 1))?, [""]);
    assert_eq!(labels(&counted(), &[simple("", 1), simple("text:style-name=\"L9\"", 1)].concat())?, ["", ""]);
    Ok(())
}

#[test]
fn an_open_list_begins_anew_unless_it_continues_another() -> Tested<()> {
    let of = |rest: &str| simple(&format!("text:style-name=\"L1\" {rest}"), 2);
    let body = [
        of("xml:id=\"first\""),
        of("text:continue-numbering=\"true\""),
        of("xml:id=\"other\" text:continue-numbering=\"false\""),
        of("text:continue-list=\"first\" xml:id=\"third\""),
        of("text:continue-list=\"third\""),
        of("text:continue-list=\"none\""),
    ];
    let expected = ["1.", "2.", "3.", "4.", "1.", "2.", "3.", "4.", "5.", "6.", "1.", "2."];
    assert_eq!(labels(&counted(), &body.concat())?, expected);
    Ok(())
}

#[test]
fn an_entry_may_name_its_number_and_a_header_has_none() -> Tested<()> {
    let named = |value: &str| format!("<text:list-item text:start-value=\"{value}\">{}</text:list-item>", words("x"));
    let header = format!("<text:list-header>{}</text:list-header>", words("x"));
    let hidden = "<text:list-item><text:p text:style-name=\"P1\">secret</text:p></text:list-item>";
    let veiled =
        "<text:list-item><text:p><text:hidden-paragraph text:is-hidden=\"true\"/>secret</text:p></text:list-item>";
    let entries = [
        header,
        named("7"),
        entry(&words(" ")),
        named("none"),
        named("4294967300"),
        hidden.to_owned(),
        veiled.to_owned(),
        named("42949672970"),
        named("4294967295"),
        entry(&words("x")),
    ];
    let styles = [counted(), veil("paragraph", "P1", "text-properties text:display=\"none\"")].concat();
    let expected = ["", "7.", "9.", "10.", "11.", "4294967295.", "4294967295."];
    assert_eq!(labels(&styles, &list("text:style-name=\"L1\"", &entries.concat()))?, expected);
    Ok(())
}

#[test]
fn only_the_first_words_of_an_entry_take_its_number() -> Tested<()> {
    let header = format!("<text:list-header>{}</text:list-header>", words("x"));
    let entries = [
        entry(&list("", &header)),
        entry(&[list("", &entry("")), words("x")].concat()),
        entry(&[words("x"), words("x")].concat()),
    ];
    assert_eq!(labels(&counted(), &list("text:style-name=\"L1\"", &entries.concat()))?, ["", "", "1.", ""]);
    Ok(())
}

#[test]
fn a_list_in_a_cell_counts_for_itself_and_the_list_around_it_goes_on() -> Tested<()> {
    let inner = simple("text:style-name=\"L1\"", 2);
    let table = grid("T", &line(&boxed("a").replace(&words("a"), &inner)));
    let outer =
        list("text:style-name=\"L1\"", &[entry(&[words("one"), table].concat()), entry(&words("two"))].concat());
    let expected =
        [block(Kind::Item, "1. one"), block(Kind::Table, "| 1. x 2. x |\n| --- |"), block(Kind::Item, "2. two")];
    assert_eq!(text_document(&counted(), &outer)?, expected);
    Ok(())
}

#[test]
fn a_number_that_the_file_tells_stands_apart_from_the_words_and_once() -> Tested<()> {
    let told = "<text:h text:outline-level=\"1\"><text:number>7.3</text:number>Termination</text:h>";
    let numbered = "<text:p><text:number>4.</text:number>Notice</text:p>";
    let blank = "<text:p><text:number/>Dues</text:p>";
    let body = [told.to_owned(), list("text:style-name=\"L1\"", &[entry(numbered), entry(blank)].concat())];
    let expected =
        [block(Kind::Heading(1), "7.3 Termination"), block(Kind::Item, "4. Notice"), block(Kind::Item, "2. Dues")];
    assert_eq!(text_document(&counted(), &body.concat())?, expected);
    Ok(())
}

#[test]
fn numbers_stand_in_open_slides_and_a_level_without_a_rule_has_none() -> Tested<()> {
    let page = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", simple("text:style-name=\"L1\"", 2));
    let told: Vec<_> = slideshow(&counted(), &page)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(told, ["1. x", "2. x"]);
    let deep = (0..30).fold(words("x"), |inner, _| list("text:style-name=\"L1\"", &entry(&inner)));
    assert_eq!(text_document(&counted(), &deep)?, [block(Kind::Item, "x")]);
    let odd = "<text:list-level-style-number text:level=\"0\" style:num-format=\"1\"/>\
               <text:list-level-style-number text:level=\"99\" style:num-format=\"1\"/>\
               <text:list-level-style-number text:level=\"1\" style:num-format=\"1\" text:display-levels=\"99\"/>";
    let body = [simple("text:style-name=\"L1\"", 1), words("end")].concat();
    assert_eq!(text_document(&scheme("L1", odd), &body)?, [block(Kind::Item, "1 x"), prose("end")]);
    Ok(())
}

#[test]
fn list_styles_beyond_the_most_that_are_kept_give_no_numbers() -> Tested<()> {
    let numbered = levels("list-level-style-number", &[level("1", "")]);
    let most = joined(1..1_u32 << 16, |id| format!("<text:list-style style:name=\"S{id}\"/>"));
    let styles = [most, scheme("Last", &numbered), scheme("Beyond", &numbered)].concat();
    let body = [simple("text:style-name=\"Last\"", 1), simple("text:style-name=\"Beyond\"", 1)].concat();
    assert_eq!(labels(&styles, &body)?, ["1", ""]);
    Ok(())
}
