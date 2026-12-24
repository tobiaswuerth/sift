use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

fn alt(attributes: &str) -> Tested<Vec<Piece>> {
    page(&format!("<p>[<img {attributes}>]</p>"))
}

fn assert_unchanged(texts: &[&str]) -> Tested<()> {
    let html: String = texts.iter().flat_map(|text| ["<p>", text, "</p>"]).collect();
    let expected: Vec<_> = texts.iter().map(|text| prose(text)).collect();
    assert_eq!(page(&html)?, expected);
    Ok(())
}

#[test]
fn a_title_alone_is_a_heading_of_level_one() -> Tested<()> {
    let html = "<html><head><title>Harbour guide</title></head><body></body></html>";
    assert_eq!(page(html)?, [block(Kind::Heading(1), "Harbour guide")]);
    Ok(())
}

#[test]
fn a_first_heading_equal_to_the_title_is_left_out_once_and_in_any_case() -> Tested<()> {
    let same = "<title>Harbour guide</title><h1>Harbour guide</h1><p>Welcome</p>";
    assert_eq!(page(same)?, [block(Kind::Heading(1), "Harbour guide"), prose("Welcome")]);
    let cased = "<title> Harbour  Guide </title><h1>  harbour guide </h1>";
    assert_eq!(page(cased)?, [block(Kind::Heading(1), "Harbour Guide")]);
    Ok(())
}

#[test]
fn a_heading_that_differs_from_the_title_stays_beside_it() -> Tested<()> {
    let html = "<title>Harbour guide</title><h1>Ferry timetable</h1><h2>Harbour guide</h2>";
    let expected = [
        block(Kind::Heading(1), "Harbour guide"),
        block(Kind::Heading(1), "Ferry timetable"),
        block(Kind::Heading(2), "Harbour guide"),
    ];
    assert_eq!(page(html)?, expected);
    Ok(())
}

#[test]
fn an_empty_title_leaves_every_heading_in_and_a_title_has_its_entities_decoded() -> Tested<()> {
    assert_eq!(page("<title></title><h1>Quay</h1>")?, [block(Kind::Heading(1), "Quay")]);
    assert_eq!(page("<title>Ferries &amp; lanterns</title>")?, [block(Kind::Heading(1), "Ferries & lanterns")]);
    Ok(())
}

#[test]
fn named_and_numbered_entities_are_decoded() -> Tested<()> {
    let html = "<p>&amp; &uuml; &euro; &AElig; &nbsp;x &quot;&apos;&lt;&gt;</p><p>&#65;&#x42;&#X43; &#xe4; &#228;</p>";
    assert_eq!(page(html)?, [prose("& \u{fc} \u{20ac} \u{c6} x \"'<>"), prose("ABC \u{e4} \u{e4}")]);
    Ok(())
}

#[test]
fn an_entity_is_decoded_once_and_not_again() -> Tested<()> {
    assert_eq!(page("<p>&amp;amp; &amp;lt;</p>")?, [prose("&amp; &lt;")]);
    Ok(())
}

#[test]
fn an_entity_that_cannot_be_read_stays_as_written() -> Tested<()> {
    assert_unchanged(&[
        "&bogus;",
        "&amp no semicolon",
        "&#0000000065; too long",
        "&#;",
        "&#x;",
        "&#xZZ;",
        "&#12a;",
        "&#xD800;",
        "&#1114112;",
        "&#0;",
        "&#xFFFFFFFF;",
        "&\u{e9};",
        "fish &",
        "a & b",
    ])
}

#[test]
fn a_number_of_nine_digits_is_the_longest_that_is_read() -> Tested<()> {
    assert_eq!(page("<p>&#000000065;</p>")?, [prose("A")]);
    Ok(())
}

#[test]
fn an_entity_amid_others_leaves_the_text_around_it_whole() -> Tested<()> {
    assert_eq!(page("<p>a &lt;b&gt; &bogus; &amp</p>")?, [prose("a <b> &bogus; &amp")]);
    Ok(())
}

#[test]
fn comments_doctypes_and_instructions_are_skipped() -> Tested<()> {
    let html = "<?xml version=\"1.0\"?><!DOCTYPE html><p>one<!-- <b>x</b> -->two<!----></p><!-- a > b --><p>three</p>";
    assert_eq!(page(html)?, [prose("onetwo"), prose("three")]);
    Ok(())
}

#[test]
fn a_comment_that_never_ends_runs_to_the_end() -> Tested<()> {
    assert_eq!(page("<p>one</p><!-- never <p>ends</p>")?, [prose("one")]);
    assert_eq!(page("<p>one</p><!DOCTYPE")?, [prose("one")]);
    Ok(())
}

#[test]
fn attributes_are_read_with_double_single_and_no_quotes() -> Tested<()> {
    let double = alt("alt=\"a b\"")?;
    let single = alt("src='x.png' alt='c d'")?;
    let bare = alt("alt=ef src=x.png")?;
    let spaced = alt("SRC = \"x\"   ALT  =  \"g h\"")?;
    assert_eq!([double, single, bare, spaced], [[prose("[a b]")], [prose("[c d]")], [prose("[ef]")], [prose("[g h]")]]);
    Ok(())
}

#[test]
fn an_attribute_without_a_value_or_with_an_empty_one_gives_no_text() -> Tested<()> {
    let novalue = alt("alt")?;
    let empty = alt("alt=\"\"")?;
    let ends = alt("alt=")?;
    let other = alt("hidden_alt src=x")?;
    assert_eq!([novalue, empty, ends, other], [[prose("[]")], [prose("[]")], [prose("[]")], [prose("[]")]]);
    Ok(())
}

#[test]
fn a_stray_equals_sign_in_a_tag_ends_the_attribute_list() -> Tested<()> {
    assert_eq!(page("<p>a<img =>b</p>")?, [prose("ab")]);
    assert_eq!(page("<p>a<img = alt=x>b</p>")?, [prose("ab")]);
    Ok(())
}

#[test]
fn a_greater_than_sign_inside_a_quoted_attribute_does_not_end_the_tag() -> Tested<()> {
    let html = "<p><img alt=\"a > b\"></p><p><img alt='say \"hi\" > x'></p><p>next</p>";
    assert_eq!(page(html)?, [prose("a > b"), prose("say \"hi\" > x"), prose("next")]);
    Ok(())
}

#[test]
fn a_less_than_sign_that_starts_no_tag_is_text() -> Tested<()> {
    let html = "<p>1 < 2 and a<3 and 5 <</p><p>x</ b y</p><p>x</>y</p><p>a <";
    assert_eq!(page(html)?, [prose("1 < 2 and a<3 and 5 <"), prose("x</ b y"), prose("x</>y"), prose("a <")]);
    Ok(())
}

#[test]
fn a_tag_that_never_closes_runs_to_the_end_and_one_whose_quote_never_does_ends_with_the_tag() -> Tested<()> {
    assert_eq!(page("<p>a</p><b class=x")?, [prose("a")]);
    assert_eq!(page("<p>a</p><img alt=\"oops>after")?, [prose("a"), prose("oops after")]);
    Ok(())
}

#[test]
fn a_closing_tag_may_hold_spaces_after_its_name() -> Tested<()> {
    assert_eq!(page("<p>one</p ><p>two</p\n>")?, [prose("one"), prose("two")]);
    Ok(())
}

#[test]
fn an_attribute_without_a_value_does_not_end_the_search_for_a_later_one() -> Tested<()> {
    let cases = [
        ("<p>a</p><div data-x style=\"display:none\">secret</div>", vec![prose("a")]),
        ("<p data-x hidden>secret</p>b", vec![prose("b")]),
        ("<img ismap alt=\"Harbour map\">", vec![prose("Harbour map")]),
        (
            "<table><tr><td nowrap colspan=2>a<td>b<tr><td>c<td>d<td>e</table>",
            vec![block(
                Kind::Table,
                "<table>\n<tr><td colspan=\"2\">a</td><td>b</td></tr>\n<tr><td>c</td><td>d</td><td>e</td></tr>\n</table>",
            )],
        ),
    ];
    for (html, expected) in cases {
        assert_eq!(page(html)?, expected, "{html}");
    }
    Ok(())
}
