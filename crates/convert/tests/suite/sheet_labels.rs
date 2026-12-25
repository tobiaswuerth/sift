use std::fmt::Write as _;

use crate::excel::{book, book_with, shown, styles_xml};
use crate::office::{Tested, convert};
use crate::open_kit::{boxed, grid, line, spreadsheet};

const LAST_IN_FIRST: u32 = 65;

fn text(at: &str, words: &str) -> String {
    format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{words}</t></is></c>")
}

fn sheet(rows: u32, labels: &[(&str, &str)], merged: &[&str]) -> Tested<Vec<String>> {
    let mut body = "<sheetData>".to_owned();
    for number in 1..=rows {
        let own = labels.iter().filter(|(at, _)| at.trim_start_matches(char::is_alphabetic) == number.to_string());
        let own: String = own.map(|(at, words)| text(at, words)).collect();
        write!(&mut body, "<row r=\"{number}\">{own}<c r=\"Z{number}\"><v>{number}</v></c></row>")?;
    }
    let ranges = merged.iter().map(|range| format!("<mergeCell ref=\"{range}\"/>")).collect::<Vec<_>>().concat();
    write!(&mut body, "</sheetData><mergeCells>{ranges}</mergeCells>")?;
    let blocks = convert("labels.xlsx", book(&[shown("Sums", &body)])?)?;
    Ok(blocks.into_iter().map(|block| block.text).collect())
}

fn second_row(block: &str) -> &str {
    block.lines().nth(2).unwrap_or_default()
}

#[test]
fn a_label_merged_over_many_rows_stands_again_at_the_head_of_every_block() -> Tested<()> {
    let blocks = sheet(200, &[("A1", "Region"), ("A2", "North"), ("A150", "South")], &["A2:A149", "A150:A200"])?;
    let heads: Vec<&str> = blocks.iter().map(|block| second_row(block)).collect();
    assert_eq!(
        heads,
        [
            "<tr><td rowspan=\"64\">North</td><td>2</td></tr>",
            "<tr><td rowspan=\"64\">North</td><td>66</td></tr>",
            "<tr><td rowspan=\"20\">North</td><td>130</td></tr>",
            "<tr><td rowspan=\"7\">South</td><td>194</td></tr>",
        ]
    );
    Ok(())
}

#[test]
fn a_label_that_ends_with_its_block_is_not_said_again() -> Tested<()> {
    let ends = |last: u32| -> Tested<Option<String>> {
        let blocks = sheet(70, &[("A1", "Region"), ("A2", "North")], &[&format!("A2:A{last}")])?;
        Ok(blocks.get(1).cloned())
    };
    let plain = ends(LAST_IN_FIRST)?.ok_or("a second block")?;
    assert!(!plain.contains("North"), "{plain}");
    let longer = ends(LAST_IN_FIRST + 1)?.ok_or("a second block")?;
    assert_eq!(longer.lines().nth(2), Some("| North | 66 |"), "{longer}");
    Ok(())
}

#[test]
fn labels_beside_each_other_and_one_as_wide_as_two_columns_keep_their_columns() -> Tested<()> {
    let labels = [("A1", "Region"), ("B1", "Port"), ("C1", "Pier"), ("A2", "North"), ("B2", "Quay")];
    let blocks = sheet(70, &labels, &["A2:A70", "B2:C70"])?;
    assert_eq!(
        second_row(blocks.get(1).ok_or("a second block")?),
        "<tr><td rowspan=\"5\">North</td><td colspan=\"2\" rowspan=\"5\">Quay</td><td>66</td></tr>"
    );
    Ok(())
}

#[test]
fn a_label_of_the_header_reaches_down_from_the_header_alone() -> Tested<()> {
    let blocks = sheet(70, &[("A1", "Region")], &["A1:A70"])?;
    let second = blocks.get(1).ok_or("a second block")?;
    assert_eq!(second.lines().nth(1), Some("<tr><td rowspan=\"6\">Region</td><td>1</td></tr>"));
    assert_eq!(second_row(second), "<tr><td>66</td></tr>");
    Ok(())
}

#[test]
fn a_long_label_is_said_again_in_short_and_at_most_eight_are() -> Tested<()> {
    let long = "\u{e9}".repeat(100);
    let blocks = sheet(70, &[("A1", "Region"), ("A2", &long)], &["A2:A70"])?;
    let short = "\u{e9}".repeat(62);
    let expected = format!("<tr><td rowspan=\"5\">{short}\u{2026}</td><td>66</td></tr>");
    assert_eq!(second_row(blocks.get(1).ok_or("a second block")?), expected);
    let columns = ["A", "B", "C", "D", "E", "F", "G", "H", "I"];
    let places: Vec<String> = columns.iter().map(|column| format!("{column}2")).collect();
    let labels: Vec<(&str, &str)> = places.iter().zip(columns).map(|(at, words)| (at.as_str(), words)).collect();
    let ranges: Vec<String> = columns.iter().map(|column| format!("{column}2:{column}70")).collect();
    let ranges: Vec<&str> = ranges.iter().map(String::as_str).collect();
    let many = sheet(70, &labels, &ranges)?;
    let said: Vec<String> = columns.iter().take(8).map(|column| format!("<td rowspan=\"5\">{column}</td>")).collect();
    let said = said.concat();
    assert_eq!(second_row(many.get(1).ok_or("a second block")?), format!("<tr>{said}<td>66</td></tr>"));
    Ok(())
}

#[test]
fn an_open_sheet_says_a_merged_label_again_too() -> Tested<()> {
    let label = "<table:table-cell table:number-rows-spanned=\"69\"><text:p>North</text:p></table:table-cell>";
    let rows: String =
        (3..=70).map(|number| line(&format!("<table:covered-table-cell/>{}", boxed(&number.to_string())))).collect();
    let first = [line(&[boxed("Region"), boxed("Sum")].concat()), line(&format!("{label}{}", boxed("2")))].concat();
    let blocks = spreadsheet("", &grid("Sums", &format!("{first}{rows}")))?;
    let second = blocks.get(1).ok_or("a second block")?;
    assert_eq!(second_row(&second.text), "<tr><td rowspan=\"5\">North</td><td>66</td></tr>");
    Ok(())
}

fn formatted(id: u32, value: &str) -> Tested<String> {
    let styles = styles_xml(&format!("<cellXfs count=\"1\"><xf numFmtId=\"{id}\"/></cellXfs>"));
    let body = format!("<sheetData><row r=\"1\"><c r=\"A1\" s=\"0\"><v>{value}</v></c></row></sheetData>");
    let blocks = convert("dates.xlsx", book_with(&[shown("Dates", &body)], None, Some(&styles))?)?;
    Ok(blocks.into_iter().map(|block| block.text.lines().next().unwrap_or_default().to_owned()).collect())
}

#[test]
fn the_formats_whose_look_depends_on_the_language_of_the_spreadsheet_show_a_date_or_a_time() -> Tested<()> {
    for id in [27, 28, 29, 30, 31, 36, 50, 51, 54, 57, 58] {
        assert_eq!(formatted(id, "45000")?, "| 2023-03-15 |", "{id}");
    }
    assert_eq!(formatted(32, "0.75")?, "| 18:00 |");
    assert_eq!(formatted(33, "0.75")?, "| 18:00:00 |");
    for id in [34, 35, 52, 53, 55, 56] {
        let read = [formatted(id, "45000")?, formatted(id, "0.75")?, formatted(id, "1")?];
        assert_eq!(read, ["| 2023-03-15 |", "| 18:00:00 |", "| 1900-01-01 |"], "{id}");
    }
    for id in [23, 26, 59, 81] {
        assert_eq!(formatted(id, "45000")?, "| 45000 |", "{id}");
    }
    Ok(())
}

#[test]
fn a_label_is_said_again_whole_up_to_128_bytes() -> Tested<()> {
    let again = |bytes: usize| -> Tested<bool> {
        let blocks = sheet(70, &[("A1", "Region"), ("A2", &"n".repeat(bytes))], &["A2:A70"])?;
        Ok(blocks.get(1).ok_or("a second block")?.contains(&"n".repeat(128)))
    };
    assert_eq!((again(128)?, again(129)?), (true, false));
    Ok(())
}

#[test]
fn labels_that_have_ended_take_no_place_from_one_that_goes_on() -> Tested<()> {
    let ended = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let cells = ended.map(|column| format!("{column}2"));
    let labels: Vec<(&str, &str)> = cells.iter().map(|at| (at.as_str(), "Gone")).chain([("I100", "North")]).collect();
    let merged = ended.map(|column| format!("{column}2:{column}129"));
    let merged: Vec<&str> = merged.iter().map(String::as_str).chain(["I100:I200"]).collect();
    let blocks = sheet(200, &labels, &merged)?;
    assert!(blocks.get(2).ok_or("a third block")?.contains("North"), "{blocks:?}");
    Ok(())
}
