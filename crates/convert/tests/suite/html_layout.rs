use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::{block, page, prose};
use crate::office::Tested;

const DOCKS: &str = "<table><tr><td>Ferry</td><td>Dock</td></tr><tr><td>Mira</td><td>North</td></tr></table>";
const DOCKS_READ: &str = "| Ferry | Dock |\n| --- | --- |\n| Mira | North |";
const DEEPEST: usize = 32;
const MOST_PIECES: usize = 1 << 18;
const TOO_MANY_PIECES: &str = "the file holds more blocks than the converter returns";

fn heading(level: u8, text: &str) -> Piece {
    block(Kind::Heading(level), text)
}

fn entry(text: &str) -> Piece {
    block(Kind::Item, text)
}

fn table(text: &str) -> Piece {
    block(Kind::Table, text)
}

fn framed(first: &str) -> String {
    format!("<table><tr><td>a</td><td>{first}</td></tr><tr><td>c</td><td>d</td></tr></table>")
}

#[test]
fn a_page_inside_a_table_of_one_cell_keeps_its_headings_lists_and_paragraphs() -> Tested<()> {
    let inside = "<h1>Harbor</h1><p>First.</p><p>Second.</p><ul><li>one</li><li>two</li></ul>tail";
    let expected = [heading(1, "Harbor"), prose("First."), prose("Second."), entry("one"), entry("two"), prose("tail")];
    assert_eq!(page(&format!("<table><tr><td>{inside}</td></tr></table>"))?, expected);
    assert_eq!(page(&format!("<table><tr><td>{inside}"))?, expected);
    assert_eq!(page(&format!("<table><tr><td></td></tr><tr><td>{inside}</td></tr></table>"))?, expected);
    Ok(())
}

#[test]
fn a_table_whose_cells_hold_headings_lists_or_several_paragraphs_is_read_cell_by_cell() -> Tested<()> {
    let around = |held: &[Piece]| [&[prose("a")], held, &[prose("c"), prose("d")]].concat();
    assert_eq!(page(&framed("<h3>Tides</h3>low"))?, around(&[heading(3, "Tides"), prose("low")]));
    assert_eq!(page(&framed("<ol><li>low</ol>"))?, around(&[entry("1. low")]));
    assert_eq!(page(&framed("<dl><dt>low<dd>1 m</dl>"))?, around(&[entry("low"), entry("1 m")]));
    assert_eq!(page(&framed("<p>low</p><p>high</p>"))?, around(&[prose("low"), prose("high")]));
    assert_eq!(page(&framed("<p>low<p>high<p>slack"))?, around(&[prose("low"), prose("high"), prose("slack")]));
    let last = "<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td><h2>Tides</h2></td></tr></table>";
    assert_eq!(page(last)?, [prose("a"), prose("b"), prose("c"), heading(2, "Tides")]);
    Ok(())
}

#[test]
fn a_cell_of_one_paragraph_or_of_loose_lines_leaves_a_table_a_table() -> Tested<()> {
    for held in [
        "<p>low tide</p>",
        "<p>low</p>tide",
        "low<p>tide</p>",
        "<div>low</div><div>tide</div>",
        "low<br>tide",
        "<p></p><p>low tide</p><p> </p>",
        "<h2></h2>low tide<ul><li></li></ul>",
        "<pre>low tide</pre>",
        "<pre>low</pre>tide",
    ] {
        let expected = [table("| a | low tide |\n| --- | --- |\n| c | d |")];
        assert_eq!(page(&framed(held))?, expected, "{held}");
    }
    let shared =
        "<table><tr><td><p>a</p></td><td><p>b</p></td></tr><tr><td><p>c</p></td><td><p>d</p></td></tr></table>";
    assert_eq!(page(shared)?, [table("| a | b |\n| --- | --- |\n| c | d |")]);
    Ok(())
}

#[test]
fn a_table_inside_a_layout_is_a_table_of_its_own() -> Tested<()> {
    let expected = [heading(2, "Docks"), table(DOCKS_READ), prose("after")];
    let inside = format!("<h2>Docks</h2>{DOCKS}after");
    let once = format!("<table><tr><td>{inside}</td></tr></table>");
    assert_eq!(page(&once)?, expected);
    assert_eq!(page(&format!("<table><tr><td>{once}</td></tr></table>"))?, expected);
    let beside = [&[prose("a")], &expected[..], &[prose("c"), prose("d")]].concat();
    assert_eq!(page(&framed(&inside))?, beside);
    assert_eq!(page(&framed(&once))?, beside);
    assert_eq!(page(&framed(DOCKS))?, [prose("a"), table(DOCKS_READ), prose("c"), prose("d")]);
    Ok(())
}

#[test]
fn tables_beyond_the_deepest_one_are_text_of_the_cell_around_them() -> Tested<()> {
    let nested =
        |depth: usize| format!("{}{DOCKS}{}", "<table><tr><td>".repeat(depth), "</td></tr></table>".repeat(depth));
    let after = |depth: usize| page(&format!("{}<p>after</p>", nested(depth)));
    assert_eq!(after(DEEPEST - 1)?, [table(DOCKS_READ), prose("after")]);
    let texts = ["Ferry", "Dock", "Mira", "North", "after"].map(prose);
    assert_eq!(after(DEEPEST)?, texts);
    assert_eq!(after(DEEPEST + 3)?, texts);
    Ok(())
}

#[test]
fn the_title_of_a_page_is_not_said_again_by_its_layout() -> Tested<()> {
    let html = "<title>Harbor</title><table><tr><td><h1>Harbor</h1><p>First.</p></td></tr></table>";
    assert_eq!(page(html)?, [heading(1, "Harbor"), prose("First.")]);
    let both = format!("<title>Harbor</title>{}", framed("<h1>Harbor</h1>"));
    assert_eq!(page(&both)?, [heading(1, "Harbor"), prose("a"), prose("c"), prose("d")]);
    Ok(())
}

#[test]
fn a_table_with_header_cells_stays_a_table_whatever_its_cells_hold() -> Tested<()> {
    let of = |held: &str| {
        format!("<table><tr><th>Dock</th><th>Rules</th></tr><tr><td>North</td><td>{held}</td></tr></table>")
    };
    let read = |said: &str| [table(&format!("| Dock | Rules |\n| --- | --- |\n| North | {said} |"))];
    assert_eq!(page(&of("<ul><li>moor<li>pay</ul>"))?, read("moor pay"));
    assert_eq!(page(&of("<h4>Fees</h4><p>two</p><p>three</p>"))?, read("Fees two three"));
    assert_eq!(page(&of(DOCKS))?, read("Ferry Dock Mira North"));
    let rows =
        "<table><tr><TH>Fees</TH><td><p>two</p><p>three</p></td></tr><tr><th>Rules</th><td>pay</td></tr></table>";
    assert_eq!(page(rows)?, [table("| Fees | two three |\n| --- | --- |\n| Rules | pay |")]);
    let column = "<table><tr><th>Harbor</th></tr><tr><td><h2>Tides</h2><p>low</p></td></tr></table>";
    assert_eq!(page(column)?, [prose("Harbor"), heading(2, "Tides"), prose("low")]);
    Ok(())
}

#[test]
fn a_header_cell_behind_the_first_layout_changes_nothing_for_the_tables_inside() -> Tested<()> {
    let html = format!("<table><tr><td><h2>Tides</h2></td></tr><tr><th>Docks</th><td>{DOCKS}</td></tr></table>");
    assert_eq!(page(&html)?, [heading(2, "Tides"), prose("Docks"), table(DOCKS_READ)]);
    Ok(())
}

fn numbered(rows: usize) -> String {
    (1..=rows).map(|row| format!("<tr><td>{row}</td><td>x</td></tr>")).collect::<Vec<_>>().concat()
}

#[test]
fn the_first_sixty_four_rows_say_whether_a_table_is_one() -> Tested<()> {
    let listed = |before: usize| {
        page(&format!("<table>{}<tr><td><ul><li>low<li>high</ul></td><td>y</td></tr></table>", numbered(before)))
    };
    let laid = listed(64)?;
    assert_eq!((laid.len(), laid.first()), (131, Some(&prose("1"))));
    assert_eq!(laid.get(128..), Some(&[entry("low"), entry("high"), prose("y")][..]));
    let kept = listed(65)?;
    assert_eq!(kept.iter().map(|piece| piece.kind).collect::<Vec<_>>(), [Kind::Table, Kind::Table]);
    assert_eq!(kept.last(), Some(&table("| 1 | x |\n| --- | --- |\n| low high | y |")));
    let inner = page(&format!("<table>{}<tr><td>{DOCKS}</td><td>y</td></tr></table>", numbered(65)))?;
    assert_eq!(inner.last(), Some(&table("| 1 | x |\n| --- | --- |\n| Ferry Dock Mira North | y |")));
    Ok(())
}

#[test]
fn a_table_of_long_cells_is_one_as_soon_as_a_piece_of_it_is_full() -> Tested<()> {
    let long = "tide ".repeat(8 << 10);
    let html = format!(
        "<table><tr><td>{long}</td><td>b</td></tr><tr><td>{long}</td><td>c</td></tr><tr><td><h2>d</h2></td><td>e</td></tr></table>"
    );
    let kinds: Vec<Kind> = page(&html)?.iter().map(|piece| piece.kind).collect();
    assert_eq!(kinds, [Kind::Table, Kind::Table]);
    let short = "tide ".repeat(4 << 10);
    let first = page(&html.replace(&long, &short))?;
    assert_eq!(first.len(), 6);
    Ok(())
}

#[test]
fn many_empty_cells_fill_a_piece_of_a_table_too() -> Tested<()> {
    let empty = format!("<tr>{}</tr>", "<td>".repeat(1_000));
    let rows = |count: usize| page(&format!("<table>{}<tr><td><h2>d</h2><td>e</table>", empty.repeat(count)));
    assert_eq!(rows(1)?, [heading(2, "d"), prose("e")]);
    let kinds: Vec<Kind> = rows(2)?.iter().map(|piece| piece.kind).collect();
    assert_eq!(kinds, [Kind::Table]);
    Ok(())
}

#[test]
fn text_between_the_cells_of_a_layout_stands_before_what_is_still_held() -> Tested<()> {
    let html = "<table><caption>Docks</caption><tr><td>a</td><td>b</td></tr>stray<tr><td>c</td><td><h2>d</h2></td></tr>late</table>";
    let expected = [prose("Docks"), prose("stray"), prose("a"), prose("b"), prose("c"), heading(2, "d"), prose("late")];
    assert_eq!(page(html)?, expected);
    Ok(())
}

fn twice(rows: usize) -> Tested<Vec<Piece>> {
    let rows = "<tr><td>".repeat(rows);
    page(&format!("<table>{rows}<tr><td><table>{rows}"))
}

fn refusal(read: Tested<Vec<Piece>>) -> Option<String> {
    read.err().map(|fault| fault.to_string())
}

#[test]
fn the_rows_that_tables_inside_tables_hold_together_are_bounded() -> Tested<()> {
    assert_eq!(twice(MOST_PIECES / 2 - 1)?, []);
    Ok(())
}

#[test]
fn more_rows_than_that_in_two_tables_together_are_refused() {
    assert_eq!(refusal(twice(MOST_PIECES / 2 + 1)).as_deref(), Some(TOO_MANY_PIECES));
}

#[test]
fn a_cell_holds_as_many_pieces_as_a_file_may_give() -> Tested<()> {
    assert_eq!(page(&format!("<table><tr><td>a<td>{}", "<div>b".repeat(MOST_PIECES - 1)))?.len(), MOST_PIECES);
    Ok(())
}

#[test]
fn a_cell_that_holds_one_piece_more_is_refused() {
    let read = page(&format!("<table><tr><td>a<td>{}", "<div>b".repeat(MOST_PIECES)));
    assert_eq!(refusal(read).as_deref(), Some(TOO_MANY_PIECES));
}
