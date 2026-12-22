use sift_proto::message::Sent;
use sift_proto::readout::Readout;

use crate::office::Tested;
use crate::pdf_kit::{assembled, fields, paragraph_blocks, read_pdf, readout, stream};

fn placed_text(x: u32, y: u32, text: &str) -> String {
    format!("BT /F1 12 Tf {x} {y} Td ({text}) Tj ET")
}

fn one_page(boxes: &str, texts: &[String]) -> Vec<u8> {
    let page =
        format!("<< /Type /Page /Parent 2 0 R {boxes} /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>");
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        page.into_bytes(),
        stream("", texts.join("\n").as_bytes()),
    ];
    assembled(&objects, "")
}

fn read(bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_pdf("boxed.pdf", Sent::Bytes(bytes))
}

fn one_page_said(text: &str) -> Vec<Readout> {
    vec![readout("", fields(None, None, 1, 0), paragraph_blocks(&[text]))]
}

#[test]
fn a_media_box_with_another_origin_gives_the_text_inside_it() -> Tested<()> {
    let texts = [
        placed_text(250, 1000, "Upper quay"),
        placed_text(250, 500, "Lower quay"),
        placed_text(10, 100, "Margin note"),
    ];
    let bytes = one_page("/MediaBox [200 300 812 1092]", &texts);
    assert_eq!(read(bytes)?, one_page_said("Upper quay\nLower quay"));
    Ok(())
}

#[test]
fn a_crop_box_gives_the_text_inside_it_and_leaves_out_the_rest() -> Tested<()> {
    let texts = [placed_text(150, 200, "Inside pier"), placed_text(450, 700, "Outside pier")];
    let bytes = one_page("/MediaBox [0 0 612 792] /CropBox [100 100 400 400]", &texts);
    assert_eq!(read(bytes)?, one_page_said("Inside pier"));
    Ok(())
}

#[test]
fn a_rotated_page_gives_all_of_its_text() -> Tested<()> {
    let texts = [placed_text(72, 700, "High lantern"), placed_text(72, 100, "Low lantern")];
    let bytes = one_page("/MediaBox [0 0 612 792] /Rotate 90", &texts);
    assert_eq!(read(bytes)?, one_page_said("Low lantern\nHigh lantern"));
    Ok(())
}
