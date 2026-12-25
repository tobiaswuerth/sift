use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::block;
use crate::office::{Tested, joined};
use crate::open_kit::{boxed, grid, line, slideshow, veil, words};

fn on_slide(number: u32, kind: Kind, text: &str) -> Piece {
    Piece { place: Some(Place::Slide(number)), ..block(kind, text) }
}

fn frame(class: &str, inner: &str) -> String {
    format!("<draw:frame presentation:class=\"{class}\"><draw:text-box>{inner}</draw:text-box></draw:frame>")
}

fn page(inner: &str) -> String {
    format!("<draw:page>{inner}</draw:page>")
}

#[test]
fn open_slides_give_titles_texts_lists_and_tables() -> Tested<()> {
    let listed = format!("<text:list><text:list-item>{}</text:list-item></text:list>", words("cedar"));
    let table = format!("<draw:frame>{}</draw:frame>", grid("T", &line(&boxed("cell"))));
    let first = [
        frame("title", &words("Harbor plan")),
        frame("subtitle", &words("Spring")),
        frame("outline", &[words("amber"), listed].concat()),
        table,
    ]
    .concat();
    let second = concat!(
        "<draw:custom-shape><text:p>shape</text:p></draw:custom-shape>",
        "<draw:g><draw:rect><text:p>grouped</text:p></draw:rect></draw:g><draw:line/><text:p>   </text:p>",
    );
    let body = [
        "<presentation:settings/>".to_owned(),
        page(&first),
        page(second),
        "<presentation:footer-decl><text:p>declared</text:p></presentation:footer-decl>".to_owned(),
    ]
    .concat();
    let expected = vec![
        on_slide(1, Kind::Heading(1), "Harbor plan"),
        on_slide(1, Kind::Heading(2), "Spring"),
        on_slide(1, Kind::Paragraph, "amber"),
        on_slide(1, Kind::Item, "cedar"),
        on_slide(1, Kind::Table, "| cell |\n| --- |"),
        on_slide(2, Kind::Paragraph, "shape"),
        on_slide(2, Kind::Paragraph, "grouped"),
    ];
    assert_eq!(slideshow("", &body)?, expected);
    Ok(())
}

#[test]
fn open_title_frames_keep_items_and_headings_as_they_are() -> Tested<()> {
    let listed = format!("<text:list><text:list-item>{}</text:list-item></text:list>", words("item"));
    let headed = "<text:h text:outline-level=\"3\">third</text:h>";
    let body = page(&[frame("title", &listed), frame("subtitle", headed)].concat());
    let expected = vec![on_slide(1, Kind::Item, "item"), on_slide(1, Kind::Heading(3), "third")];
    assert_eq!(slideshow("", &body)?, expected);
    Ok(())
}

#[test]
fn open_hidden_slides_are_counted_and_left_out() -> Tested<()> {
    let drawn = |style: &str, text: &str| {
        format!("<draw:page draw:style-name=\"{style}\">{}</draw:page>", frame("outline", &words(text)))
    };
    let styles = [
        veil("drawing-page", "dp1", "drawing-page-properties presentation:visibility=\"hidden\""),
        veil("drawing-page", "dp2", "drawing-page-properties presentation:visibility=\"visible\""),
    ]
    .concat();
    let body = [drawn("dp2", "one"), drawn("dp1", "two"), drawn("dp2", "three")].concat();
    let expected = vec![on_slide(1, Kind::Paragraph, "one"), on_slide(3, Kind::Paragraph, "three")];
    assert_eq!(slideshow(&styles, &body)?, expected);
    Ok(())
}

#[test]
fn open_slide_furniture_is_left_out() -> Tested<()> {
    let furniture =
        joined(["page-number", "date-time", "header", "footer", "page"], |class| frame(class, &words(class)));
    let body = page(&[furniture.clone(), format!("<presentation:notes>{furniture}</presentation:notes>")].concat());
    assert_eq!(slideshow("", &body)?, Vec::new());
    Ok(())
}

#[test]
fn open_speaker_notes_are_marked_on_each_block() -> Tested<()> {
    let listed = format!("<text:list><text:list-item>{}</text:list-item></text:list>", words("point"));
    let table = format!("<draw:frame>{}</draw:frame>", grid("T", &line(&boxed("cell"))));
    let notes = [
        "<draw:page-thumbnail presentation:class=\"page\"/>".to_owned(),
        frame("notes", &[words("say this"), words(" "), listed].concat()),
        frame("title", &words("aside")),
        table,
    ]
    .concat();
    let first = [format!("<presentation:notes>{notes}</presentation:notes>"), frame("title", &words("After"))].concat();
    let expected = vec![
        on_slide(1, Kind::Paragraph, "Notes: say this"),
        on_slide(1, Kind::Item, "Notes: point"),
        on_slide(1, Kind::Paragraph, "Notes: aside"),
        on_slide(1, Kind::Table, "Notes: | cell |\n| --- |"),
        on_slide(1, Kind::Heading(1), "After"),
    ];
    assert_eq!(slideshow("", &page(&first))?, expected);
    Ok(())
}

#[test]
fn open_slides_leave_out_what_a_viewer_does_not_see() -> Tested<()> {
    let inner = concat!(
        "<text:p text:style-name=\"P1\">veiled</text:p>",
        "<text:p>seen<office:annotation><text:p>remark</text:p></office:annotation></text:p>",
    );
    let styles = veil("paragraph", "P1", "text-properties text:display=\"none\"");
    let body = page(&frame("outline", inner));
    assert_eq!(slideshow(&styles, &body)?, vec![on_slide(1, Kind::Paragraph, "seen")]);
    Ok(())
}

#[test]
fn a_linked_title_is_a_heading_and_a_linked_footer_is_left_out() -> Tested<()> {
    let linked = |inner: &str| format!("<draw:a xlink:href=\"https://example.org/\">{inner}</draw:a>");
    let body = [
        linked(&frame("title", &words("Harbor plan"))),
        linked(&frame("footer", &words("Example Works"))),
        linked(&frame("outline", &words("amber"))),
    ];
    let expected = [on_slide(1, Kind::Heading(1), "Harbor plan"), on_slide(1, Kind::Paragraph, "amber")];
    assert_eq!(slideshow("", &page(&body.concat()))?, expected);
    Ok(())
}
