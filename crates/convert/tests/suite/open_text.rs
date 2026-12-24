use sift_core::text::Kind;

use crate::html_text::block;
use crate::office::{Tested, convert, joined};
use crate::open_kit::{body_of, text_document, veil, words};

#[test]
fn open_text_gives_headings_paragraphs_and_list_items() -> Tested<()> {
    let body = concat!(
        "<text:h text:outline-level=\"2\">Harbor plan</text:h><text:p>Amber lanterns.</text:p>",
        "<text:list><text:list-item><text:p>cedar</text:p>",
        "<text:list><text:list-item><text:p>delta</text:p></text:list-item></text:list>",
        "<text:p>ember</text:p></text:list-item>",
        "<text:list-item><text:h text:outline-level=\"3\">Fjord</text:h></text:list-item></text:list>",
        "<text:p>garnet</text:p>",
    );
    let expected = vec![
        block(Kind::Heading(2), "Harbor plan"),
        block(Kind::Paragraph, "Amber lanterns."),
        block(Kind::Item, "cedar"),
        block(Kind::Item, "delta"),
        block(Kind::Item, "ember"),
        block(Kind::Heading(3), "Fjord"),
        block(Kind::Paragraph, "garnet"),
    ];
    assert_eq!(text_document("", body)?, expected);
    Ok(())
}

#[test]
fn open_heading_levels_default_to_one_and_stop_at_six() -> Tested<()> {
    let body = concat!(
        "<text:h>none</text:h><text:h text:outline-level=\"0\">zero</text:h>",
        "<text:h text:outline-level=\" 4 \">four</text:h><text:h text:outline-level=\"6\">six</text:h>",
        "<text:h text:outline-level=\"9\">nine</text:h><text:h text:outline-level=\"deep\">word</text:h>",
        "<text:h text:outline-level=\"300\">large</text:h>",
    );
    let levels = [(1, "none"), (1, "zero"), (4, "four"), (6, "six"), (6, "nine"), (1, "word"), (1, "large")];
    let expected: Vec<_> = levels.iter().map(|(level, text)| block(Kind::Heading(*level), text)).collect();
    assert_eq!(text_document("", body)?, expected);
    Ok(())
}

#[test]
fn open_containers_are_read_through_and_unseen_parts_left_out() -> Tested<()> {
    let body = concat!(
        "<text:tracked-changes><text:changed-region><text:deletion><text:p>gone</text:p>",
        "</text:deletion></text:changed-region></text:tracked-changes>",
        "<text:section><text:p>open</text:p></text:section>",
        "<text:section text:display=\"none\"><text:p>closed</text:p></text:section>",
        "<text:table-of-content><text:index-body><text:p>listed</text:p></text:index-body></text:table-of-content>",
        "<office:annotation><text:p>remark</text:p></office:annotation>",
        "<text:p>   </text:p><text:p/><text:h/>",
        "<draw:frame><draw:text-box><text:p>floating</text:p></draw:text-box></draw:frame>",
    );
    let expected = ["open", "listed", "floating"].map(|text| block(Kind::Paragraph, text));
    assert_eq!(text_document("", body)?, expected.to_vec());
    Ok(())
}

#[test]
fn open_inline_signs_and_spans_give_their_text() -> Tested<()> {
    let body = concat!(
        "<text:p><text:span>am<text:span>ber</text:span></text:span> <text:a>cedar</text:a></text:p>",
        "<text:p>a<text:s/>b<text:s text:c=\"3\"/>c<text:s text:c=\"0\"/>d<text:s text:c=\"many\"/>e</text:p>",
        "<text:p>f<text:tab/>g<text:line-break/>h &amp; &#105;<![CDATA[ <j>]]></text:p>",
        "<text:p>k<draw:s/>l</text:p>",
    );
    let expected = ["amber cedar", "a b   cd e", "f\tg\nh & i <j>", "kl"].map(|text| block(Kind::Paragraph, text));
    assert_eq!(text_document("", body)?, expected.to_vec());
    Ok(())
}

#[test]
fn open_repeated_spaces_stop_at_a_limit() -> Tested<()> {
    let body = "<text:p>a<text:s text:c=\"1024\"/>b</text:p><text:p>c<text:s text:c=\"4000000000\"/>d</text:p>";
    let spaces = " ".repeat(1024);
    let expected = vec![block(Kind::Paragraph, &format!("a{spaces}b")), block(Kind::Paragraph, &format!("c{spaces}d"))];
    assert_eq!(text_document("", body)?, expected);
    Ok(())
}

#[test]
fn open_inline_parts_that_a_reader_does_not_see_are_left_out() -> Tested<()> {
    let body = concat!(
        "<text:p>a<office:annotation><text:p>remark</text:p></office:annotation>",
        "<text:note-citation>1</text:note-citation><text:ruby><text:ruby-base>b</text:ruby-base>",
        "<text:ruby-text>ruby</text:ruby-text></text:ruby><text:page-number>7</text:page-number>",
        "<text:page-count>9</text:page-count><text:hidden-text text:is-hidden=\"true\">secret</text:hidden-text>",
        "<text:hidden-paragraph>veiled</text:hidden-paragraph>",
        "<text:span text:display=\"none\">off</text:span><text:span text:style-name=\"T1\">styled</text:span>c</text:p>",
        "<text:p text:style-name=\"P1\">unseen paragraph</text:p>",
        "<text:h text:style-name=\"P1\">unseen heading</text:h>",
    );
    let hidden = "text-properties text:display=\"none\"";
    let styles = [veil("text", "T1", hidden), veil("paragraph", "P1", hidden)].concat();
    assert_eq!(text_document(&styles, body)?, vec![block(Kind::Paragraph, "abc")]);
    Ok(())
}

#[test]
fn open_styles_hide_only_what_they_name() -> Tested<()> {
    let styles = [
        "<style:default-style style:family=\"paragraph\"/>".to_owned(),
        veil("paragraph", "Bold", "text-properties text:display=\"true\""),
        veil("paragraph", "Wide", "paragraph-properties text:display=\"none\""),
        veil("table", "Lent", "text-properties text:display=\"none\""),
        veil("graphic", "Other", "text-properties text:display=\"none\""),
        "<style:style style:name=\"Bare\" style:family=\"paragraph\"/>".to_owned(),
    ]
    .concat();
    let names = ["Bold", "Wide", "Lent", "Other", "Bare", "Missing"];
    let body = joined(names, |name| format!("<text:p text:style-name=\"{name}\">{name}</text:p>"));
    let expected: Vec<_> = names.iter().map(|name| block(Kind::Paragraph, name)).collect();
    assert_eq!(text_document(&styles, &body)?, expected);
    Ok(())
}

#[test]
fn open_hidden_styles_beyond_the_limit_are_not_kept() -> Tested<()> {
    let styles = joined(0..=65_536_u32, |number| {
        veil("paragraph", &format!("P{number}"), "text-properties text:display=\"none\"")
    });
    let body = concat!(
        "<text:p text:style-name=\"P0\">first</text:p><text:p text:style-name=\"P65535\">last kept</text:p>",
        "<text:p text:style-name=\"P65536\">beyond</text:p>",
    );
    assert_eq!(text_document(&styles, body)?, vec![block(Kind::Paragraph, "beyond")]);
    Ok(())
}

#[test]
fn open_notes_and_text_boxes_follow_their_paragraph() -> Tested<()> {
    let body = concat!(
        "<text:list><text:list-item><text:p>Amber<text:note><text:note-citation>1</text:note-citation>",
        "<text:note-body><text:p>first note<draw:frame><draw:text-box><text:p>inner box</text:p>",
        "</draw:text-box></draw:frame></text:p></text:note-body></text:note> lantern",
        "<draw:frame><draw:text-box><text:p>boxed</text:p><text:h>titled</text:h></draw:text-box></draw:frame>",
        " quay</text:p></text:list-item></text:list>",
    );
    let mut expected = vec![block(Kind::Item, "Amber lantern quay")];
    expected.extend(["first note", "inner box", "boxed", "titled"].map(|text| block(Kind::Paragraph, text)));
    assert_eq!(text_document("", body)?, expected);
    Ok(())
}

#[test]
fn open_documents_are_read_by_what_the_body_holds() -> Tested<()> {
    let inner = words("Harbor");
    let expected = vec![block(Kind::Paragraph, "Harbor")];
    for name in ["notes.odt", "notes.ott", "notes.ods", "notes.ots", "notes.odp", "notes.otp"] {
        assert_eq!(convert(name, body_of("text", "", &inner)?)?, expected, "{name}");
    }
    Ok(())
}

#[test]
fn open_bodies_of_other_kinds_give_no_blocks() -> Tested<()> {
    let drawing =
        "<draw:page><draw:frame><draw:text-box><text:p>sketch</text:p></draw:text-box></draw:frame></draw:page>";
    assert_eq!(convert("sketch.odt", body_of("drawing", "", drawing)?)?, Vec::new());
    assert_eq!(text_document("", "")?, Vec::new());
    Ok(())
}

#[test]
fn open_words_under_a_condition_are_read_where_they_are_shown() -> Tested<()> {
    let body = concat!(
        "<text:section text:condition=\"ooow:1\" text:display=\"condition\" text:is-hidden=\"true\">",
        "<text:p>closed</text:p></text:section>",
        "<text:section text:condition=\"ooow:0\" text:display=\"condition\"><text:p>open</text:p></text:section>",
        "<text:p>Pier<text:hidden-text text:is-hidden=\"true\">secret</text:hidden-text></text:p>",
        "<text:p>Quay <text:hidden-text text:is-hidden=\"false\">shown</text:hidden-text></text:p>",
        "<text:p>Mole <text:hidden-text text:condition=\"ooow:0\">too</text:hidden-text></text:p>",
        "<text:p>Closed <text:hidden-paragraph text:is-hidden=\"true\"/>berth<text:page-number>4</text:page-number><draw:frame><draw:text-box>",
        "<text:p>its box</text:p></draw:text-box></draw:frame></text:p>",
        "<text:p>Open <text:hidden-paragraph text:condition=\"ooow:0\"/>berth</text:p>",
        "<text:p>Boxed<draw:frame><draw:text-box><text:p>gone<text:span><text:hidden-paragraph text:is-hidden=\"true\"/>",
        "</text:span></text:p><text:p>stays</text:p></draw:text-box></draw:frame></text:p>",
    );
    let expected = ["open", "Pier", "Quay shown", "Mole too", "Open berth", "Boxed", "stays"]
        .map(|text| block(Kind::Paragraph, text));
    assert_eq!(text_document("", body)?, expected.to_vec());
    Ok(())
}
