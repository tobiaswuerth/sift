use std::fmt::Write as _;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Files, Tested, convert};

pub(crate) struct BookSheet<'a> {
    pub(crate) name: &'a str,
    pub(crate) body: &'a str,
    pub(crate) hidden: bool,
}

pub(crate) const fn shown<'a>(name: &'a str, body: &'a str) -> BookSheet<'a> {
    BookSheet { name, body, hidden: false }
}

pub(crate) const fn hidden<'a>(name: &'a str, body: &'a str) -> BookSheet<'a> {
    BookSheet { name, body, hidden: true }
}

pub(crate) fn attr(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

pub(crate) fn worksheet(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">{body}</worksheet>"
    )
}

#[derive(Clone, Copy)]
enum Era {
    Standard,
    From1904,
}

fn workbook_xml(sheets: &[BookSheet<'_>], era: Era) -> Tested<String> {
    let date1904 = match era {
        Era::Standard => "0",
        Era::From1904 => "1",
    };
    let mut body = String::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index.saturating_add(1);
        let state = if sheet.hidden { " state=\"hidden\"" } else { "" };
        write!(&mut body, "<sheet name=\"{}\" sheetId=\"{number}\" r:id=\"rId{number}\"{state}/>", attr(sheet.name))?;
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><workbookPr date1904=\"{date1904}\"/><sheets>{body}</sheets></workbook>"
    ))
}

fn rels_xml(count: usize) -> Tested<String> {
    let mut body = String::new();
    for number in 1..=count {
        write!(
            &mut body,
            "<Relationship Id=\"rId{number}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{number}.xml\"/>"
        )?;
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{body}</Relationships>"
    ))
}

fn build(sheets: &[BookSheet<'_>], shared: Option<&str>, styles: Option<&str>, era: Era) -> Tested<Vec<u8>> {
    let mut files = Files::new()
        .with("xl/workbook.xml", &workbook_xml(sheets, era)?)
        .with("xl/_rels/workbook.xml.rels", &rels_xml(sheets.len())?);
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index.saturating_add(1);
        files = files.with(&format!("xl/worksheets/sheet{number}.xml"), &worksheet(sheet.body));
    }
    if let Some(body) = shared {
        files = files.with("xl/sharedStrings.xml", body);
    }
    if let Some(body) = styles {
        files = files.with("xl/styles.xml", body);
    }
    files.zipped()
}

pub(crate) fn book(sheets: &[BookSheet<'_>]) -> Tested<Vec<u8>> {
    build(sheets, None, None, Era::Standard)
}

pub(crate) fn book_with(sheets: &[BookSheet<'_>], shared: Option<&str>, styles: Option<&str>) -> Tested<Vec<u8>> {
    build(sheets, shared, styles, Era::Standard)
}

pub(crate) fn book_1904(sheets: &[BookSheet<'_>], shared: Option<&str>, styles: Option<&str>) -> Tested<Vec<u8>> {
    build(sheets, shared, styles, Era::From1904)
}

pub(crate) fn shared_xml(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">{body}</sst>"
    )
}

pub(crate) fn styles_xml(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\n{body}\n</styleSheet>"
    )
}

pub(crate) fn formats_xml(formats: &[&str]) -> Tested<String> {
    let mut customs = String::new();
    let mut cells = String::from("<xf numFmtId=\"0\"/>");
    for (index, code) in formats.iter().enumerate() {
        let id = index.saturating_add(164);
        write!(&mut customs, "<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", attr(code))?;
        write!(&mut cells, "<xf numFmtId=\"{id}\"/>")?;
    }
    Ok(styles_xml(&format!(
        "<numFmts count=\"{}\">{customs}</numFmts><cellXfs count=\"{}\">{cells}</cellXfs>",
        formats.len(),
        formats.len().saturating_add(1)
    )))
}

pub(crate) fn column(index: usize) -> String {
    let mut number = index.saturating_add(1);
    let mut letters = String::new();
    while number > 0 {
        let digit = number.saturating_sub(1) % 26;
        number = number.saturating_sub(1) / 26;
        let letter = char::from_u32(65_u32.saturating_add(u32::try_from(digit).unwrap_or(0))).unwrap_or('A');
        letters.insert(0, letter);
    }
    letters
}

fn at(sheet: &str, kind: Kind, text: &str) -> Piece {
    Piece { kind, text: text.to_owned(), place: Some(Place::Sheet(sheet.to_owned())), marked: false }
}

#[test]
fn excel_sheets_become_placed_tables_and_hidden_sheets_are_left_out() -> Tested<()> {
    let shared = concat!(
        "<si><t>Region</t></si>",
        "<si><t>Units</t></si>",
        "<si><t>North</t></si>",
        "<si><t>South</t></si>",
        "<si><t>Lanterns</t></si>",
        "<si><r><t>Har</t></r><r><t>bor</t></r></si>",
        "<si/>",
        "<si><t>Item</t></si>",
        "<si><t>Cost</t></si>",
        "<si><t>Rope</t></si>",
        "<si><t>Hidden harbor</t></si>",
    );
    let sales = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"C1\" t=\"s\"><v>1</v></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"s\"><v>2</v></c><c r=\"B2\"><v>4</v></c><c r=\"C2\" t=\"s\"><v>4</v></c>",
        "<c r=\"D2\"/></row>",
        "<row r=\"3\"><c r=\"A3\" t=\"s\"><v>3</v></c><c r=\"B3\"><v>5</v></c>",
        "<c r=\"C3\" t=\"inlineStr\"><is><r><t>Har</t></r><rPh><r><t>phon</t><t/></r></rPh><r><t>bor</t></r></is></c></row>",
        "<row r=\"4\"/>",
        "</sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let costs = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>7</v></c><c r=\"B1\" t=\"s\"><v>8</v></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"s\"><v>9</v></c><c r=\"B2\" s=\"1\"><v>12.5</v></c></row>",
        "</sheetData>",
    );
    let hidden_body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>10</v></c></row></sheetData>";
    let blank = "<sheetData/>";
    let bytes = book_with(
        &[shown("Sales", sales), shown("Costs", costs), hidden("Secret", hidden_body), shown("Blank", blank)],
        Some(&shared_xml(shared)),
        Some(&styles_xml("<cellXfs count=\"2\"><xf numFmtId=\"0\"/><xf numFmtId=\"2\"/></cellXfs>")),
    )?;
    let blocks = convert("book.xlsx", bytes)?;
    let sales_table = concat!(
        "<table>\n",
        "<tr><td colspan=\"2\">Region</td><td>Units</td></tr>\n",
        "<tr><td>North</td><td>4</td><td>Lanterns</td></tr>\n",
        "<tr><td>South</td><td>5</td><td>Harbor</td></tr>\n",
        "</table>"
    );
    let costs_table = "| Item | Cost |\n| --- | --- |\n| Rope | 12.50 |";
    let expected = vec![at("Sales", Kind::Table, sales_table), at("Costs", Kind::Table, costs_table)];
    assert_eq!(blocks, expected);
    Ok(())
}

#[test]
fn excel_kind_reads_under_its_extension() {
    let excel = sift_convert::kind("book.XLSX").map(|kind| (kind.name, kind.version));
    assert_eq!(excel, Some(("excel".to_owned(), 1)));
    assert_eq!(sift_convert::kind("book.xlsx.bak"), None);
}

#[test]
fn excel_hidden_rows_and_columns_are_left_out() -> Tested<()> {
    let body = concat!(
        "<cols><col min=\"2\" max=\"2\" hidden=\"1\"/><col min=\"5\" max=\"6\" hidden=\"0\"/></cols>",
        "<sheetData>",
        "<row r=\"1\" hidden=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Secret</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>Keep</t></is></c>",
        "<c r=\"B2\" t=\"inlineStr\"><is><t>Hidden column</t></is></c>",
        "<c r=\"C2\" t=\"inlineStr\"><is><t>Kept</t></is></c></row>",
        "<row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>Last</t></is></c></row>",
        "</sheetData>",
    );
    let bytes = book_with(&[shown("Visible", body)], None, None)?;
    let blocks = convert("hidden.xlsx", bytes)?;
    let table = "| Keep | Kept |\n| --- | --- |\n| Last |  |";
    assert_eq!(blocks, vec![at("Visible", Kind::Table, table),]);
    assert!(!blocks.iter().any(|piece| piece.text.contains("Secret") || piece.text.contains("Hidden column")));
    Ok(())
}

#[test]
fn excel_rows_are_cut_with_the_header_repeated() -> Tested<()> {
    let mut rows = String::from(
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Name</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>Value</t></is></c></row>",
    );
    for number in 2..=71 {
        write!(
            &mut rows,
            "<row r=\"{number}\"><c r=\"A{number}\" t=\"inlineStr\"><is><t>Item {number}</t></is></c><c r=\"B{number}\"><v>{number}</v></c></row>"
        )?;
    }
    let body = format!("<sheetData>{rows}</sheetData>");
    let bytes = book(&[shown("Many", &body)])?;
    let blocks = convert("many.xlsx", bytes)?;
    let [first, second] = blocks.as_slice() else { return Err("two tables".into()) };
    assert_eq!(first.place, Some(Place::Sheet("Many".to_owned())));
    assert_eq!(second.place, Some(Place::Sheet("Many".to_owned())));
    assert_eq!(first.text.lines().count(), 66);
    assert_eq!(second.text.lines().count(), 8);
    assert!(blocks.iter().all(|block| block.text.starts_with("| Name | Value |\n| --- | --- |\n")));
    assert!(first.text.contains("Item 65"));
    assert!(second.text.contains("Item 66"));
    assert!(second.text.contains("Item 71"));
    Ok(())
}

#[test]
fn excel_rows_are_cut_by_their_size() -> Tested<()> {
    let first = "a".repeat(50_000);
    let body = format!(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Header</t></is></c></row><row r=\"2\"><c r=\"A2\" t=\"inlineStr\"><is><t>{first}</t></is></c></row><row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>{first}</t></is></c></row></sheetData>"
    );
    let bytes = book(&[shown("Wide", &body)])?;
    let blocks = convert("wide.xlsx", bytes)?;
    assert_eq!(blocks.len(), 2);
    assert!(blocks.iter().all(|block| block.text.lines().count() == 3));
    assert!(blocks.iter().all(|block| block.text.starts_with("| Header |\n| --- |\n| a")));
    Ok(())
}

#[test]
fn excel_vertical_merge_becomes_html_with_rowspan() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Harbor</t></is></c><c r=\"B1\" t=\"inlineStr\"><is><t>North</t></is></c></row>",
        "<row r=\"2\"><c r=\"B2\" t=\"inlineStr\"><is><t>South</t></is></c></row>",
        "</sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:A2\"/></mergeCells>",
    );
    let bytes = book(&[shown("Harbor", body)])?;
    let blocks = convert("merge.xlsx", bytes)?;
    let html = "<table>\n<tr><td rowspan=\"2\">Harbor</td><td>North</td></tr>\n<tr><td>South</td></tr>\n</table>";
    assert_eq!(blocks, vec![at("Harbor", Kind::Table, html)]);
    Ok(())
}

#[test]
fn excel_merge_with_a_hidden_anchor_is_ignored() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\" hidden=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Gone</t></is></c></row>",
        "<row r=\"2\"><c r=\"C2\" t=\"inlineStr\"><is><t>Kept</t></is></c></row>",
        "</sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let bytes = book(&[shown("Merge", body)])?;
    let blocks = convert("merge.xlsx", bytes)?;
    assert_eq!(blocks, vec![at("Merge", Kind::Table, "| Kept |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_cells_join_runs_and_leave_phonetic_runs_out() -> Tested<()> {
    let body = concat!(
        "<sheetData><row r=\"1\">",
        "<c r=\"A1\" t=\"inlineStr\"><is><r><t>Har</t></r><rPh><r><t/></r></rPh><r><t>bor</t></r></is></c>",
        "<c r=\"B1\" t=\"inlineStr\"><is><r><t>Lan</t></r><r><t>terns</t></r></is></c>",
        "</row></sheetData>",
    );
    let bytes = book(&[shown("Words", body)])?;
    let blocks = convert("words.xlsx", bytes)?;
    assert_eq!(blocks, vec![at("Words", Kind::Table, "| Harbor | Lanterns |\n| --- | --- |")]);
    Ok(())
}

#[test]
fn excel_cells_without_references_use_following_positions() -> Tested<()> {
    let body = concat!(
        "<sheetData>",
        "<row><c t=\"inlineStr\"><is><t>A</t></is></c><c t=\"inlineStr\"><is><t>B</t></is></c></row>",
        "<row><c t=\"inlineStr\"><is><t>C</t></is></c><c t=\"inlineStr\"><is><t>D</t></is></c></row>",
        "</sheetData>",
    );
    let bytes = book(&[shown("Positions", body)])?;
    let blocks = convert("positions.xlsx", bytes)?;
    assert_eq!(blocks, vec![at("Positions", Kind::Table, "| A | B |\n| --- | --- |\n| C | D |")]);
    let solo = "<sheetData><c t=\"inlineStr\"><is><t>Solo</t></is></c></sheetData>";
    let solo_bytes = book(&[shown("Solo", solo)])?;
    let solo_blocks = convert("solo.xlsx", solo_bytes)?;
    assert_eq!(solo_blocks, vec![at("Solo", Kind::Table, "| Solo |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_shown_values_cover_formula_strings_booleans_errors_dates_and_numbers() -> Tested<()> {
    let body = concat!(
        "<sheetData><row r=\"1\">",
        "<c r=\"A1\" t=\"str\"><f>A2</f><v>Formula text</v></c>",
        "<c r=\"B1\" t=\"b\"><v>1</v></c>",
        "<c r=\"C1\" t=\"b\"><v>false</v></c>",
        "<c r=\"D1\" t=\"e\"><v>#DIV/0!</v></c>",
        "<c r=\"E1\" t=\"d\"><v>2026-01-02</v></c>",
        "<c r=\"F1\" t=\"other\"><v>7</v></c>",
        "<c r=\"G1\"><f>SUM(1,2)</f><v>3</v></c>",
        "</row></sheetData>",
    );
    let bytes = book(&[shown("Shown", body)])?;
    let blocks = convert("shown.xlsx", bytes)?;
    let table =
        "| Formula text | TRUE | FALSE | #DIV/0! | 2026-01-02 | 7 | 3 |\n| --- | --- | --- | --- | --- | --- | --- |";
    assert_eq!(blocks, vec![at("Shown", Kind::Table, table)]);
    Ok(())
}

#[test]
fn excel_empty_sheets_and_missing_styles_or_shared_strings_give_their_tables() -> Tested<()> {
    let body = "<sheetData><row r=\"1\"><c r=\"A1\"><v>42</v></c></row></sheetData>";
    let bytes = book_with(&[shown("Plain", body)], None, None)?;
    let blocks = convert("plain.xlsx", bytes)?;
    assert_eq!(blocks, vec![at("Plain", Kind::Table, "| 42 |\n| --- |")]);
    let empty = book(&[shown("Nothing", "<sheetData/>"), shown("After", body)])?;
    let after = convert("empty.xlsx", empty)?;
    assert_eq!(after, vec![at("After", Kind::Table, "| 42 |\n| --- |")]);
    Ok(())
}

#[test]
fn excel_merges_skip_hidden_columns_and_rows_with_no_visible_cells() -> Tested<()> {
    let hidden_column = concat!(
        "<cols><col min=\"2\" max=\"2\" hidden=\"1\"/></cols>",
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Merged</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:B1\"/></mergeCells>",
    );
    let shrunk_bytes = book(&[shown("Shrunk", hidden_column)])?;
    let shrunk_blocks = convert("shrunk.xlsx", shrunk_bytes)?;
    assert_eq!(shrunk_blocks, vec![at("Shrunk", Kind::Table, "| Merged |\n| --- |")]);
    let covered_row = concat!(
        "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Tall</t></is></c></row></sheetData>",
        "<mergeCells count=\"1\"><mergeCell ref=\"A1:A2\"/></mergeCells>",
    );
    let covered_bytes = book(&[shown("Covered", covered_row)])?;
    let covered_blocks = convert("covered.xlsx", covered_bytes)?;
    let html = "<table>\n<tr><td rowspan=\"2\">Tall</td></tr>\n</table>";
    assert_eq!(covered_blocks, vec![at("Covered", Kind::Table, html)]);
    Ok(())
}
