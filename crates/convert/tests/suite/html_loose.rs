use sift_core::text::Kind;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

fn shown(html: &str) -> Tested<Vec<String>> {
    Ok(page(html)?.into_iter().map(|piece| piece.text).collect())
}

fn assert_shown(cases: &[(&str, &[&str])]) -> Tested<()> {
    for (html, expected) in cases {
        assert_eq!(shown(html)?, *expected, "{html}");
    }
    Ok(())
}

#[test]
fn tables_that_are_never_closed_keep_what_they_hold_however_deep() -> Tested<()> {
    assert_shown(&[
        ("<table><tr><td>A<table><tr><td>B", &["A", "B"]),
        ("<table><tr><td>A<table><tr><td>B<table><tr><td>C</table>", &["A", "B", "C"]),
        ("<table><tr><td>A</td><td>B</td></tr><tr><td>C<td>D<table>E", &["| A | B |\n| --- | --- |\n| C | D E |"]),
        ("<table><tr><td>A</table></table></table><p>B</p>", &["A", "B"]),
    ])
}

#[test]
fn a_tag_that_closes_itself_leaves_out_nothing_behind_it() -> Tested<()> {
    assert_shown(&[
        ("<title/><p>a</p>", &["a"]),
        ("<title /><p>a</p><svg><title>icon</title></svg><p>b</p>", &["a", "b"]),
        ("<p>a</p><svg width=\"1\"/><p>b</p>", &["a", "b"]),
        ("<template/><p>a</p>", &["a"]),
        ("<div hidden/><p>a</p>", &["a"]),
        ("<a style=\"display:none\"/><p>a</p>", &["a"]),
        ("<a style='display:none' / ><p>a</p>", &["a"]),
        ("<script src=\"x.js\"/><p>a</p>", &["a"]),
        ("<STYLE/><p>a</p>", &["a"]),
    ])
}

#[test]
fn a_slash_that_belongs_to_a_value_closes_nothing() -> Tested<()> {
    assert_shown(&[
        ("<a hidden href=https://example.org/>x</a><p>a</p>", &["a"]),
        ("<div hidden data-path=/>x</div><p>a</p>", &["a"]),
        ("<div hidden data-path = />x</div><p>a</p>", &["a"]),
    ])
}

#[test]
fn a_title_ends_at_its_own_closing_tag_and_one_without_it_is_no_title() -> Tested<()> {
    assert_eq!(
        page("<title>Using <div> tags &amp; more</title><p>a</p>")?,
        [block(Kind::Heading(1), "Using <div> tags & more"), prose("a")]
    );
    assert_eq!(page("<title>Harbour<p>a</p>")?, [prose("Harbour"), prose("a")]);
    assert_eq!(page("<p>a</title>b</p>")?, [prose("ab")]);
    assert_eq!(
        page("a<title> Harbour\n plan </title>b")?,
        [prose("a"), block(Kind::Heading(1), "Harbour plan"), prose("b")]
    );
    Ok(())
}

#[test]
fn many_titles_that_are_never_closed_are_read_in_one_go() -> Tested<()> {
    assert_eq!(page(&"<title>a".repeat(1 << 17))?, [prose(&"a".repeat(1 << 17))]);
    Ok(())
}

#[test]
fn a_hidden_entry_without_its_closing_tag_ends_where_a_browser_ends_it() -> Tested<()> {
    assert_shown(&[
        ("<ul><li style=\"display:none\">x<li>y</ul><p>after</p>", &["y", "after"]),
        ("<ul><li hidden>x</ul><p>after</p>", &["after"]),
        ("<ul><li hidden>x<ul><li>x</ul>x<li>y</ul>", &["y"]),
        ("<ul><li hidden>x<ul><li>x</li></ul>x</li><li>y</li></ul>", &["y"]),
        ("<dl><dt hidden>x<dd>y<dt>z</dl>", &["y", "z"]),
        ("<dl><dd hidden>x</dl>after", &["after"]),
        ("<LI hidden>x<OL><LI>x</OL><LI>y", &["y"]),
    ])
}

#[test]
fn a_hidden_paragraph_without_its_closing_tag_ends_at_the_next_block() -> Tested<()> {
    assert_shown(&[
        ("<p hidden>a<p>b</p><div>c</div>", &["b", "c"]),
        ("<div><p hidden>a</div>b", &["b"]),
        ("<p hidden>a<b>a</b><br>a<img alt=a><table><tr><td>b</table>", &["b"]),
        ("<p hidden>a</span>a</p>b", &["b"]),
        ("<ul><li><p hidden>a<li>b</ul>", &["b"]),
    ])
}

#[test]
fn a_hidden_part_of_a_table_without_its_closing_tag_ends_with_that_part() -> Tested<()> {
    assert_shown(&[
        ("<table><tr><td hidden>x<td>y</table>", &["y"]),
        ("<table><tr><th hidden>x<td>y<tr><td>z</table>", &["y", "z"]),
        ("<table><tr><td hidden>x</tr><tr><td>y</table>", &["y"]),
        ("<table><tr hidden><td>x<tr><td>y</table>after", &["y", "after"]),
        ("<table><tr hidden><td>x<table><tr><td>x</table>x<tr><td>y</table>", &["y"]),
        ("<table><tr hidden><td>x</table>after", &["after"]),
        ("<table><tbody hidden><tr><td>x<tr><td>x<tbody><tr><td>y</table>", &["y"]),
        ("<table><thead hidden><tr><td>x</thead><tr><td>y</table>", &["y"]),
    ])
}

#[test]
fn a_page_whose_body_waits_for_a_script_to_show_it_is_read() -> Tested<()> {
    assert_shown(&[
        ("<html style=\"visibility: hidden\"><body style=\"display:none\"><p>a</p></body></html>", &["a"]),
        ("<BODY hidden><p>a</p>", &["a"]),
    ])
}

#[test]
fn a_quote_counts_only_where_a_value_begins() -> Tested<()> {
    assert_shown(&[
        ("<p class=don't>hello</p><p>next</p>", &["hello", "next"]),
        ("<a href=\"x\"\">link</a><p>next</p>", &["link", "next"]),
        ("<p '>hello</p><p>it's</p>", &["hello", "it's"]),
        ("<p title = \"a > b\">hello</p>", &["hello"]),
        ("<p title='a \"> b'>hello</p>", &["hello"]),
        ("<p title==\"a>\">hello</p>", &["\">hello"]),
    ])
}

#[test]
fn a_value_whose_quote_never_closes_costs_its_tag_alone() -> Tested<()> {
    assert_shown(&[("<p title=\"a>hello</p><p>next</p>", &["hello", "next"]), ("<p title='a", &[])])
}

#[test]
fn a_page_of_nothing_but_open_quotes_is_read_in_one_go() -> Tested<()> {
    let broken = "<a x=\">\"".repeat(100_000);
    let said = page(&broken)?;
    assert_eq!(said, [prose(&"\"".repeat(100_000))]);
    Ok(())
}

#[test]
fn a_page_that_ends_in_an_open_quote_keeps_what_its_other_tags_say() -> Tested<()> {
    assert_shown(&[
        ("<b title=\"a > b\">shown</b><i x=\">\"", &["shown\""]),
        ("<i x=\">\"<b title=\"a > b\">shown</b>", &["shown"]),
    ])
}

#[test]
fn only_the_first_title_that_says_something_names_the_page() -> Tested<()> {
    let first = [block(Kind::Heading(1), "Harbour"), prose("a"), prose("b")];
    assert_eq!(page("<title>Harbour</title><p>a</p><title>Mail</title><p>b</p>")?, first);
    assert_eq!(page("<title> </title><title>Harbour</title><p>a</p><title>Harbour</title><p>b</p>")?, first);
    assert_eq!(
        page("<title>Harbour</title>a<title>Mail</title><h1>Mail</h1>")?,
        [block(Kind::Heading(1), "Harbour"), prose("a"), block(Kind::Heading(1), "Mail")]
    );
    Ok(())
}
