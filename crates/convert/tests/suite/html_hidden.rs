use crate::html_text::{page, prose};
use crate::office::Tested;

#[test]
fn each_element_that_is_not_text_is_left_out_with_all_it_holds() -> Tested<()> {
    for name in ["script", "style", "template", "noscript", "svg", "select", "SCRIPT", "Style"] {
        let html = format!("<p>a</p><{name}>x <p>y</p></{name}><p>b</p>");
        assert_eq!(page(&html)?, [prose("a"), prose("b")], "{name}");
    }
    Ok(())
}

#[test]
fn a_script_holding_a_closing_tag_ends_only_at_its_own_closing_tag() -> Tested<()> {
    let html = "<script>var s = \"</p>\"; if (a < b) {}</SCRIPT><p>after</p>";
    assert_eq!(page(html)?, [prose("after")]);
    Ok(())
}

#[test]
fn a_script_that_never_closes_leaves_out_the_rest() -> Tested<()> {
    assert_eq!(page("<p>a</p><script>var x = 1;<p>b</p>")?, [prose("a")]);
    assert_eq!(page("<p>a</p><style>p { color: red }")?, [prose("a")]);
    Ok(())
}

#[test]
fn text_after_a_left_out_element_shows_again_as_its_own_block() -> Tested<()> {
    assert_eq!(page("<p>a<script>x()</script>b</p>")?, [prose("a"), prose("b")]);
    Ok(())
}

#[test]
fn an_element_with_the_hidden_attribute_is_left_out_with_all_it_holds() -> Tested<()> {
    let html = "<div hidden><p>x</p>y</div><DIV HIDDEN>z</DIV><p hidden=\"until-found\">w</p><p>kept</p>";
    assert_eq!(page(html)?, [prose("kept")]);
    Ok(())
}

#[test]
fn a_style_that_hides_leaves_the_element_out_whatever_its_case_and_spacing() -> Tested<()> {
    let html = concat!(
        "<p style='Display : None'>a</p><p style=\"color: red; display:none\">b</p>",
        "<p>c <span style=\"visibility: hidden\">ghost</span> d</p><p style=\"color: red\">shown</p>",
    );
    assert_eq!(page(html)?, [prose("c"), prose("d"), prose("shown")]);
    Ok(())
}

#[test]
fn a_hidden_element_holding_one_of_its_own_name_ends_at_the_matching_closing_tag() -> Tested<()> {
    let html = "<div hidden>one<div>two</div>three</div>after<div>shown</div>";
    assert_eq!(page(html)?, [prose("after"), prose("shown")]);
    Ok(())
}

#[test]
fn a_hidden_element_ends_at_its_closing_tag_whatever_it_holds_of_other_names() -> Tested<()> {
    let html = "<div hidden><p>x</p><span>y</span></div>after";
    assert_eq!(page(html)?, [prose("after")]);
    Ok(())
}

#[test]
fn a_hidden_table_is_left_out_whole() -> Tested<()> {
    let html = "<table hidden><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>after";
    assert_eq!(page(html)?, [prose("after")]);
    Ok(())
}

#[test]
fn a_hidden_element_that_has_no_closing_tag_hides_only_itself() -> Tested<()> {
    for void in ["<img hidden alt=\"map\">", "<br hidden>", "<input hidden value=\"x\">", "<HR HIDDEN>"] {
        let html = format!("<p>before {void}after</p><p>next</p>");
        assert_eq!(page(&html)?, [prose("before after"), prose("next")], "{void}");
    }
    Ok(())
}

#[test]
fn a_closing_tag_that_only_begins_like_the_scripts_does_not_end_it() -> Tested<()> {
    let html = "<script>a</scriptx>b</script ><p>shown</p><style>c</styles>d</style/><p>too</p>";
    assert_eq!(page(html)?, [prose("shown"), prose("too")]);
    assert_eq!(page("<p>kept</p><script>never</scriptx>ends")?, [prose("kept")]);
    Ok(())
}
