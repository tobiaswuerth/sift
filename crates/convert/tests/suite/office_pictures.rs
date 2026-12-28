use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::{Message, Sent};
use sift_proto::inside::{InnerPlace, ReadTerms};
use sift_proto::readout::Readout;

use crate::office::{Docx, Files, RELATION_KINDS, Tested, answers_to, deck_files, placed, relationships, shown};
use crate::open_kit::content;
use crate::pdf_kit::{drawn_of, wanted};
use crate::picture_kit::{Bitmap, inner_picture, seen};
use crate::zipped::{TOO_DEEP, archive, blocks, listing, refused, sourced};

const LINKED: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SIDE: i32 = 200;

struct Holding {
    name: &'static str,
    picture: &'static str,
    bytes: Vec<u8>,
}

pub(crate) fn picture_of(width: i32, height: i32) -> Tested<Vec<u8>> {
    let row = usize::try_from(width)?.saturating_mul(3).next_multiple_of(4);
    Bitmap::plain(width, height, 24, vec![90; row.saturating_mul(usize::try_from(height)?)]).bytes()
}

pub(crate) fn photograph() -> Tested<Vec<u8>> {
    picture_of(SIDE, SIDE)
}

pub(crate) fn blip(id: &str) -> String {
    format!("<a:blip xmlns:r=\"{LINKED}\" r:embed=\"{id}\"/>")
}

pub(crate) fn drawing(id: &str) -> String {
    format!(
        "<w:r><w:drawing><wp:inline><wp:docPr id=\"1\" name=\"Picture 1\"/><a:graphic>{}</a:graphic></wp:inline>\
         </w:drawing></w:r>",
        blip(id)
    )
}

pub(crate) fn on_slide(id: &str) -> String {
    format!(
        "<p:pic><p:nvPicPr><p:cNvPr id=\"4\" name=\"Picture 3\"/></p:nvPicPr><p:blipFill>{}</p:blipFill></p:pic>",
        blip(id)
    )
}

pub(crate) fn image(path: &str) -> String {
    format!("<draw:image xmlns:xlink=\"http://www.w3.org/1999/xlink\" xlink:href=\"{path}\"/>")
}

pub(crate) fn framed(path: &str) -> String {
    format!("<draw:frame>{}</draw:frame>", image(path))
}

pub(crate) fn links(targets: &[&str]) -> String {
    let link = |(number, target): (usize, &&str)| {
        format!("<Relationship Id=\"rId{number}\" Type=\"{RELATION_KINDS}image\" Target=\"{target}\"/>")
    };
    relationships(&(1..).zip(targets).map(link).collect::<String>())
}

pub(crate) fn names(readouts: &[Readout]) -> Vec<&str> {
    readouts.iter().map(|readout| readout.name.as_str()).collect()
}

pub(crate) fn open_document(kind: &str, inner: &str) -> Files {
    Files::new().with("content.xml", &content("", &format!("<office:{kind}>{inner}</office:{kind}>")))
}

fn in_word(picture: &[u8]) -> Tested<Vec<u8>> {
    let body = format!("<w:p><w:r><w:t>Ferries leave at dawn.</w:t></w:r>{}</w:p>", drawing("rId1"));
    Docx::new(&body).link("image", "media/image1.bmp").holding("word/media/image1.bmp", picture).zipped()
}

fn holding() -> Tested<Vec<Holding>> {
    let photograph = photograph()?;
    let slides = deck_files(&[shown(&on_slide("rId1"))])
        .with("ppt/slides/_rels/slide1.xml.rels", &links(&["../media/image1.bmp"]))
        .holding("ppt/media/image1.bmp", &photograph);
    let quay = framed("Pictures/quay.bmp");
    let open = |kind: &str, inner: &str| open_document(kind, inner).holding("Pictures/quay.bmp", &photograph).zipped();
    Ok(vec![
        Holding { name: "a.docx", picture: "word/media/image1.bmp", bytes: in_word(&photograph)? },
        Holding { name: "a.pptx", picture: "ppt/media/image1.bmp", bytes: slides.zipped()? },
        Holding {
            name: "a.odt",
            picture: "Pictures/quay.bmp",
            bytes: open("text", &format!("<text:p>{quay}</text:p>"))?,
        },
        Holding {
            name: "a.odp",
            picture: "Pictures/quay.bmp",
            bytes: open("presentation", &format!("<draw:page>{quay}</draw:page>"))?,
        },
        Holding {
            name: "a.ods",
            picture: "Pictures/quay.bmp",
            bytes: open("spreadsheet", &format!("<table:table><table:shapes>{quay}</table:shapes></table:table>"))?,
        },
    ])
}

fn drawn(name: &str, bytes: Vec<u8>, within: &str) -> Tested<u32> {
    match drawn_of(name, Sent::Bytes(bytes), wanted(within, &[1], 100))?.as_slice() {
        [Message::Drawn { id: 7, page }] => Ok(page.width),
        other => Err(format!("{name}: one drawn page and no more: {other:?}").into()),
    }
}

fn ferries() -> Vec<Piece> {
    vec![placed(1, Kind::Paragraph, "Ferries leave at dawn.")]
}

#[test]
fn a_picture_inside_an_office_file_is_a_document_of_its_own_and_is_drawn_from_there() -> Tested<()> {
    for Holding { name, picture, bytes } in holding()? {
        let read = seen(name, bytes.clone())?;
        assert_eq!(read.get(1..), Some(&[inner_picture(picture, &photograph()?)][..]), "{name}");
        assert_eq!(drawn(name, bytes, picture)?, 100, "{name}");
    }
    assert_eq!(seen("a.docx", in_word(&photograph()?)?)?.first(), Some(&blocks("", ferries())));
    Ok(())
}

#[test]
fn office_files_nest_and_are_read_anew_when_the_reader_of_pictures_changes() {
    let told = |name: &str| sift_convert::kind(name).map(|kind| (kind.name, kind.version, kind.nests));
    let picture = sift_convert::kind("a.png").map_or(0, |kind| kind.version);
    let expected = |name: &str, own: u64| Some((name.to_owned(), own.saturating_add(picture), true));
    assert_eq!(told("a.docx"), expected("word", 10));
    assert_eq!(told("a.pptx"), expected("powerpoint", 8));
    assert_eq!(told("a.odt"), expected("open-text", 14));
    assert_eq!(told("a.ods"), expected("open-sheet", 14));
    assert_eq!(told("a.odp"), expected("open-deck", 14));
}

#[test]
fn a_picture_of_an_office_file_is_read_from_200_pixels_on_each_side() -> Tested<()> {
    let own = [blocks("", ferries())];
    for (width, height) in [(SIDE.saturating_sub(1), SIDE), (SIDE, SIDE.saturating_sub(1)), (1, 1)] {
        assert_eq!(seen("a.docx", in_word(&picture_of(width, height)?)?)?, own, "{width} x {height}");
    }
    Ok(())
}

#[test]
fn a_picture_whose_reference_leads_out_of_the_file_costs_nothing_but_itself() -> Tested<()> {
    let body = format!("<w:p><w:r><w:t>Ferries leave at dawn.</w:t></w:r>{}</w:p>", drawing("rId1"));
    for target in ["../../media/image1.bmp", "..\\media\\image1.bmp"] {
        let bytes = Docx::new(&body).link("image", target).zipped()?;
        assert_eq!(seen("a.docx", bytes)?, [blocks("", ferries())], "{target}");
    }
    Ok(())
}

#[test]
fn a_picture_that_cannot_be_read_is_told_alone_and_the_text_stays() -> Tested<()> {
    let body = [drawing("rId1"), drawing("rId2"), "<w:r><w:t>Ferries leave at dawn.</w:t></w:r>".to_owned()].concat();
    let bytes = Docx::new(&format!("<w:p>{body}</w:p>"))
        .link("image", "media/lost.png")
        .link("image", "media/torn.png")
        .holding("word/media/torn.png", b"no picture")
        .zipped()?;
    let expected = [
        blocks("", ferries()),
        refused("word/media/lost.png", "the office file names `word/media/lost.png`, which it does not hold"),
        refused("word/media/torn.png", "is no picture of a format sift reads: PNG, JPEG, GIF, WebP, TIFF or BMP"),
    ];
    assert_eq!(seen("a.docx", bytes)?, expected);
    Ok(())
}

#[test]
fn the_pictures_of_an_office_file_inside_archives_are_read_and_drawn_at_every_depth_the_file_is() -> Tested<()> {
    let photograph = photograph()?;
    let letter = in_word(&photograph)?;
    let mut packed = archive(&[("a.docx", &letter)])?;
    let (mut name, mut path) = ("a.docx".to_owned(), "a.docx".to_owned());
    for _ in 0..2 {
        packed = archive(&[("pack.zip", &packed)])?;
        name = "pack.zip".to_owned();
        path = format!("pack.zip/{path}");
    }
    let within = format!("{path}/word/media/image1.bmp");
    let expected = [
        listing("", &[&name]),
        listing("pack.zip", &["pack.zip"]),
        listing("pack.zip/pack.zip", &["a.docx"]),
        sourced(blocks(&path, ferries()), &letter),
        inner_picture(&within, &photograph),
    ];
    assert_eq!(seen("pack.zip", packed.clone())?, expected);
    assert_eq!(drawn("pack.zip", packed.clone(), &within)?, 100);
    let deeper = seen("pack.zip", archive(&[("pack.zip", &packed)])?)?;
    assert_eq!(deeper.last(), Some(&refused("pack.zip/pack.zip/pack.zip", TOO_DEEP)));
    Ok(())
}

#[test]
fn an_office_file_that_cannot_be_read_inside_an_archive_is_refused_alone() -> Tested<()> {
    let read = seen("pack.zip", archive(&[("a.docx", b"no archive"), ("b.log", b"Harbor")])?)?;
    assert_eq!(names(&read), ["", "a.docx", "b.log"]);
    let reason = "the file is not a readable archive: invalid Zip archive: Could not find EOCD";
    assert_eq!(read.get(1), Some(&refused("a.docx", reason)));
    Ok(())
}

#[test]
fn a_picture_is_drawn_without_reading_the_text_of_its_file() -> Tested<()> {
    let picture = "word/media/image1.bmp";
    let files = Files::new().with("word/document.xml", "<w:document").holding(picture, &photograph()?);
    assert_eq!(drawn("a.docx", files.zipped()?, picture)?, 100);
    Ok(())
}

#[test]
fn an_office_file_gives_its_first_4095_pictures() -> Tested<()> {
    for (shown, given) in [(4095, 4095), (4096, 4095)] {
        let frames: String = (0..shown).map(|number| framed(&format!("Pictures/{number}.bmp"))).collect();
        let read = seen("a.odt", open_document("text", &format!("<text:p>{frames}</text:p>")).zipped()?)?;
        assert_eq!(read.len().checked_sub(1), Some(given), "{shown}");
    }
    Ok(())
}

#[test]
fn a_file_taken_up_again_after_its_text_gives_the_pictures_alone() -> Tested<()> {
    let bytes = in_word(&photograph()?)?;
    let told = |after: InnerPlace, unread: &[&str]| -> Tested<Vec<String>> {
        let terms = ReadTerms { after, unread: unread.iter().map(|family| (*family).to_owned()).collect() };
        let answers = answers_to("a.docx", Sent::Bytes(bytes.clone()), terms)?;
        let part = |answer| if let Message::Part { readout, .. } = answer { Some(readout.name) } else { None };
        Ok(answers.into_iter().filter_map(part).collect())
    };
    let whole = InnerPlace::default();
    let picture = "word/media/image1.bmp".to_owned();
    assert_eq!(told(whole.clone(), &[])?, [String::new(), picture.clone()]);
    assert_eq!(told(whole.inner(0), &[])?, [picture]);
    assert_eq!(told(whole.inner(1), &[])?, Vec::<String>::new());
    assert_eq!(told(whole, &["picture"])?, [String::new()]);
    Ok(())
}
