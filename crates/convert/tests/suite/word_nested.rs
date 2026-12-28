use sift_proto::converting::Sent;
use sift_proto::readout::Body;

use crate::office::{Docx, Tested, convert, read_sent, word};

const BEGIN: &str = "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>";
const SEPARATE: &str = "<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>";
const END: &str = "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";

fn code(text: &str) -> String {
    format!("<w:r><w:instrText xml:space=\"preserve\"> {text} </w:instrText></w:r>")
}

fn run(text: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
}

fn field(instruction: &str, result: &str) -> String {
    format!("{BEGIN}{instruction}{SEPARATE}{result}{END}")
}

fn told(paragraph: &str) -> Tested<Vec<String>> {
    let bytes = word(&format!("<w:p>{paragraph}</w:p>"))?;
    Ok(convert("letter.docx", bytes)?.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn what_a_field_asks_for_its_answer_is_no_text() -> Tested<()> {
    let gender = field(&code("MERGEFIELD Gender"), &run("F"));
    let asked = [code("IF"), gender, code("= \"M\" \"Mr\" \"Ms\"")].concat();
    assert_eq!(told(&format!("{}{}{}", run("Dear "), field(&asked, &run("Ms")), run(" Quill")))?, ["Dear Ms Quill"]);
    let deeper = [code("IF"), field(&asked, &run("Ms")), code("= \"Ms\" \"a\" \"b\"")].concat();
    assert_eq!(told(&format!("{}{}", field(&deeper, &run("a")), run(".")))?, ["a."]);
    let unanswered = format!("{BEGIN}{asked}{END}");
    assert_eq!(told(&format!("{}{unanswered}{}", run("Dear "), run("Quill")))?, ["Dear Quill"]);
    let signs = "<w:r><w:tab/><w:sym w:font=\"Symbol\" w:char=\"F0B3\"/></w:r>";
    assert_eq!(
        told(&format!("{}{}", field(&[code("IF"), field(&code("X"), signs)].concat(), &run("a")), run("b")))?,
        ["ab"]
    );
    Ok(())
}

#[test]
fn a_field_inside_the_answer_of_another_is_shown() -> Tested<()> {
    let page = field(&code("PAGEREF _Toc1"), &run("3"));
    let entry = field(&code("HYPERLINK _Toc1"), &[run("Tides "), page].concat());
    assert_eq!(told(&format!("{BEGIN}{}{SEPARATE}{entry}", code("TOC")))?, ["Tides 3"]);
    Ok(())
}

#[test]
fn a_field_that_is_not_closed_hides_no_words_of_the_paragraph() -> Tested<()> {
    let page = field(&code("PAGE"), &run("3"));
    assert_eq!(told(&[END, &run("a"), SEPARATE, &run("b"), &page].concat())?, ["ab3"]);
    assert_eq!(told(&[BEGIN, &code("TOC"), &run("a")].concat())?, ["a"]);
    let unknown = "<w:r><w:fldChar/><w:fldChar w:fldCharType=\"other\"/></w:r>";
    assert_eq!(told(&[BEGIN, &code("IF"), &page, unknown, END, &run("a")].concat())?, ["a"]);
    let hidden_end = "<w:r><w:rPr><w:vanish/></w:rPr><w:fldChar w:fldCharType=\"separate\"/><w:t>x</w:t>\
                      <w:fldChar w:fldCharType=\"end\"/></w:r>";
    assert_eq!(told(&[BEGIN, &code("TC"), hidden_end, &run("a "), &page].concat())?, ["a 3"]);
    let two = [&[BEGIN, &code("IF"), BEGIN, &code("X"), SEPARATE, &run("x")].concat()].map(String::as_str).concat();
    let body = format!("<w:p>{two}</w:p><w:p>{}</w:p>", run("next"));
    let read: Vec<String> = convert("a.docx", word(&body)?)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(read, ["next"]);
    Ok(())
}

#[test]
fn a_sign_that_newer_versions_draw_is_shown_once() -> Tested<()> {
    let sign = |code: &str| {
        format!(
            "<w:r><mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
             <mc:Choice Requires=\"w16se\"><w16se:symEx xmlns:w16se=\"http://schemas.microsoft.com/office/word/2015/wordml/symex\" \
             w16se:font=\"Segoe UI Emoji\" w16se:char=\"{code}\"/></mc:Choice>\
             <mc:Fallback><w:t>\u{1f60a}</w:t></mc:Fallback></mc:AlternateContent></w:r>"
        )
    };
    assert_eq!(told(&[run("Thanks "), sign("1F60A"), run("!")].concat())?, ["Thanks \u{1f60a}!"]);
    assert_eq!(told(&[run("Thanks "), sign("none"), run("!")].concat())?, ["Thanks !"]);
    Ok(())
}

#[test]
fn a_part_that_a_program_put_in_whole_is_a_document_of_its_own() -> Tested<()> {
    let body =
        format!("<w:p>{}</w:p><w:altChunk r:id=\"rId1\"/><w:altChunk r:id=\"rId7\"/><w:altChunk/>", run("Report"));
    let page = "<html><body><h1>Tides</h1><p>High at six.</p></body></html>";
    let bytes = Docx::new(&body).link("aFChunk", "parts/chunk1.htm").with("word/parts/chunk1.htm", page).zipped()?;
    let read = read_sent("report.docx", Sent::Bytes(bytes))?;
    let told: Vec<(String, Vec<String>)> = read
        .into_iter()
        .map(|one| match one.body {
            Body::Blocks(pieces) => (one.name, pieces.into_iter().map(|piece| piece.text).collect()),
            other @ (Body::Raw(_) | Body::Refused(_) | Body::Unread(_)) => (one.name, vec![format!("{other:?}")]),
        })
        .collect();
    let expected = [
        (String::new(), vec!["Report".to_owned()]),
        ("word/parts/chunk1.htm".to_owned(), vec!["Tides".to_owned(), "High at six.".to_owned()]),
    ];
    assert_eq!(told, expected);
    let drawn = format!("<w:p>{}<w:r><w:drawing><a:blip r:embed=\"rId1\"/></w:drawing></w:r></w:p>", run("Report"));
    let drawn = Docx::new(&drawn).link("image", "parts/chunk1.htm").with("word/parts/chunk1.htm", page).zipped()?;
    assert_eq!(read_sent("report.docx", Sent::Bytes(drawn))?.len(), 1);
    let outside = "<w:p><w:r><w:t>Report</w:t></w:r></w:p><w:altChunk r:id=\"rId1\"/>";
    let linked = Docx::new(outside).link("aFChunk\" TargetMode=\"External", "file:///chunk.htm").zipped()?;
    assert_eq!(convert("report.docx", linked)?.len(), 1);
    Ok(())
}

#[test]
fn a_part_is_found_by_a_path_of_up_to_512_bytes() -> Tested<()> {
    let count = |bytes: usize| -> Tested<usize> {
        let target = format!("{}.htm", "a".repeat(bytes.saturating_sub("word/.htm".len())));
        let holder = Docx::new("<w:altChunk r:id=\"rId1\"/>").link("aFChunk", &target);
        let report = holder.with(&format!("word/{target}"), "<p>High water</p>").zipped()?;
        Ok(read_sent("report.docx", Sent::Bytes(report))?.len())
    };
    assert_eq!((count(512)?, count(513)?), (2, 1));
    Ok(())
}

#[test]
fn word_files_inside_word_files_are_read_to_the_depth_of_other_holders() -> Tested<()> {
    let body = "<w:p><w:r><w:t>Report</w:t></w:r></w:p><w:altChunk r:id=\"rId1\"/>";
    let mut inner = word("<w:p><w:r><w:t>Innermost</w:t></w:r></w:p>")?;
    for _ in 0..6 {
        inner = Docx::new(body).link("aFChunk", "a.docx").holding("word/a.docx", &inner).zipped()?;
    }
    let read = read_sent("report.docx", Sent::Bytes(inner))?;
    let depths: Vec<usize> = read.iter().map(|one| one.name.matches("a.docx").count()).collect();
    assert_eq!(depths, [0, 1, 2, 3, 4]);
    let Some(Body::Refused(reason)) = read.last().map(|one| &one.body) else { return Err("a refusal".into()) };
    assert!(reason.contains("more than three"), "{reason}");
    Ok(())
}
