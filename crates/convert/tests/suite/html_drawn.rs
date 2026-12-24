use crate::html_text::{page, prose};
use crate::office::Tested;

fn told(html: &str) -> Tested<Vec<String>> {
    Ok(page(html)?.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn what_a_style_hides_is_hidden_however_the_style_is_written() -> Tested<()> {
    let hiding = [
        "display:/* for phones */none",
        "color:red;/* a; b: c */display:none",
        "/* first */ DISPLAY : NONE ! important",
        "display&#58;none",
        "display:&#110;one",
        "font-family:&quot;Lora&quot;;display:none",
        "display:block;display:none/* open",
        "display:none/**/",
        "background:url('/img/*.png');display:none",
        "background:URL( /img/*.png );display:none",
        "font-family:'a/*b';display:none",
        "content:'it\\'s /*';display:none",
        "width:calc(1px /* one */ + 2px);display:none",
        "color:/* x */red;content:'open;display:none",
        "background:url('a)b');display:/* x */none",
        "content:'a\\\\';display:/* x */none",
    ];
    for style in hiding {
        let html = format!("<p>a<span style=\"{style}\">secret</span>b</p>");
        assert_eq!(page(&html)?, [prose("ab")], "{style}");
    }
    let showing = [
        "/* display:none */",
        "display:none;display:inline",
        "display:/none",
        "color:/* display:none",
        "/*/display:none*/",
    ];
    for style in showing {
        let html = format!("<p>a<span style=\"{style}\">x</span>b</p>");
        assert_eq!(page(&html)?, [prose("axb")], "{style}");
    }
    Ok(())
}

#[test]
fn a_letter_of_a_font_of_signs_is_the_sign_it_shows() -> Tested<()> {
    let cases = [
        ("Dose <span style=\"font-family:Symbol\">&#179;</span> 5 <font face=symbol>m</font>g", "Dose ≥ 5 μg"),
        ("Thanks <span style='font-family:Wingdings'>J</span>", "Thanks ☺"),
        ("Thanks <FONT color=red FACE='Wingdings, Arial'>L</FONT> x", "Thanks ☹ x"),
        ("<span style='font:10.0pt Symbol'>a</span>b", "αb"),
        ("<span style='font:italic bold 12px/30px \"Wingdings\", serif'>à</span>b", "→b"),
        ("<span style='font-family:\"Symbol\"'>a<b>b</b> <span>g</span>d</span>e", "αβ γδe"),
        ("<span style='font-family:Symbol'>a<span style='font-family:Arial'>b</span>g</span>d", "αbγd"),
        (
            "<span style='font-family:Symbol'>\u{b7}<span style='font:7.0pt \"Times New Roman\"'>&nbsp; </span></span>rope",
            "• rope",
        ),
        ("<span style='font-family:Symbol'>&#61623;&nbsp;x</span>", "• ξ"),
        ("<span style='font-family:Symbol'>\u{2265}</span>", "≥"),
        ("<span style='font-family:Webdings'>a</span>b", "\u{fffd}b"),
        ("<span style='font-family:Arial, Symbol'>a</span>", "a"),
        ("<span style='font:inherit'>a</span>", "a"),
        ("<span style=\"font-family:/* x */'Symbol'\">a</span>", "α"),
        ("<span style='font-family:Symbol' />a", "a"),
        ("<span style='font: normal 400 12px Symbol'>a</span>", "α"),
        ("<span style='font:400 1.5em/2 Symbol'>a</span>", "α"),
        (
            "<span style='font-family:Symbol'>a<i style='font-family:inherit'>b</i><i style='font-family:var(--x)'>g</i></span>",
            "αβγ",
        ),
        (
            "<span style='font-family:Symbol'>a<i style='font-family:Inherit'>b</i><i style='font:12px'>g</i></span>",
            "αβγ",
        ),
        ("a<img alt='b' style='font-family:Symbol'>c<br style='font-family:Symbol'>d", "a b c\nd"),
    ];
    for (html, shown) in cases {
        assert_eq!(told(&format!("<p>{html}</p>"))?, [shown], "{html}");
    }
    assert_eq!(told("<p>a<span style='font-family:Symbol'>b</p><p>c</p>")?, ["aβ", "c"]);
    assert_eq!(told("<p style='font-family:Wingdings'>J</p><p>J</p>")?, ["☺", "J"]);
    assert_eq!(told("<p><span style='font-family:Symbol' hidden>a</span>b</p>")?, ["b"]);
    assert_eq!(told("<p></span></font>a</p>")?, ["a"]);
    let nested = |deep: usize| {
        let (symbol, plain) = ("<b style=font-family:Symbol>", "<b style=font-family:Lora>");
        told(&format!("<p>{}{plain}a</p>", symbol.repeat(deep)))
    };
    assert_eq!((nested(1_023)?, nested(1_024)?), (vec!["a".to_owned()], vec!["α".to_owned()]));
    Ok(())
}

#[test]
fn a_comment_ends_as_a_browser_ends_it() -> Tested<()> {
    let cases = [
        ("a<!-- x --!>b", "ab"),
        ("a<!-- x -- > y -->b", "ab"),
        ("a<!---->b", "ab"),
        ("a<!-->b", "ab"),
        ("a<!--->b", "ab"),
        ("a<!-- x --->b", "ab"),
        ("a<!-- x --!--!>b", "ab"),
        ("a<!-- x -!> -->b", "ab"),
        ("a<!-- x --! -->b", "ab"),
    ];
    for (html, shown) in cases {
        assert_eq!(told(&format!("<p>{html}</p>"))?, [shown], "{html}");
    }
    assert_eq!(told("<p>a<!-- x --")?, ["a"]);
    let many = "<!-- x --!>".repeat(100_000);
    assert_eq!(told(&format!("<p>a{many}b</p>"))?, ["ab"]);
    Ok(())
}

#[test]
fn the_words_of_a_picture_stand_apart_from_the_words_beside_it() -> Tested<()> {
    let cases = [
        ("see<img alt=\"a lantern\">here", "see a lantern here"),
        ("see <img alt=\" a lantern \"> here", "see a lantern here"),
        ("<img alt=\"a\"><img alt=\"b\">", "a b"),
        ("5<sup><img alt=\"2\"></sup>", "5 2"),
        ("[<img alt=\"a\">], <img alt=\"b\">.", "[a], b."),
        ("see<img alt=\"a\"> here", "see a here"),
        ("see<img alt=\"\">here", "seehere"),
        ("see<img alt=\" \">here", "seehere"),
        ("a<img alt=\"b\">c<b>d</b>", "a b cd"),
        ("a <br>b", "a\nb"),
        ("see<img>here", "seehere"),
    ];
    for (html, shown) in cases {
        assert_eq!(told(&format!("<p>{html}</p>"))?, [shown], "{html}");
    }
    assert_eq!(told("<pre>a<img alt=\"b\">c</pre>")?, ["a b c"]);
    Ok(())
}

#[test]
fn what_stands_for_a_film_that_cannot_be_played_is_left_out() -> Tested<()> {
    for name in ["video", "audio", "canvas"] {
        let html =
            format!("<p>see<{name} controls>Your browser shows no {name}. <a href=x>Load it</a></{name}>here</p>");
        assert_eq!(told(&html)?, ["see here"], "{name}");
    }
    Ok(())
}
