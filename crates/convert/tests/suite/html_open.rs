use sift_core::text::Kind;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

fn assert_shown(cases: &[(&str, &[&str])]) -> Tested<()> {
    for (html, expected) in cases {
        let said: Vec<String> = page(html)?.into_iter().map(|piece| piece.text).collect();
        assert_eq!(said, *expected, "{html}");
    }
    Ok(())
}

#[test]
fn a_hidden_element_that_is_left_open_ends_with_the_element_around_it() -> Tested<()> {
    assert_shown(&[
        ("<div><span style=\"display:none\">x</div><p>Invoice due Friday</p>", &["Invoice due Friday"]),
        ("<section><div><b hidden>x</section>after", &["after"]),
        ("<ul><li><i hidden>x</ul>after", &["after"]),
        ("<section><svg><title>x</section><p>after</p>", &["after"]),
        ("<div><select><option>x</div>after", &["after"]),
        ("<button><i hidden>x</button>after", &["after"]),
        ("<p hidden>a<hr>b", &["b"]),
        ("<form><div hidden>x<p>y</form>after", &["after"]),
        (
            "<table><tr><td><div style=\"display:none\">x</td><td>Total 40</td></tr></table><p>after</p>",
            &["Total 40", "after"],
        ),
        ("<table><tr><td><div hidden>x</table>after", &["after"]),
    ])
}

#[test]
fn a_hidden_element_that_is_left_open_ends_where_the_next_cell_row_or_entry_begins() -> Tested<()> {
    assert_shown(&[
        ("<table><tr><td><div hidden>x<td>Total 40</table>after", &["Total 40", "after"]),
        ("<table><tr><td>a<td><span hidden>x<tr><td>b<td>c</table>", &["| a |  |\n| --- | --- |\n| b | c |"]),
        ("<table><tbody><tr><td><p hidden>x<tbody><tr><td>b</table>", &["b"]),
        ("<table><tr><td><p hidden>x<tbody><tr><td>b</table>", &["b"]),
        ("<ul><li><span hidden>x<li>shown</ul>", &["shown"]),
        ("<dl><dt><span hidden>x<dd>shown</dl>", &["shown"]),
        ("<p><span hidden>x<p>shown", &["shown"]),
        ("<p><span hidden>x<div>shown</div>", &["shown"]),
    ])
}

#[test]
fn what_a_hidden_element_holds_does_not_end_it() -> Tested<()> {
    assert_shown(&[
        ("<div hidden><table><tr><td>x</td><td>y</td></tr></table>z</div>after", &["after"]),
        ("<div hidden><ul><li>x<li>y</ul>z<dl><dt>q<dd>r</dl></div>after", &["after"]),
        ("<ul><li hidden>x<ul><li>y</li></ul>z</li><li>shown</ul>", &["shown"]),
        ("<table><tr><td hidden>x<table><tr><td>y</table>z<td>shown</table>", &["shown"]),
        ("<span hidden>a<span>b</span>c</span>after", &["after"]),
        ("<span hidden>a<table><tr><td>b</span>c</td></tr></table>d</span>after", &["after"]),
        ("<dl><dd hidden>x<dl><dt>y</dl>z<dd>shown</dl>", &["shown"]),
        ("<div><template><div>x</div></div>secret</template>shown</div>", &["shown"]),
        ("<p hidden>Secret <button>x</button> more</p>after", &["after"]),
        ("<div><noscript>x</div>secret</noscript>shown</div>", &["shown"]),
    ])
}

#[test]
fn a_closing_tag_that_closes_nothing_around_a_hidden_element_does_not_end_it() -> Tested<()> {
    assert_shown(&[
        ("<ul><li hidden>x<ul></li>y</ul>z</li><li>shown</ul>", &["shown"]),
        ("<table><tr><td hidden>x<table></td>y</table>z</td><td>shown</table>", &["shown"]),
        ("<div hidden>a</section>b</td>c</li>d</table>e</p>f</div>after", &["after"]),
        ("<section></section><div hidden>a</section>b</div>after", &["after"]),
        ("<div><table><tr><td><b hidden>x</div>y</td><td>z</td></tr></table>", &["z"]),
        ("<table><tr><td><table><tr><td hidden>x</li>y</td><td>z</table></table>", &["z"]),
    ])
}

#[test]
fn many_elements_that_are_never_closed_are_passed_in_one_go() -> Tested<()> {
    let open = "<div>".repeat(200_000);
    let entries = "<li hidden>x</li>".repeat(100_000);
    let strays = "</section></td>".repeat(100_000);
    assert_eq!(page(&format!("{open}{entries}{strays}after"))?, [prose("after")]);
    Ok(())
}

#[test]
fn a_style_hides_by_what_it_declares_last_and_not_by_words_it_only_holds() -> Tested<()> {
    let of = |style: &str| page(&format!("<div style=\"{style}\">held</div>after"));
    for hiding in [
        "display:none",
        "DISPLAY :\tNone",
        "color:red;\n display:\n none !important",
        "display:block;display:none",
        "visibility: hidden;",
        "visibility:collapse",
    ] {
        assert_eq!(of(hiding)?, [prose("after")], "{hiding}");
    }
    for showing in [
        "display:none;display:block",
        "x-display:none",
        "--display:none",
        "display:nonesuch",
        "background:url(display:none)",
        "visibility:visible",
        "display",
        "",
    ] {
        assert_eq!(of(showing)?, [prose("held"), prose("after")], "{showing}");
    }
    Ok(())
}

#[test]
fn a_part_that_is_not_shown_inside_a_line_leaves_the_line_as_it_is() -> Tested<()> {
    let one = |html: &str, kind: Kind, text: &str| -> Tested<()> {
        assert_eq!(page(&format!("{html}<p>after</p>"))?, [block(kind, text), prose("after")], "{html}");
        Ok(())
    };
    one("<h2><svg><path/></svg> Install</h2>", Kind::Heading(2), "Install")?;
    one("<h2>Install <a><svg><title>link</title></svg></a>now</h2>", Kind::Heading(2), "Install now")?;
    one("<li><i hidden>x</i>Rope</li>", Kind::Item, "Rope")?;
    one("<p>Press <svg></svg>to save</p>", Kind::Paragraph, "Press to save")?;
    one("<p>Har<span style=\"display:none\">x</span>bour</p>", Kind::Paragraph, "Harbour")?;
    one("<div>a<span hidden>x<ul><li>y</li></ul>z</span>b</div>", Kind::Paragraph, "ab")?;
    one("<p>Price<select><option>x</select>total</p>", Kind::Paragraph, "Price total")?;
    one("<p>Install<svg></svg>now</p>", Kind::Paragraph, "Install now")?;
    one("<p>a <select><option>x</select>b<script>y</script></p>", Kind::Paragraph, "a b")?;
    assert_shown(&[("<p>a<div hidden>x</div>b</p>", &["a", "b"]), ("a<p hidden>x</p>b", &["a", "b"])])
}

#[test]
fn elements_that_a_browser_shows_as_blocks_part_the_words_around_them() -> Tested<()> {
    for name in ["center", "details", "summary", "dialog", "hgroup", "menu", "dir", "search", "legend", "div"] {
        assert_shown(&[
            (&format!("a<{name} open>b</{name}>c"), &["a", "b", "c"]),
            (&format!("<{name} open><span hidden>x</{name}><p>after</p>"), &["after"]),
        ])?;
    }
    assert_shown(&[("<details><summary>Question</summary>Answer</details>", &["Question", "Answer"])])
}

#[test]
fn what_a_browser_shows_only_in_place_of_something_else_is_left_out() -> Tested<()> {
    assert_shown(&[
        ("a<dialog><p>We use cookies</p></dialog>b", &["a", "b"]),
        ("<p>a <iframe src=\"x\">Your browser shows no frames</iframe>b</p>", &["a b"]),
        ("<p>a <input list=\"c\"><datalist id=\"c\"><option>Oslo</option></datalist>b</p>", &["a b"]),
        ("<noframes><p>x</p></noframes>a<noembed>y</noembed>", &["a"]),
        ("a<br>b</br>c", &["a\nb\nc"]),
        ("<p hidden>a</br>b</p>c", &["c"]),
    ])
}

#[test]
fn an_entry_or_a_heading_whose_words_stand_in_a_block_of_their_own_stays_what_it_is() -> Tested<()> {
    let html = concat!(
        "<ul><li><p>Rope</p></li><li><div>Lantern</div><p>of brass</p></li><li></li><li>Net<p>of hemp</p></li></ul>",
        "<h2><div>Tides</div></h2><p>High at six</p><li><h3>Pier</h3></li>",
    );
    let expected = [
        block(Kind::Item, "Rope"),
        block(Kind::Item, "Lantern"),
        prose("of brass"),
        block(Kind::Item, "Net"),
        prose("of hemp"),
        block(Kind::Heading(2), "Tides"),
        prose("High at six"),
        block(Kind::Heading(3), "Pier"),
    ];
    assert_eq!(page(html)?, expected);
    Ok(())
}
