use std::fmt::Write as _;

use crate::office::{Files, Tested, convert};
use crate::office_excel::{book, book_with, column, shared_xml, shown, styles_xml};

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
    let missing = Files::new().with("xl/other.xml", "<x/>").zipped()?;
    assert!(refused(missing)?.contains("xl/workbook.xml"));
    let cases = [
        (
            "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            "without a name",
        ),
        (
            "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\" \" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>",
            "without a name",
        ),
        (
            "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\"/></sheets></workbook>",
            "without a reference",
        ),
        (
            "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"\"/></sheets></workbook>",
            "without a reference",
        ),
    ];
    for (xml, said) in cases {
        let bytes = Files::new().with("xl/workbook.xml", xml).zipped()?;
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
        "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>{sheets}</sheets></workbook>"
    );
    let bytes = Files::new().with("xl/workbook.xml", &xml).zipped()?;
    assert!(refused(bytes)?.contains("more than 4096 sheets"));
    Ok(())
}

#[test]
fn excel_workbook_relationships_are_checked() -> Tested<()> {
    let workbook = "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"Sales\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let empty = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>";
    let missing = Files::new().with("xl/workbook.xml", workbook).with("xl/_rels/workbook.xml.rels", empty).zipped()?;
    assert!(refused(missing)?.contains("without a relationship"));
    let target = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"{}\"/></Relationships>",
        "../../outside.xml"
    );
    let outside =
        Files::new().with("xl/workbook.xml", workbook).with("xl/_rels/workbook.xml.rels", &target).zipped()?;
    let refusal = refused(outside)?;
    assert!(refusal.contains("outside"), "{refusal}");
    let gone = target.replace("../../outside.xml", "worksheets/missing.xml");
    let missing_sheet =
        Files::new().with("xl/workbook.xml", workbook).with("xl/_rels/workbook.xml.rels", &gone).zipped()?;
    assert!(refused(missing_sheet)?.contains("does not hold"));
    Ok(())
}

#[test]
fn excel_workbook_reusing_a_sheet_part_is_refused() -> Tested<()> {
    let workbook = "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"One\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Two\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>";
    let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>";
    let sheet =
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>";
    let bytes = Files::new()
        .with("xl/workbook.xml", workbook)
        .with("xl/_rels/workbook.xml.rels", rels)
        .with("xl/worksheets/sheet1.xml", sheet)
        .zipped()?;
    assert!(refused(bytes)?.contains("twice"));
    Ok(())
}

#[test]
fn excel_bad_archives_and_xml_are_refused() -> Tested<()> {
    let broken = convert("bad.xlsx", b"not a zip".to_vec()).err().ok_or("a refusal")?;
    assert!(broken.to_string().contains("archive"), "{broken}");
    let entity = "<workbook xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
    let doctype = format!("<?xml version=\"1.0\"?><!DOCTYPE workbook [<!ENTITY bomb \"&bomb;\">]>{entity}");
    let bytes = Files::new().with("xl/workbook.xml", &doctype).zipped()?;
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
    let many = "<si><t>x</t></si>".repeat(65_537);
    let many_bytes = book_with(&[shown("Sheet", "<sheetData/>")], Some(&shared_xml(&many)), None)?;
    assert!(refused(many_bytes)?.contains("more than 65536 shared strings"));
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
    for _ in 0..4_097 {
        xfs.push_str("<xf numFmtId=\"0\"/>");
    }
    xfs.push_str("</cellXfs>");
    let xfs_bytes = book_with(&[shown("Sheet", "<sheetData/>")], None, Some(&styles_xml(&xfs)))?;
    assert!(refused(xfs_bytes)?.contains("more than 4096 cell formats"));
    Ok(())
}

#[test]
fn excel_bounds_on_cells_columns_and_merges_are_enforced() -> Tested<()> {
    let mut cells = String::from("<sheetData><row r=\"1\">");
    for _ in 0..65_537 {
        cells.push_str("<c/>");
    }
    cells.push_str("</row></sheetData>");
    assert_body_refusal(&cells, "more than 65536 cells")?;
    let mut row = String::from("<sheetData><row r=\"1\">");
    for index in 0..1_025 {
        let col = column(index);
        write!(&mut row, "<c r=\"{col}1\"><v>1</v></c>")?;
    }
    row.push_str("</row></sheetData>");
    assert_body_refusal(&row, "more rows or columns")?;
    let merges = [
        ("<mergeCells><mergeCell ref=\"A1:A5000\"/></mergeCells>", "merged range is larger"),
        ("<mergeCells><mergeCell ref=\"A1:XFD1\"/></mergeCells>", "merged range is larger"),
        ("<mergeCells><mergeCell/></mergeCells>", "has no reference"),
        ("<mergeCells><mergeCell ref=\"A1\"/></mergeCells>", "is not a range"),
        ("<mergeCells><mergeCell ref=\"A?:B2\"/></mergeCells>", "cannot read"),
    ];
    for (merge, said) in merges {
        assert_body_refusal(&format!("<sheetData/>{merge}"), said)?;
    }
    let mut many = String::from("<sheetData/><mergeCells>");
    for _ in 0..4_097 {
        many.push_str("<mergeCell ref=\"A1:A1\"/>");
    }
    many.push_str("</mergeCells>");
    assert_body_refusal(&many, "more than 4096 merged ranges")?;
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
    Ok(())
}

#[test]
fn excel_odd_cells_are_skipped_without_loss() -> Tested<()> {
    let nested = "<sheetData><row r=\"1\"><c r=\"A1\"><c r=\"B1\"><v>1</v></c></c></row></sheetData>";
    let nested_bytes = book(&[shown("Nested", nested)])?;
    let nested_blocks = convert("nested.xlsx", nested_bytes)?;
    let Some(nested_block) = nested_blocks.first() else { return Err("a table".into()) };
    assert_eq!(nested_block.text, "| 1 |\n| --- |");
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
