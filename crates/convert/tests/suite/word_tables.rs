use sift_core::text::Kind;

use crate::office::{Tested, convert, joined, paragraph, placed, word};

fn cell(text: &str) -> String {
    format!("<w:tc><w:tcPr><w:tcW w:w=\"3008\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>", paragraph(text))
}

fn shaped(properties: &str, text: &str) -> String {
    format!("<w:tc><w:tcPr>{properties}</w:tcPr>{}</w:tc>", paragraph(text))
}

fn table(rows: &[String]) -> String {
    let rows = joined(rows, |row| format!("<w:tr>{row}</w:tr>"));
    format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"3008\"/></w:tblGrid>{rows}</w:tbl>"
    )
}

#[test]
fn word_row_properties_keep_and_skip_rows() -> Tested<()> {
    let body = table(&[
        format!("<w:trPr><w:cantSplit/></w:trPr>{}{}", cell("Name"), cell("Count")),
        format!(
            "<w:trPr><w:del w:id=\"5\" w:author=\"A\" w:date=\"2026-01-01T00:00:00Z\"/></w:trPr>{}",
            shaped("<w:gridSpan w:val=\"2\"/>", "Gone")
        ),
        format!(
            "<w:trPr><w:trPrChange w:id=\"6\" w:author=\"A\"><w:trPr><w:del w:id=\"7\"/></w:trPr></w:trPrChange>\
             <w:ins w:id=\"8\" w:author=\"A\"/></w:trPr>{}{}",
            cell("Lanterns"),
            cell("4")
        ),
    ]);
    let blocks = convert("plan.docx", word(&body)?)?;
    let table = "| Name | Count |\n| --- | --- |\n| Lanterns | 4 |";
    assert_eq!(blocks, vec![placed(1, Kind::Table, table)]);
    Ok(())
}

#[test]
fn word_empty_rows_and_tables_are_ignored() -> Tested<()> {
    let body = format!(
        "{}{}{}{}",
        table(&[]),
        table(&[String::new()]),
        table(&[format!("{}{}", shaped("", ""), cell(" "))]),
        paragraph("After"),
    );
    let blocks = convert("plan.docx", word(&body)?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_cells_join_paragraphs_and_skip_empty_ones() -> Tested<()> {
    let body = concat!(
        "<w:tbl><w:tr>",
        "<w:tc><w:p></w:p><w:p><w:r><w:t>One</w:t></w:r></w:p>",
        "<w:p><w:r><w:t>Two</w:t></w:r></w:p></w:tc>",
        "<w:tc><w:p><w:r><w:t>Count</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
        "<w:p></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    let table = "| One Two | Count |\n| --- | --- |";
    assert_eq!(blocks, vec![placed(1, Kind::Table, table), placed(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_vertical_merge_without_anchor_is_ignored() -> Tested<()> {
    let body = concat!(
        "<w:tbl><w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr>",
        "<w:p><w:r><w:t>Orphan</w:t></w:r></w:p></w:tc></w:tr></w:tbl>",
        "<w:p><w:r><w:t>After</w:t></w:r></w:p>",
    );
    let blocks = convert("plan.docx", word(body)?)?;
    assert_eq!(blocks, vec![placed(1, Kind::Paragraph, "After")]);
    Ok(())
}

#[test]
fn word_nested_tables_join_the_text_of_their_cell() -> Tested<()> {
    let inner = table(&[format!("{}{}", cell("inner left"), cell("inner right"))]);
    let deepest = table(&[cell("deepest")]);
    let holder = format!("<w:tc>{}{inner}<w:p/></w:tc>", paragraph("Maps"));
    let deep = format!("<w:tc>{}</w:tc>", table(&[format!("<w:tc>{deepest}</w:tc>")]));
    let body = table(&[
        format!("{}{}{}", cell("Shelf"), cell("Kind"), cell("Boxes")),
        format!("{}{holder}{}", cell("A"), cell("12")),
        format!("{}{deep}{}", cell("B"), cell("7")),
    ]);
    let blocks = convert("plan.docx", word(&body)?)?;
    let expected =
        "| Shelf | Kind | Boxes |\n| --- | --- | --- |\n| A | Maps inner left inner right | 12 |\n| B | deepest | 7 |";
    assert_eq!(blocks, vec![placed(1, Kind::Table, expected)]);
    Ok(())
}

#[test]
fn word_vertical_merges_reach_down_through_every_continued_row() -> Tested<()> {
    let restart = "<w:gridSpan w:val=\"2\"/><w:vMerge w:val=\"restart\"/>";
    let continued = "<w:gridSpan w:val=\"2\"/><w:vMerge w:val=\"continue\"/>";
    let body = table(&[
        format!("{}{}", shaped(restart, "Region"), cell("Count")),
        format!("{}{}", shaped(continued, ""), cell("4")),
        format!("{}{}", shaped(continued, ""), cell("5")),
        format!("{}{}{}", cell("West"), cell("East"), cell("6")),
    ]);
    let blocks = convert("plan.docx", word(&body)?)?;
    let html = concat!(
        "<table>\n",
        "<tr><td colspan=\"2\" rowspan=\"3\">Region</td><td>Count</td></tr>\n",
        "<tr><td>4</td></tr>\n",
        "<tr><td>5</td></tr>\n",
        "<tr><td>West</td><td>East</td><td>6</td></tr>\n",
        "</table>"
    );
    assert_eq!(blocks, vec![placed(1, Kind::Table, html)]);
    Ok(())
}

#[test]
fn word_a_cell_over_the_column_of_a_merge_ends_it() -> Tested<()> {
    let restart = "<w:vMerge w:val=\"restart\"/>";
    let body = table(&[
        format!("{}{}{}", cell("p"), shaped(restart, "M"), cell("q")),
        format!("{}{}", shaped("<w:gridSpan w:val=\"2\"/>", "W"), cell("r")),
        format!("{}{}{}", cell("s"), shaped("<w:vMerge/>", "lost"), cell("t")),
    ]);
    let blocks = convert("plan.docx", word(&body)?)?;
    let html = concat!(
        "<table>\n",
        "<tr><td>p</td><td>M</td><td>q</td></tr>\n",
        "<tr><td colspan=\"2\">W</td><td>r</td></tr>\n",
        "<tr><td>s</td><td>t</td></tr>\n",
        "</table>"
    );
    assert_eq!(blocks, vec![placed(1, Kind::Table, html)]);
    Ok(())
}

#[test]
fn word_rows_and_cells_inside_wrappers_are_read() -> Tested<()> {
    let body = format!(
        "<w:tbl><w:sdt><w:sdtPr><w:tag w:val=\"rows\"/></w:sdtPr><w:sdtContent><w:tr><w:customXml w:element=\"cell\">{}\
         </w:customXml>{}</w:tr></w:sdtContent></w:sdt><w:tr><w:bookmarkStart w:id=\"1\" w:name=\"row\"/>{}{}</w:tr></w:tbl>",
        cell("Name"),
        cell("Count"),
        cell("Lanterns"),
        cell("4"),
    );
    let blocks = convert("plan.docx", word(&body)?)?;
    let table = "| Name | Count |\n| --- | --- |\n| Lanterns | 4 |";
    assert_eq!(blocks, vec![placed(1, Kind::Table, table)]);
    Ok(())
}

#[test]
fn word_unreadable_spans_are_refused() -> Tested<()> {
    let body = table(&[shaped("<w:gridSpan w:val=\"wide\"/>", "Region")]);
    let refusal = convert("plan.docx", word(&body)?).err().ok_or("a refusal")?;
    assert_eq!(
        refusal.to_string(),
        "a table names the span `wide`, which the converter cannot read: invalid digit found in string"
    );
    Ok(())
}

#[test]
fn word_a_row_that_a_merged_title_covers_whole_keeps_its_place() -> Tested<()> {
    let title = |merge: &str, text: &str| shaped(&format!("<w:gridSpan w:val=\"2\"/><w:vMerge{merge}/>"), text);
    let rows = |covered: usize| {
        let mut rows = vec![title(" w:val=\"restart\"", "Tides")];
        rows.extend((0..covered).map(|_| title("", "")));
        rows.extend([format!("{}{}", cell("Port"), cell("High")), String::new()]);
        table(&rows)
    };
    for covered in [0, 1, 2] {
        let tall = if covered == 0 { String::new() } else { format!(" rowspan=\"{}\"", covered + 1) };
        let expected = format!(
            "<table>\n<tr><td colspan=\"2\"{tall}>Tides</td></tr>\n{}<tr><td>Port</td><td>High</td></tr>\n</table>",
            "<tr></tr>\n".repeat(covered)
        );
        assert_eq!(convert("plan.docx", word(&rows(covered))?)?, [placed(1, Kind::Table, &expected)], "{covered}");
    }
    Ok(())
}
