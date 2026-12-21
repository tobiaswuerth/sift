use std::fmt::Write as _;

use sift_core::text::Kind;

use crate::office::{Tested, convert};
use crate::office_excel::{attr, book_1904, book_with, column, formats_xml, shown, styles_xml};

fn styled_bytes(formats: &[&str], values: &[&str]) -> Tested<Vec<u8>> {
    let mut header = String::new();
    let mut row = String::new();
    for (index, value) in values.iter().enumerate() {
        let col = column(index);
        let number = index.saturating_add(1);
        write!(&mut header, "<c r=\"{col}1\"><v>{number}</v></c>")?;
        write!(&mut row, "<c r=\"{col}2\" s=\"{number}\"><v>{}</v></c>", attr(value))?;
    }
    let body = format!("<sheetData><row r=\"1\">{header}</row><row r=\"2\">{row}</row></sheetData>");
    let sheets = [shown("Formats", &body)];
    book_with(&sheets, None, Some(&formats_xml(formats)?))
}

fn line(formats: &[&str], values: &[&str]) -> Tested<String> {
    let blocks = convert("formats.xlsx", styled_bytes(formats, values)?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    let Some(last) = block.text.lines().last() else { return Err("a line".into()) };
    assert_eq!(block.kind, Kind::Table);
    Ok(last.to_owned())
}

fn builtin_line(ids: &[u32], values: &[&str]) -> Tested<String> {
    let mut xfs = String::from("<xf numFmtId=\"0\"/>");
    let mut header = String::new();
    let mut row = String::new();
    for (index, (id, value)) in ids.iter().zip(values).enumerate() {
        let col = column(index);
        let number = index.saturating_add(1);
        write!(&mut xfs, "<xf numFmtId=\"{id}\"/>")?;
        write!(&mut header, "<c r=\"{col}1\"><v>{number}</v></c>")?;
        write!(&mut row, "<c r=\"{col}2\" s=\"{number}\"><v>{}</v></c>", attr(value))?;
    }
    let styles = styles_xml(&format!(
        "<cellStyleXfs count=\"1\"><xf numFmtId=\"0\"/></cellStyleXfs><cellXfs count=\"{}\">{xfs}</cellXfs>",
        ids.len().saturating_add(1)
    ));
    let body = format!("<sheetData><row r=\"1\">{header}</row><row r=\"2\">{row}</row></sheetData>");
    let sheets = [shown("Builtins", &body)];
    let blocks = convert("builtins.xlsx", book_with(&sheets, None, Some(&styles))?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    let Some(last) = block.text.lines().last() else { return Err("a line".into()) };
    Ok(last.to_owned())
}

#[test]
fn excel_numbers_follow_decimals_grouping_percent_and_scaling() -> Tested<()> {
    assert_eq!(line(&["0"], &["12.6"])?, "| 13 |");
    assert_eq!(line(&["0.00"], &["12.5"])?, "| 12.50 |");
    assert_eq!(line(&["#,##0"], &["1234567.8"])?, "| 1,234,568 |");
    assert_eq!(line(&["#,##0.00"], &["1234.5"])?, "| 1,234.50 |");
    assert_eq!(line(&["0%"], &["0.123"])?, "| 12% |");
    assert_eq!(line(&["0.00%"], &["0.1234"])?, "| 12.34% |");
    assert_eq!(line(&["#,##0,"], &["1234567"])?, "| 1,235 |");
    assert_eq!(line(&["000"], &["5"])?, "| 005 |");
    assert_eq!(line(&["0.0#"], &["12.5"])?, "| 12.5 |");
    assert_eq!(line(&[".00"], &["0.5"])?, "| .50 |");
    assert_eq!(line(&["0.??"], &["12.346"])?, "| 12.35 |");
    assert_eq!(line(&["0.0,0"], &["12.345"])?, "| 12.35 |");
    assert_eq!(line(&["0.0.0"], &["12.3"])?, "| 12.30 |");
    Ok(())
}

#[test]
fn excel_numbers_follow_exponents_sections_and_text_marks() -> Tested<()> {
    assert_eq!(line(&["0.00E+00"], &["12345"])?, "| 1.23E+04 |");
    assert_eq!(line(&["0.00E-00"], &["12345"])?, "| 1.23E04 |");
    assert_eq!(line(&["0.00E-00"], &["0.000012345"])?, "| 1.23E-05 |");
    assert_eq!(line(&["##0.0E+0"], &["12345"])?, "| 1.2E+4 |");
    assert_eq!(line(&["0.00E+00E+"], &["12345"])?, "| 1.23E+04 |");
    assert_eq!(line(&["0.00;(0.00)"], &["-12.5"])?, "| (12.50) |");
    assert_eq!(line(&["0.00;[Red](0.00)"], &["-12.5"])?, "| (12.50) |");
    assert_eq!(line(&["0.00"], &["-12.5"])?, "| -12.50 |");
    assert_eq!(line(&["0;0;General"], &["0"])?, "| 0 |");
    assert_eq!(line(&["0;0;Zero"], &["0"])?, "| Zero |");
    assert_eq!(line(&["0@\"!\""], &["12"])?, "| 12! |");
    assert_eq!(line(&["0E"], &["12"])?, "| 12E |");
    assert_eq!(line(&["0kg"], &["12"])?, "| 12kg |");
    Ok(())
}

#[test]
fn excel_number_formats_keep_literals_and_skip_fills_and_colours() -> Tested<()> {
    assert_eq!(line(&["\"$\"#,##0.00"], &["1234.5"])?, "| $1,234.50 |");
    assert_eq!(line(&["$#,##0.00"], &["1234.5"])?, "| $1,234.50 |");
    assert_eq!(line(&["0\\-"], &["12"])?, "| 12- |");
    assert_eq!(line(&["0_ 1"], &["12"])?, "| 12 1 |");
    assert_eq!(line(&["0* "], &["12"])?, "| 12 |");
    assert_eq!(line(&["[Blue]0"], &["12"])?, "| 12 |");
    assert_eq!(line(&["0[Red"], &["12"])?, "| 12 |");
    assert_eq!(line(&["[$€-407]0.00"], &["12.5"])?, "| €12.50 |");
    assert_eq!(line(&["[$£]0"], &["5"])?, "| £5 |");
    assert_eq!(line(&["0\"abc"], &["12"])?, "| 12abc |");
    assert_eq!(line(&["0\\"], &["12"])?, "| 12 |");
    assert_eq!(line(&["0_"], &["12"])?, "| 12 |");
    assert_eq!(line(&["0*"], &["12"])?, "| 12 |");
    Ok(())
}

#[test]
fn excel_general_formats_and_empty_sections_leave_what_the_sheet_shows() -> Tested<()> {
    assert_eq!(line(&["General"], &["0"])?, "| 0 |");
    assert_eq!(line(&["general"], &["12"])?, "| 12 |");
    assert_eq!(line(&["General"], &["12.5"])?, "| 12.5 |");
    assert_eq!(line(&["General"], &["-12.5"])?, "| -12.5 |");
    assert_eq!(line(&[""], &["12.5"])?, "| 12.5 |");
    let blank = convert("formats.xlsx", styled_bytes(&["0.00;"], &["-1.25"])?)?;
    let Some(empty_block) = blank.first() else { return Err("a header".into()) };
    assert_eq!(empty_block.text, "| 1 |\n| --- |");
    let hidden = convert("formats.xlsx", styled_bytes(&["#"], &["0"])?)?;
    let Some(head_block) = hidden.first() else { return Err("a header".into()) };
    assert_eq!(head_block.text, "| 1 |\n| --- |");
    let styles = styles_xml("<cellXfs count=\"1\"><xf/></cellXfs>");
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"0\"><v>12.5</v></c></row></sheetData>";
    let sheets = [shown("Default", body)];
    let blocks = convert("default.xlsx", book_with(&sheets, None, Some(&styles))?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| 12.5 |\n| --- |");
    Ok(())
}

#[test]
fn excel_dates_follow_year_month_and_day_formats() -> Tested<()> {
    assert_eq!(line(&["yyyy-mm-dd"], &["45000"])?, "| 2023-03-15 |");
    assert_eq!(line(&["yy"], &["45000"])?, "| 23 |");
    assert_eq!(line(&["m"], &["45000"])?, "| 3 |");
    assert_eq!(line(&["mm"], &["45000"])?, "| 03 |");
    assert_eq!(line(&["mmm"], &["45000"])?, "| Mar |");
    assert_eq!(line(&["mmmm"], &["45000"])?, "| March |");
    assert_eq!(line(&["mmmmm"], &["45000"])?, "| M |");
    assert_eq!(line(&["d"], &["44927"])?, "| 1 |");
    assert_eq!(line(&["dd"], &["44927"])?, "| 01 |");
    Ok(())
}

#[test]
fn excel_dates_follow_weekdays_and_the_1900_leap_day() -> Tested<()> {
    assert_eq!(line(&["ddd"], &["44927"])?, "| Sun |");
    assert_eq!(line(&["dddd"], &["44927"])?, "| Sunday |");
    assert_eq!(line(&["yyyy-mm-dd"], &["60"])?, "| 1900-02-29 |");
    assert_eq!(line(&["yyyy-mm-dd"], &["1"])?, "| 1900-01-01 |");
    assert_eq!(line(&["yyyy-mm-dd"], &["61"])?, "| 1900-03-01 |");
    assert_eq!(line(&["dddd dd"], &["2"])?, "| Tuesday 02 |");
    Ok(())
}

#[test]
fn excel_date_formats_keep_quoted_escaped_and_skipped_literals() -> Tested<()> {
    assert_eq!(line(&["yyyy.mm.dd"], &["45000"])?, "| 2023.03.15 |");
    assert_eq!(line(&["yyyy a"], &["45000"])?, "| 2023 a |");
    assert_eq!(line(&["yyyy \"abc"], &["45000"])?, "| 2023 abc |");
    assert_eq!(line(&["yyyy [Red"], &["45000"])?, "| 2023 |");
    assert_eq!(line(&["yyyy [hx]"], &["45000"])?, "| 2023 |");
    assert_eq!(line(&["yyyy\\"], &["45000"])?, "| 2023 |");
    assert_eq!(line(&["yyyy_"], &["45000"])?, "| 2023 |");
    assert_eq!(line(&["yyyy*"], &["45000"])?, "| 2023 |");
    assert_eq!(line(&["yyyy\"Q\"\\q"], &["45000"])?, "| 2023Qq |");
    assert_eq!(line(&["yyyy_/-yyyy"], &["45000"])?, "| 2023 -2023 |");
    assert_eq!(line(&["yyyy*x-yyyy"], &["45000"])?, "| 2023-2023 |");
    Ok(())
}

#[test]
fn excel_minutes_seconds_and_fractions_follow_the_positions() -> Tested<()> {
    assert_eq!(line(&["yyyy-mm-dd h:mm"], &["45000.500694444444"])?, "| 2023-03-15 12:01 |");
    assert_eq!(line(&["mm:ss"], &["45000.500347222222"])?, "| 00:30 |");
    assert_eq!(line(&["ss."], &["45000.500347222222"])?, "| 30. |");
    assert_eq!(line(&["ss.00"], &["45000.500353009259"])?, "| 30.50 |");
    assert_eq!(line(&["hh:mm:ss.0"], &["45000.500353009259"])?, "| 12:00:30.5 |");
    assert_eq!(line(&["hh:mm:ss.000"], &["45000.500353009259"])?, "| 12:00:30.500 |");
    assert_eq!(line(&["hh:mm:ss.0000"], &["45000.500353009259"])?, "| 12:00:30.500 |");
    assert_eq!(line(&["yyyy-mm-dd hh:mm:ss"], &["45000.99999999"])?, "| 2023-03-16 00:00:00 |");
    assert_eq!(line(&["h:mm AM/PM"], &["0"])?, "| 12:00 AM |");
    assert_eq!(line(&["hh:mm"], &["0"])?, "| 00:00 |");
    assert_eq!(line(&["hh:mm:ss"], &["45000.75"])?, "| 18:00:00 |");
    Ok(())
}

#[test]
fn excel_elapsed_times_and_meridiem_styles_follow_the_format() -> Tested<()> {
    assert_eq!(line(&["[h]"], &["0.25"])?, "| 6 |");
    assert_eq!(line(&["[hh]"], &["0.25"])?, "| 06 |");
    assert_eq!(line(&["[m]"], &["0.25"])?, "| 360 |");
    assert_eq!(line(&["[m]:ss"], &["0.25"])?, "| 360:00 |");
    assert_eq!(line(&["[s]"], &["0.25"])?, "| 21600 |");
    assert_eq!(line(&["[h]:mm:ss"], &["1.5"])?, "| 36:00:00 |");
    assert_eq!(
        line(&["h:mm AM/PM", "h:mm am/pm", "h A/P", "h a/p"], &["0.25"; 4])?,
        "| 6:00 AM | 6:00 am | 6 A | 6 a |"
    );
    assert_eq!(
        line(&["h:mm AM/PM", "h:mm am/pm", "h A/P", "h a/p"], &["0.75"; 4])?,
        "| 6:00 PM | 6:00 pm | 6 P | 6 p |"
    );
    assert_eq!(line(&["hh:mm:ss AM/PM"], &["45000.500694444444"])?, "| 12:01:00 PM |");
    Ok(())
}

#[test]
fn excel_1904_workbooks_count_days_from_1904() -> Tested<()> {
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>0</v></c></row></sheetData>";
    let sheets = [shown("Date", body)];
    let bytes = book_1904(&sheets, None, Some(&formats_xml(&["yyyy-mm-dd"])?))?;
    let blocks = convert("date.xlsx", bytes)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| 1904-01-01 |\n| --- |");
    Ok(())
}

#[test]
fn excel_builtin_number_formats_are_rendered() -> Tested<()> {
    let ids = [1, 2, 3, 4, 9, 10, 11, 14, 20, 22, 37, 39, 46, 48, 999];
    let values = [
        "12.6", "12.6", "1234.6", "1234.6", "0.123", "0.1234", "12345", "45000", "45000.5", "45000.5", "-1234",
        "-12.5", "1.5", "12345", "12.5",
    ];
    let expected = "| 13 | 12.60 | 1,235 | 1,234.60 | 12% | 12.34% | 1.23E+04 | 03-15-23 | 12:00 | 3/15/23 12:00 | (1,234) | (12.50) | 36:00:00 | 1.2E+4 | 12.5 |";
    assert_eq!(builtin_line(&ids, &values)?, expected);
    Ok(())
}
