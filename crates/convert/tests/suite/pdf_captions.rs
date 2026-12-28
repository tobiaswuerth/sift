use sift_proto::converting::Sent;
use sift_proto::readout::Body;

use crate::office::Tested;
use crate::pdf_figures::{line, picture};
use crate::pdf_kit::{assembled, read_pdf, stream};
use crate::pdf_reading::{LETTER_PAGE, PICTURE, dot, sheet};

fn paragraph(name: &str, left: u32, top: u32) -> String {
    (0..3_u32).map(|at| line(&format!("{name} {at}"), left, top.saturating_sub(at.saturating_mul(14)))).collect()
}

fn placed(content: &str) -> Tested<Vec<String>> {
    placed_in(sheet(PICTURE, content, vec![dot()]))
}

fn placed_in(bytes: Vec<u8>) -> Tested<Vec<String>> {
    let page = read_pdf("quay.pdf", Sent::Bytes(bytes))?.pop().ok_or("a readout")?;
    let above = page.to_read.first().ok_or("a figure")?.above;
    let Body::Blocks(blocks) = page.body else { return Err("no blocks".into()) };
    let mut names: Vec<String> =
        blocks.iter().filter_map(|block| Some(block.text.split(" 0").next()?.to_owned())).collect();
    names.insert(usize::try_from(above)?, "figure".to_owned());
    Ok(names)
}

#[test]
fn a_figure_stands_before_its_caption_or_else_after_the_text_above_it() -> Tested<()> {
    let page = |more: &str| {
        let above = [paragraph("One", 72, 740), paragraph("Two", 72, 680), picture([72, 400, 200, 200])].concat();
        placed(&format!("{above}{more}"))
    };
    assert_eq!(page("")?, ["One", "Two", "figure"]);
    let below = [paragraph("Caption", 72, 380), paragraph("Three", 72, 300)].concat();
    assert_eq!(page(&below)?, ["One", "Two", "figure", "Caption", "Three"]);
    assert_eq!(page(&paragraph("Beside", 400, 380))?, ["One", "Two", "figure", "Beside"]);
    assert_eq!(
        placed(&format!("{}{}", picture([72, 500, 200, 200]), paragraph("Below", 72, 480)))?,
        ["figure", "Below"]
    );
    assert_eq!(
        placed(&format!("{}{}", picture([72, 500, 99, 200]), paragraph("Beside", 300, 600)))?,
        ["Beside", "figure"]
    );
    Ok(())
}

#[test]
fn a_figure_in_the_right_column_stands_behind_the_left_one() -> Tested<()> {
    let left = [paragraph("Left one", 72, 740), paragraph("Left two", 72, 200)].concat();
    let right = [paragraph("Right one", 340, 740), paragraph("Right two", 340, 200)].concat();
    let page = format!("{left}{right}{}", picture([340, 300, 200, 200]));
    assert_eq!(placed(&page)?, ["Left one", "Left two", "figure", "Right two"]);
    Ok(())
}

#[test]
fn under_a_line_across_the_page_a_figure_of_the_right_column_still_stands_behind_the_left_one() -> Tested<()> {
    let header =
        paragraph("Tides and berths of the northern quay, a report of the harbour office for the year", 72, 760);
    let columns = [paragraph("Left", 72, 600), paragraph("Right", 340, 200)].concat();
    let page = format!("{header}{columns}{}", picture([340, 300, 200, 200]));
    let found = placed(&page)?;
    assert_eq!(
        found.iter().map(|name| name.split(' ').next().unwrap_or_default()).collect::<Vec<_>>(),
        ["Tides", "Left", "figure", "Right"]
    );
    Ok(())
}

#[test]
fn a_nearer_line_of_another_column_is_no_caption() -> Tested<()> {
    let right = format!("{}{}", paragraph("Beside", 400, 380), paragraph("Caption", 72, 300));
    assert_eq!(placed(&format!("{right}{}", picture([72, 400, 200, 200])))?, ["Beside", "figure", "Caption"]);
    let left = format!("{}{}", paragraph("Beside", 72, 380), paragraph("Caption", 340, 300));
    assert_eq!(placed(&format!("{left}{}", picture([340, 400, 200, 200])))?, ["Beside", "figure", "Caption"]);
    Ok(())
}

#[test]
fn a_caption_that_begins_left_of_its_figure_and_reaches_under_it_is_its_caption() -> Tested<()> {
    let caption = paragraph("Figure 1: the tides of a day at the northern quay in spring", 72, 380);
    let page = format!("{}{}{caption}", paragraph("Above", 72, 740), picture([240, 400, 60, 200]));
    let found = placed(&page)?;
    assert_eq!(
        (found.len(), found.first().map(String::as_str), found.get(1).map(String::as_str)),
        (3, Some("Above"), Some("figure"))
    );
    Ok(())
}

#[test]
fn a_figure_at_the_end_of_a_page_stands_after_a_line_that_is_a_paragraph_of_its_own() -> Tested<()> {
    let page = [paragraph("One", 72, 740), line("Alone 0", 72, 640), picture([72, 300, 200, 200])].concat();
    assert_eq!(placed(&page)?, ["One", "Alone", "figure"]);
    Ok(())
}

fn outlined(titles: [&str; 2], text: &str) -> Vec<u8> {
    let entry = |title: &str, other: &str| {
        format!("<< /Title ({title}) /Parent 7 0 R /Dest [4 0 R /Fit] {other} >>").into_bytes()
    };
    let resources = format!("/Font << /F1 3 0 R >> {PICTURE}");
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R /Outlines 7 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R {LETTER_PAGE} /Resources << {resources} >> /Contents 5 0 R >>")
            .into_bytes(),
        stream("", text.as_bytes()),
        dot(),
        b"<< /Type /Outlines /First 8 0 R /Last 9 0 R /Count 2 >>".to_vec(),
        entry(titles[0], "/Next 9 0 R"),
        entry(titles[1], "/Prev 8 0 R"),
    ];
    assembled(&objects, "")
}

#[test]
fn headings_of_the_outline_count_as_paragraphs_whether_the_page_shows_them_or_not() -> Tested<()> {
    let text = [
        line("Tides 0", 72, 760),
        paragraph("One", 72, 740),
        picture([72, 400, 200, 200]),
        paragraph("Caption", 72, 380),
    ];
    let shown = placed_in(outlined(["Tides 0", "Caption 0"], &text.concat()))?;
    assert_eq!(shown, ["Tides", "One", "figure", "Caption", "Caption 1\nCaption 2"]);
    let alone = [paragraph("One", 72, 740), line("Alone 0", 72, 640), picture([72, 400, 200, 200])].concat();
    let absent = placed_in(outlined(["Nowhere 0", "One 0"], &alone))?;
    assert_eq!(absent, ["Nowhere", "One", "One 1\nOne 2", "Alone", "figure"]);
    Ok(())
}
