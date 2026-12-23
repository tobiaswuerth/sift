use std::fmt::Write as _;

use sift_core::text::Kind;

use crate::excel::{at, book, book_with, column, packaged, shared_xml, shown, styles_xml, worksheet};
use crate::office::{Files, Tested, convert, rooted};
use crate::open_kit::{boxed, grid, line, spreadsheet};

fn refused(bytes: Vec<u8>) -> Tested<String> {
    let refusal = convert("book.xlsx", bytes).err().ok_or("a refusal")?;
    Ok(refusal.to_string())
}

fn assert_body_refusal(body: &str, said: &str) -> Tested<()> {
    let bytes = book(&[shown("Sheet", body)])?;
    let refusal = refused(bytes)?;
    assert!(refusal.contains(said), "{refusal}");
    Ok(())
}

#[test]
fn excel_workbook_part_and_sheet_names_are_checked() -> Tested<()> {
    let missing = Files::new().with("_rels/.rels", &rooted("xl/workbook.xml")).with("xl/other.xml", "<x/>").zipped()?;
    assert!(refused(missing)?.contains("xl/workbook.xml"));
    let cases = [
        (
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            "without a name",
        ),
        (
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\" \" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            "without a name",
        ),
        (
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\"/></sheets></workbook>",
            "without a reference",
        ),
        (
            "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"\"/></sheets></workbook>",
            "without a reference",
        ),
    ];
    for (xml, said) in cases {
        let bytes = packaged(xml).zipped()?;
        let refusal = refused(bytes)?;
        assert!(refusal.contains(said), "{refusal}");
    }
    Ok(())
}

#[test]
fn excel_workbook_with_too_many_sheets_is_refused() -> Tested<()> {
    let mut sheets = String::new();
    for number in 0..4097 {
        write!(&mut sheets, "<sheet name=\"S{number}\" sheetId=\"{number}\" r:id=\"rId{number}\"/>")?;
    }
    let xml = format!(
        "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>{sheets}</sheets></workbook>"
    );
    let bytes = packaged(&xml).zipped()?;
    assert!(refused(bytes)?.contains("more than 4096 sheets"));
    Ok(())
}

#[test]
fn excel_workbook_relationships_are_checked() -> Tested<()> {
    let workbook = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let empty = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>";
    let missing = packaged(workbook).with("xl/_rels/workbook.xml.rels", empty).zipped()?;
    assert!(refused(missing)?.contains("without a relationship"));
    let target = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"{}\"/></Relationships>",
        "../../outside.xml"
    );
    let outside = packaged(workbook).with("xl/_rels/workbook.xml.rels", &target).zipped()?;
    let refusal = refused(outside)?;
    assert!(refusal.contains("outside"), "{refusal}");
    let gone = target.replace("../../outside.xml", "worksheets/missing.xml");
    let missing_sheet = packaged(workbook).with("xl/_rels/workbook.xml.rels", &gone).zipped()?;
    assert!(refused(missing_sheet)?.contains("does not hold"));
    Ok(())
}

#[test]
fn excel_workbook_reusing_a_sheet_part_is_refused() -> Tested<()> {
    let workbook = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"One\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Two\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>";
    let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>";
    let sheet =
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>";
    let bytes =
        packaged(workbook).with("xl/_rels/workbook.xml.rels", rels).with("xl/worksheets/sheet1.xml", sheet).zipped()?;
    assert!(refused(bytes)?.contains("twice"));
    Ok(())
}

#[test]
fn excel_bad_archives_and_xml_are_refused() -> Tested<()> {
    let broken = convert("bad.xlsx", b"not a zip".to_vec()).err().ok_or("a refusal")?;
    assert!(broken.to_string().contains("archive"), "{broken}");
    let entity = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let doctype = format!("<?xml version=\"1.0\"?><!DOCTYPE workbook [<!ENTITY bomb \"&bomb;\">]>{entity}");
    let bytes = packaged(&doctype).zipped()?;
    assert!(refused(bytes)?.contains("document type"));
    let outside = Files::new().with("../outside.xml", "<x/>").with("xl/workbook.xml", entity).zipped()?;
    let refusal = refused(outside)?;
    assert!(refusal.contains("outside"), "{refusal}");
    Ok(())
}

#[test]
fn excel_bad_references_are_refused() -> Tested<()> {
    let cases = [
        ("<sheetData><row r=\"1\"><c r=\"A\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"1\"><c r=\"1\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"1\"><c r=\"A?1\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"1\"><c r=\"AAAAAAAAAAAAAAAAAAAA1\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"1\"><c r=\"A0\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"0\"><c r=\"A1\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"x\"><c r=\"A1\"><v>1</v></c></row></sheetData>", "cannot read"),
        ("<sheetData><row r=\"1\"><c r=\"A1x\"><v>1</v></c></row></sheetData>", "cannot read"),
    ];
    for (body, said) in cases {
        assert_body_refusal(body, said)?;
    }
    Ok(())
}

#[test]
fn excel_bad_cell_values_are_refused() -> Tested<()> {
    let cases = [
        ("<sheetData><row r=\"1\"><c r=\"A1\"><v>abc</v></c></row></sheetData>", "number cell"),
        ("<sheetData><row r=\"1\"><c r=\"A1\"><v>NaN</v></c></row></sheetData>", "number cell"),
        ("<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>x</v></c></row></sheetData>", "shared text"),
        ("<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData>", "does not hold"),
        ("<sheetData><row r=\"1\"><c r=\"A1\" t=\"b\"><v>maybe</v></c></row></sheetData>", "boolean cell"),
    ];
    for (body, said) in cases {
        assert_body_refusal(body, said)?;
    }
    let huge = "x".repeat(65_537);
    let body =
        format!("<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>{huge}</t></is></c></row></sheetData>");
    assert_body_refusal(&body, "more than 65536")?;
    let formula = format!("<sheetData><row r=\"1\"><c r=\"A1\" t=\"str\"><v>{huge}</v></c></row></sheetData>");
    assert_body_refusal(&formula, "the cell A1 of sheet `Sheet` holds more than 65536 bytes")?;
    let styled = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"9\"><v>1</v></c></row></sheetData>";
    assert_body_refusal(styled, "names the style `9`, which the workbook does not define")?;
    Ok(())
}

#[test]
fn excel_rows_and_cells_out_of_their_order_are_refused() -> Tested<()> {
    let cases = [
        ("<sheetData><row r=\"2\"/><row r=\"1\"/></sheetData>", "lists row 1 after row 2"),
        ("<sheetData><row r=\"1048576\"/><row/></sheetData>", "holds more than 1048576 rows"),
        (
            "<sheetData><row r=\"1\"><c r=\"B1\"><v>1</v></c><c r=\"A1\"><v>2</v></c></row></sheetData>",
            "lists the cell A1 after another cell of its row to its right",
        ),
    ];
    for (body, said) in cases {
        assert_body_refusal(body, said)?;
    }
    Ok(())
}

#[test]
fn excel_rows_longer_than_a_block_are_refused() -> Tested<()> {
    let text = "x".repeat(65_536);
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..17 {
        write!(&mut row, "<c r=\"{}1\" t=\"inlineStr\"><is><t>{text}</t></is></c>", column(index))?;
    }
    row.push_str("</row></sheetData>");
    assert_body_refusal(&row, "row 1 of sheet `Sheet` holds more text than one block of the converter carries")
}

#[test]
fn excel_parts_skip_the_elements_they_do_not_read() -> Tested<()> {
    let body = concat!(
        "<sheetData><c t=\"inlineStr\"><is><t>Stray</t></is></c>",
        "<row r=\"1\"><extLst/><c r=\"A1\" t=\"s\" s=\"1\"><v>0</v></c><c r=\"B1\" s=\"2\"><v>1.5</v></c>",
        "<c r=\"C1\" s=\"3\"><v>2.5</v></c></row></sheetData>",
        "<mergeCells><extLst/><mergeCell ref=\"A1:A1\"/></mergeCells>",
    );
    let shared = shared_xml("<extLst/><si><t>Kept</t></si>");
    let styles = styles_xml(concat!(
        "<numFmts><extLst/><numFmt numFmtId=\"164\" formatCode=\"0.00\"/></numFmts>",
        "<cellXfs><extLst/><xf numFmtId=\"0\"/><xf numFmtId=\"0\"/><xf numFmtId=\"164\"/><xf numFmtId=\"164\"/></cellXfs>",
    ));
    let blocks = convert("odd.xlsx", book_with(&[shown("Odd", body)], Some(&shared), Some(&styles))?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| Kept | 1.50 | 2.50 |\n| --- | --- | --- |");
    let workbook = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><extLst/><sheet name=\"Only\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>";
    let sheet = worksheet("<sheetData><row r=\"1\"><c r=\"A1\"><v>7</v></c></row></sheetData>");
    let bytes = packaged(workbook)
        .with("xl/_rels/workbook.xml.rels", rels)
        .with("xl/worksheets/sheet1.xml", &sheet)
        .zipped()?;
    let only = convert("only.xlsx", bytes)?;
    let Some(table) = only.first() else { return Err("a table".into()) };
    assert_eq!(table.text, "| 7 |\n| --- |");
    Ok(())
}

#[test]
fn excel_shared_text_decodes_the_escapes_excel_writes() -> Tested<()> {
    let shared = shared_xml(concat!(
        "<si><t>_x0041_bc</t></si>",
        "<si><t>a_x0041b</t></si>",
        "<si><t>_xZZZZ_</t></si>",
        "<si><t>tail_x</t></si>",
        "<si><t>_x005F_x0041_</t></si>",
    ));
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..5 {
        write!(&mut row, "<c r=\"{}1\" t=\"s\"><v>{index}</v></c>", column(index))?;
    }
    row.push_str("</row></sheetData>");
    let blocks = convert("escapes.xlsx", book_with(&[shown("Escapes", &row)], Some(&shared), None)?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| Abc | a_x0041b | _xZZZZ_ | tail_x | _x0041_ |\n| --- | --- | --- | --- | --- |");
    Ok(())
}

#[test]
fn excel_shared_string_bounds_and_phonetics_work() -> Tested<()> {
    let shared = concat!("<si><rPh><r><t>phon</t><t/></r></rPh><t>Harbor</t></si>", "<si><t/></si>", "<si/>",);
    let body = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"/></row></sheetData>";
    let bytes = book_with(&[shown("Words", body)], Some(&shared_xml(shared)), None)?;
    let blocks = convert("words.xlsx", bytes)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| Harbor |\n| --- |");
    let big = format!("<si><t>{}</t></si>", "x".repeat(65_537));
    let big_bytes = book_with(&[shown("Sheet", "<sheetData/>")], Some(&shared_xml(&big)), None)?;
    assert!(refused(big_bytes)?.contains("shared string holds more than"));
    let many = format!("<si><t>{}</t></si>", "x".repeat(65_536)).repeat(1_025);
    let many_bytes = book_with(&[shown("Sheet", "<sheetData/>")], Some(&shared_xml(&many)), None)?;
    assert!(refused(many_bytes)?.contains("shared strings hold more than 64 MiB"));
    Ok(())
}

#[test]
fn excel_styles_errors_are_refused() -> Tested<()> {
    let cases = [
        ("<numFmts><numFmt formatCode=\"0\"/></numFmts>", "number format has no id"),
        ("<numFmts><numFmt numFmtId=\"x\" formatCode=\"0\"/></numFmts>", "number format id"),
        ("<numFmts><numFmt numFmtId=\"164\"/></numFmts>", "number format has no code"),
        ("<cellXfs><xf numFmtId=\"x\"/></cellXfs>", "cell format id"),
    ];
    for (body, said) in cases {
        let styles = styles_xml(body);
        let bytes = book_with(&[shown("Sheet", "<sheetData/>")], None, Some(&styles))?;
        let refusal = refused(bytes)?;
        assert!(refusal.contains(said), "{refusal}");
    }
    let long = format!("<numFmts><numFmt numFmtId=\"164\" formatCode=\"{}\"/></numFmts>", "0".repeat(1_025));
    let long_bytes = book_with(&[shown("Sheet", "<sheetData/>")], None, Some(&styles_xml(&long)))?;
    assert!(refused(long_bytes)?.contains("number format holds more than"));
    let mut many = String::from("<numFmts>");
    for number in 0_u32..1_025 {
        write!(&mut many, "<numFmt numFmtId=\"{}\" formatCode=\"0\"/>", number.saturating_add(164))?;
    }
    many.push_str("</numFmts>");
    let many_bytes = book_with(&[shown("Sheet", "<sheetData/>")], None, Some(&styles_xml(&many)))?;
    assert!(refused(many_bytes)?.contains("more than 1024 number formats"));
    let mut xfs = String::from("<cellXfs>");
    for _ in 0..65_537 {
        xfs.push_str("<xf numFmtId=\"0\"/>");
    }
    xfs.push_str("</cellXfs>");
    let xfs_bytes = book_with(&[shown("Sheet", "<sheetData/>")], None, Some(&styles_xml(&xfs)))?;
    assert!(refused(xfs_bytes)?.contains("more than 65536 cell formats"));
    Ok(())
}

#[test]
fn excel_bounds_on_cells_and_merges_are_enforced() -> Tested<()> {
    let mut cells = String::from("<sheetData><row r=\"1\">");
    for _ in 0..16_385 {
        cells.push_str("<c/>");
    }
    cells.push_str("</row></sheetData>");
    assert_body_refusal(&cells, "more than 16384 cells in row 1")?;
    let merges = [
        ("<mergeCells><mergeCell/></mergeCells>", "has no reference"),
        ("<mergeCells><mergeCell ref=\"A1\"/></mergeCells>", "is not a range"),
        ("<mergeCells><mergeCell ref=\"A?:B2\"/></mergeCells>", "cannot read"),
        (
            "<mergeCells><mergeCell ref=\"A1:B2\"/><mergeCell ref=\"B2:C3\"/></mergeCells>",
            "overlapping ranges A1:B2 and B2:C3",
        ),
    ];
    for (merge, said) in merges {
        assert_body_refusal(&format!("<sheetData/>{merge}"), said)?;
    }
    let mut many = String::from("<sheetData/><mergeCells>");
    for row in 1..=65_537 {
        write!(&mut many, "<mergeCell ref=\"A{row}:B{row}\"/>")?;
    }
    many.push_str("</mergeCells>");
    assert_body_refusal(&many, "merges more than 65536 ranges")?;
    Ok(())
}

#[test]
fn excel_wide_rows_and_merges_as_large_as_the_sheet_are_read() -> Tested<()> {
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..1_025 {
        write!(&mut row, "<c r=\"{}1\"><v>1</v></c>", column(index))?;
    }
    row.push_str("</row></sheetData>");
    let wide = convert("wide.xlsx", book(&[shown("Wide", &row)])?)?;
    let Some(table) = wide.first() else { return Err("a table".into()) };
    assert_eq!(table.text, format!("|{}\n|{}", " 1 |".repeat(1_025), " --- |".repeat(1_025)));
    let body = concat!(
        "<sheetData>",
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Whole</t></is></c></row>",
        "<row r=\"2\"><c r=\"A2\"><v>7</v></c><c r=\"XFD2\"><v>8</v></c></row>",
        "<row r=\"1048576\"><c r=\"B1048576\"><v>9</v></c></row>",
        "</sheetData>",
        "<mergeCells><mergeCell ref=\"A1:XFD1048576\"/></mergeCells>",
    );
    let merged = convert("merged.xlsx", book(&[shown("Merged", body)])?)?;
    let Some(only) = merged.first() else { return Err("a table".into()) };
    assert_eq!(only.text, "| Whole |\n| --- |");
    Ok(())
}

#[test]
fn excel_hidden_column_ranges_are_checked() -> Tested<()> {
    let cases = [
        "<cols><col hidden=\"1\" min=\"1\"/></cols>",
        "<cols><col hidden=\"1\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"x\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"0\" max=\"2\"/></cols>",
        "<cols><col hidden=\"1\" min=\"3\" max=\"2\"/></cols>",
    ];
    for cols in cases {
        assert_body_refusal(&format!("{cols}<sheetData/>"), "hidden column range")?;
    }
    let many = "<col hidden=\"1\" min=\"1\" max=\"1\"/>".repeat(16_385);
    assert_body_refusal(&format!("<cols>{many}</cols><sheetData/>"), "hides more than 16384 column ranges")?;
    Ok(())
}

#[test]
fn excel_hidden_column_ranges_that_touch_are_joined() -> Tested<()> {
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..6 {
        write!(&mut row, "<c r=\"{}1\"><v>{index}</v></c>", column(index))?;
    }
    row.push_str("</row></sheetData>");
    let cols = concat!(
        "<cols><col hidden=\"1\" min=\"4\" max=\"5\"/><col hidden=\"1\" min=\"1\" max=\"2\"/>",
        "<col hidden=\"1\" min=\"3\" max=\"3\"/><col hidden=\"1\" min=\"2\" max=\"2\"/></cols>",
    );
    let blocks = convert("hidden.xlsx", book(&[shown("Hidden", &format!("{cols}{row}"))])?)?;
    let Some(block) = blocks.first() else { return Err("a table".into()) };
    assert_eq!(block.text, "| 5 |\n| --- |");
    Ok(())
}

#[test]
fn excel_odd_cells_are_skipped_without_loss() -> Tested<()> {
    let spaces = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>   </t></is></c></row></sheetData>";
    let spaces_bytes = book(&[shown("Spaces", spaces)])?;
    assert_eq!(convert("spaces.xlsx", spaces_bytes)?.len(), 0);
    let absent = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"/><c r=\"B1\" t=\"b\"><v>0</v></c></row></sheetData>";
    let absent_bytes = book_with(&[shown("Absent", absent)], Some(&shared_xml("<si><t>x</t></si>")), None)?;
    let absent_blocks = convert("absent.xlsx", absent_bytes)?;
    let Some(absent_block) = absent_blocks.first() else { return Err("a table".into()) };
    assert_eq!(absent_block.text, "| FALSE |\n| --- |");
    Ok(())
}

#[test]
fn a_sheet_name_past_two_hundred_bytes_is_cut_where_it_is_read() -> Tested<()> {
    let row = "<sheetData><row r=\"1\"><c r=\"A1\"><v>4</v></c></row></sheetData>";
    let table = |name: &str| vec![at(name, 1..=1, Kind::Table, "| 4 |\n| --- |")];
    let fits = "n".repeat(200);
    let cut = format!("{fits}…");
    let marked = format!("{}ä", "n".repeat(199));
    let named = [
        (fits.as_str(), fits.as_str()),
        (&format!("{fits}n"), &cut),
        (&fits.repeat(5_000), &cut),
        (&marked, &format!("{}…", "n".repeat(199))),
    ];
    for (written, held) in named {
        assert_eq!(convert("book.xlsx", book(&[shown(written, row)])?)?, table(held));
        assert_eq!(spreadsheet("", &grid(written, &line(&boxed("4"))))?, table(held));
    }
    let unlinked = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheets>";
    let unlinked = format!("{unlinked}<sheet name=\"{}\"/></sheets></workbook>", fits.repeat(2));
    let said = format!("the workbook names the sheet `{cut}` without a reference to its part");
    assert_eq!(refused(packaged(&unlinked).zipped()?)?, said);
    Ok(())
}
