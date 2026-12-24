use sift_core::text::Kind;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

fn assert_told(html: &str, expected: &[&str]) -> Tested<()> {
    let said: Vec<String> = page(html)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(said, *expected, "{html}");
    Ok(())
}

#[test]
fn the_entries_of_an_ordered_list_carry_their_numbers() -> Tested<()> {
    let html = "<ol><li>Cast off</li><li>Haul in<ol type=a><li>the jib<li>the main</ol></li><li>Set course</li></ol>\
                <ul><li>Rope</li></ul>";
    let told = ["1. Cast off", "2. Haul in", "a. the jib", "b. the main", "3. Set course", "Rope"];
    assert_eq!(page(html)?, told.map(|text| block(Kind::Item, text)));
    Ok(())
}

#[test]
fn a_list_counts_from_where_and_as_it_says() -> Tested<()> {
    let of = |list: &str, last: &str, expected: &[&str]| {
        assert_told(&format!("<ol {list}><li>x</li><li {last}>x</li></ol>"), expected)
    };
    of("start=5", "", &["5. x", "6. x"])?;
    of("start=\" 7 \"", "value=9", &["7. x", "9. x"])?;
    of("start=-1", "", &["-1. x", "0. x"])?;
    of("start=none", "value=none", &["1. x", "2. x"])?;
    of("type=A start=26", "", &["Z. x", "AA. x"])?;
    of("type=a start=702", "", &["zz. x", "aaa. x"])?;
    of("type=i start=3", "", &["iii. x", "iv. x"])?;
    of("type=i start=444", "value=1666", &["cdxliv. x", "mdclxvi. x"])?;
    of("type=I start=3999", "", &["MMMCMXCIX. x", "4000. x"])?;
    of("type=I start=0", "", &["0. x", "I. x"])?;
    of("type=x", "", &["1. x", "2. x"])?;
    of("reversed start=2", "", &["2. x", "1. x"])?;
    of("reversed", "", &["x", "x"])?;
    of("start=2147483647", "", &["2147483647. x", "2147483648. x"])
}

#[test]
fn a_list_whose_style_names_other_signs_or_none_follows_it() -> Tested<()> {
    let of = |style: &str, expected: &str| assert_told(&format!("<ol style=\"{style}\"><li>x</ol>"), &[expected]);
    of("list-style-type:none", "x")?;
    of("list-style: none", "x")?;
    of("list-style-type: lower-alpha", "a. x")?;
    of("list-style-type:UPPER-LATIN", "A. x")?;
    of("list-style-type:lower-roman", "i. x")?;
    of("list-style-type:upper-roman", "I. x")?;
    of("list-style-type:disc", "x")?;
    of("list-style-type:decimal", "1. x")?;
    of("color:red", "1. x")?;
    assert_told("<ol type=a><li style=\"list-style-type:decimal\">x<li>y</ol>", &["1. x", "b. y"])
}

#[test]
fn a_number_stands_before_the_first_words_of_its_entry_and_nowhere_else() -> Tested<()> {
    let html = "<ol><li><p>First</p><p>and more</p></li><li></li><li><h3>Third</h3></li><li hidden>x</li><li>Fourth</li>\
                <li><pre>code</pre>after</li></ol><p>end</p><dl><dt>term</dt></dl><li>loose</li>";
    let expected = [
        block(Kind::Item, "1. First"),
        prose("and more"),
        block(Kind::Heading(3), "3. Third"),
        block(Kind::Item, "4. Fourth"),
        block(Kind::Code, "code"),
        prose("after"),
        prose("end"),
        block(Kind::Item, "term"),
        block(Kind::Item, "loose"),
    ];
    assert_eq!(page(html)?, expected);
    Ok(())
}

#[test]
fn lists_that_are_left_open_or_closed_too_often_keep_the_count_of_the_others() -> Tested<()> {
    assert_told("<ol><li>a<ul><li>b</ol><p>c</p><ol><li>d</ol>", &["1. a", "b", "c", "1. d"])?;
    assert_told("</ol></ul><ol><li>a</ul><li>b</ol>", &["1. a", "2. b"])?;
    assert_told("<ol><li>a</li></ol><li>b", &["1. a", "b"])?;
    assert_told("<ol><li></li>loose<li>b</ol>", &["loose", "2. b"])?;
    assert_told("<ol><li></ol>after", &["after"])?;
    assert_told("<div hidden><ol><li>x</div><ol><li>a</ol>", &["1. a"])
}

#[test]
fn very_many_lists_that_are_never_closed_are_read_in_bounded_time() -> Tested<()> {
    let nested =
        |depth: usize| format!("{}<li>x{}<li>y", "<ol>".repeat(depth), "</ol>".repeat(depth.saturating_sub(1)));
    assert_told(&nested(256), &["1. x", "1. y"])?;
    let open = format!("{}<li>x{}<li>y", "<ol>".repeat(100_000), "</ul>".repeat(100_000));
    assert_told(&open, &["1. x", "2. y"])
}
