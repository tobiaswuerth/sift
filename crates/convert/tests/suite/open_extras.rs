use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::excel::at;
use crate::html_text::block;
use crate::office::Tested;
use crate::open_kit::{body_of, boxed, grid, line, refusal_of, slideshow, spreadsheet, text_document, words};

const TOO_REPEATED: &str = "a table repeats a row or a cell more often than the converter reads";
const FLOOD: &str = "the file holds more text than the converter returns";

fn on_slide(number: u32, kind: Kind, text: &str) -> Piece {
    Piece { place: Some(Place::Slide(number)), ..block(kind, text) }
}

fn frame(class: &str, inner: &str) -> String {
    format!("<draw:frame presentation:class=\"{class}\"><draw:text-box>{inner}</draw:text-box></draw:frame>")
}

fn repeating() -> String {
    let cell = format!("<table:table-cell table:number-columns-repeated=\"2\">{}</table:table-cell>", words("k"));
    grid("T", &format!("<table:table-row table:number-rows-repeated=\"2\">{cell}</table:table-row>"))
}

fn repeated_cell(times: u32) -> String {
    format!("<table:table-cell table:number-columns-repeated=\"{times}\"/>")
}

fn repeated_row(times: u32) -> String {
    format!("<table:table-row table:number-rows-repeated=\"{times}\"/>")
}

#[test]
fn open_comments_on_a_slide_give_nothing() -> Tested<()> {
    let comment = "<office:annotation><text:p>remark</text:p></office:annotation>";
    let inside = frame("outline", &words(&format!("seen{comment}")));
    let body = format!("<draw:page>{comment}{inside}</draw:page>");
    assert_eq!(slideshow("", &body)?, vec![on_slide(1, Kind::Paragraph, "seen")]);
    Ok(())
}

#[test]
fn open_picture_titles_and_descriptions_give_nothing() -> Tested<()> {
    let body = concat!(
        "<text:p>a<draw:frame><draw:image/><svg:title>Logo</svg:title>",
        "<svg:desc>A drawn lantern</svg:desc></draw:frame>b</text:p>",
    );
    assert_eq!(text_document("", body)?, vec![block(Kind::Paragraph, "ab")]);
    let slide = "<draw:page><draw:frame><draw:image/><svg:title>Logo</svg:title></draw:frame></draw:page>";
    assert_eq!(slideshow("", slide)?, Vec::new());
    Ok(())
}

#[test]
fn open_text_and_slide_tables_repeat_their_cells_and_rows() -> Tested<()> {
    let markdown = "| k | k |\n| --- | --- |\n| k | k |";
    assert_eq!(text_document("", &repeating())?, vec![block(Kind::Table, markdown)]);
    let slide = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", repeating());
    assert_eq!(slideshow("", &slide)?, vec![on_slide(1, Kind::Table, markdown)]);
    Ok(())
}

#[test]
fn open_table_repeats_up_to_the_limit_are_read() -> Tested<()> {
    let body = [grid("R", &repeated_row(16_384)), grid("C", &line(&repeated_cell(16_384))), words("end")].concat();
    let read = text_document("", &body)?;
    let last = read.last().map(|piece| piece.text.clone());
    assert_eq!(last, Some("end".to_owned()));
    Ok(())
}

#[test]
fn open_table_repeats_beyond_the_limit_refuse_the_file() -> Tested<()> {
    let refused = |rows: &str| refusal_of("repeats.odt", body_of("text", "", &grid("T", rows))?);
    assert_eq!(refused(&repeated_row(16_385))?, TOO_REPEATED);
    assert_eq!(refused(&line(&repeated_cell(16_385)))?, TOO_REPEATED);
    Ok(())
}

#[test]
fn open_grouped_shapes_are_read_each_by_its_own_class() -> Tested<()> {
    let inner = [frame("title", &words("Grouped title")), frame("footer", &words("foot"))].concat();
    let body = format!(
        "<draw:page><draw:g><draw:g>{inner}</draw:g>{}</draw:g>{}</draw:page>",
        frame("outline", &words("body")),
        frame("subtitle", &words("after"))
    );
    let expected = vec![
        on_slide(1, Kind::Heading(1), "Grouped title"),
        on_slide(1, Kind::Paragraph, "body"),
        on_slide(1, Kind::Heading(2), "after"),
    ];
    assert_eq!(slideshow("", &body)?, expected);
    Ok(())
}

#[test]
fn open_hidden_rows_are_not_read_at_all() -> Tested<()> {
    let long = format!(
        "<table:table-row table:visibility=\"collapse\">\
         <table:table-cell table:number-columns-repeated=\"1025\">{}</table:table-cell></table:table-row>",
        words(&"x".repeat(1024))
    );
    let rows = [long, line(&boxed("Head"))].concat();
    let expected = vec![at("S", 2..=2, Kind::Table, "| Head |\n| --- |")];
    assert_eq!(spreadsheet("", &grid("S", &rows))?, expected);
    Ok(())
}

#[test]
fn open_rows_repeated_into_a_flood_are_refused_at_once() -> Tested<()> {
    let row = format!(
        "<table:table-row table:number-rows-repeated=\"1048576\">\
         <table:table-cell table:number-columns-repeated=\"16384\">{}</table:table-cell></table:table-row>",
        words("x")
    );
    let bytes = body_of("spreadsheet", "", &grid("S", &row))?;
    assert_eq!(refusal_of("flood.ods", bytes)?, FLOOD);
    Ok(())
}

#[test]
fn open_cells_with_no_spaces_to_repeat_give_no_space() -> Tested<()> {
    let rows = line(&boxed("x<text:s text:c=\"0\"/>y"));
    assert_eq!(spreadsheet("", &grid("S", &rows))?, vec![at("S", 1..=1, Kind::Table, "| xy |\n| --- |")]);
    Ok(())
}
