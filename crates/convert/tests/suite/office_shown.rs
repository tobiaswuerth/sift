use crate::office::{
    Docx, Files, NOTES_RELATION, RELATION_KINDS, Slide, Tested, deck_files, document, joined, notes, notes_xml,
    presentation_rels, presentation_xml, rooted, shown, slide_xml,
};
use crate::office_pictures::{blip, drawing, framed, image, links, names, on_slide, open_document, photograph};
use crate::open_kit::{content, veil};
use crate::picture_kit::seen;

const RELATIONS: &str = "ppt/slides/_rels/slide1.xml.rels";

fn in_word(body: &str, media: &[&str]) -> Tested<Docx> {
    let photograph = photograph()?;
    let file = media.iter().fold(Docx::new(body), |file, name| file.link("image", &format!("media/{name}")));
    Ok(media.iter().fold(file, |file, name| file.holding(&format!("word/media/{name}"), &photograph)))
}

fn told(name: &str, bytes: Vec<u8>) -> Tested<Vec<String>> {
    let read = seen(name, bytes)?;
    Ok(names(&read).into_iter().skip(1).map(str::to_owned).collect())
}

fn on_the_slide(body: &str) -> Tested<Vec<String>> {
    let slides = deck_files(&[shown(body)]).with(RELATIONS, &links(&["../media/a.bmp", "../media/b.bmp"]));
    let photograph = photograph()?;
    let slides = slides.holding("ppt/media/a.bmp", &photograph).holding("ppt/media/b.bmp", &photograph);
    told("a.pptx", slides.zipped()?)
}

fn in_open(kind: &str, automatic: &str, inner: &str) -> Tested<Vec<String>> {
    let photograph = photograph()?;
    let xml = content(automatic, &format!("<office:{kind}>{inner}</office:{kind}>"));
    let files = Files::new().with("content.xml", &xml);
    let files = files.holding("Pictures/a.bmp", &photograph).holding("Pictures/b.bmp", &photograph);
    let extension = match kind {
        "text" => "odt",
        "presentation" => "odp",
        _ => "ods",
    };
    told(&format!("a.{extension}"), files.holding("Thumbnails/thumbnail.png", &photograph).zipped()?)
}

#[test]
fn a_word_file_gives_the_pictures_its_text_shows_and_no_other_of_its_package() -> Tested<()> {
    let run = |picture: &str| format!("<w:p>{picture}</w:p>");
    let hidden_run = drawing("rId3").replace("<w:r>", "<w:r><w:rPr><w:vanish/></w:rPr>");
    let hidden_drawing = drawing("rId4").replace("name=", "hidden=\"1\" descr=\"A blue pier\" name=");
    let old = |id: &str| format!("<w:pict><v:shape><v:imagedata r:id=\"{id}\"/></v:shape></w:pict>");
    let choice = format!(
        "<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"/><mc:Fallback>{}</mc:Fallback>\
         </mc:AlternateContent></w:r>",
        old("rId5")
    );
    let row = |properties: &str, id: &str| {
        format!("<w:tr><w:trPr>{properties}</w:trPr><w:tc>{}</w:tc></w:tr>", run(&drawing(id)))
    };
    let body = [
        run(&drawing("rId1")),
        run(&format!("<w:del>{}</w:del>", drawing("rId2"))),
        run(&hidden_run),
        run(&hidden_drawing),
        run(&choice),
        format!("<w:tbl>{}{}</w:tbl>", row("", "rId6"), row("<w:del/>", "rId7")),
        run(&format!("<w:r>{}</w:r>", old("rId8"))),
        run(&drawing("rId1")),
    ];
    let media = ["a.bmp", "b.bmp", "c.bmp", "d.bmp", "e.bmp", "f.bmp", "g.bmp", "h.bmp", "unnamed.bmp"];
    let photograph = photograph()?;
    let bytes = in_word(&body.concat(), &media)?.holding("docProps/thumbnail.jpeg", &photograph).zipped()?;
    assert_eq!(told("a.docx", bytes)?, ["word/media/a.bmp", "word/media/f.bmp", "word/media/h.bmp"]);
    Ok(())
}

#[test]
fn the_pictures_of_a_note_are_those_its_own_part_names_and_only_where_the_text_marks_it() -> Tested<()> {
    let mark = "<w:p><w:r><w:footnoteReference w:id=\"2\"/></w:r></w:p>";
    let note = |id: u32, picture: &str| format!("<w:footnote w:id=\"{id}\"><w:p>{picture}</w:p></w:footnote>");
    let told_notes = notes("footnote", &[note(2, &drawing("rId1")), note(3, &drawing("rId2"))].concat())
        .replace("<w:footnotes ", "<w:footnotes xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" ")
        .replace(
            "xmlns:w=",
            "xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:w=",
        );
    let bytes = in_word(mark, &["body.bmp", "note.bmp", "unmarked.bmp"])?
        .linked("footnotes", "footnotes.xml", &told_notes)
        .with("word/_rels/footnotes.xml.rels", &links(&["media/note.bmp", "media/unmarked.bmp"]))
        .zipped()?;
    assert_eq!(told("a.docx", bytes)?, ["word/media/note.bmp"]);
    Ok(())
}

#[test]
fn a_linked_picture_and_one_of_a_format_sift_does_not_read_are_passed_over() -> Tested<()> {
    let outside = format!(
        "<Relationship Id=\"rId1\" Type=\"{RELATION_KINDS}image\" Target=\"https://harbor.example/pier.png\" \
         TargetMode=\"External\"/>"
    );
    let body = format!(
        "<w:p>{}{}</w:p>",
        drawing("rId1").replace("r:embed", "r:link"),
        ["rId1", "rId2", "rId3", "rId9"].map(drawing).concat()
    );
    let inside = links(&["media/chart.emf", "media/drawing.svg"]).replace("rId2", "rId3").replace("rId1", "rId2");
    let bytes = Files::new()
        .with("_rels/.rels", &rooted("word/document.xml"))
        .with("word/document.xml", &document(&body))
        .with(
            "word/_rels/document.xml.rels",
            &inside.replace("</Relationships>", &format!("{outside}</Relationships>")),
        )
        .with("word/media/chart.emf", "")
        .with("word/media/drawing.svg", "")
        .zipped()?;
    assert_eq!(told("a.docx", bytes)?, Vec::<String>::new());
    let ways = ["https://harbor.example/pier.png", "../pier.png", "", "Pictures/pier.svg", "./ObjectReplacements/1"];
    let frames = joined(ways, framed);
    assert_eq!(
        in_open("text", "", &format!("<text:p>{frames}<draw:frame><draw:image/></draw:frame></text:p>"))?,
        Vec::<String>::new()
    );
    Ok(())
}

#[test]
fn a_deck_gives_the_pictures_of_the_slides_it_shows_each_once() -> Tested<()> {
    let hidden = on_slide("rId2").replace("name=", "hidden=\"1\" name=");
    let filled = format!("<p:sp><p:spPr><a:blipFill>{}</a:blipFill></p:spPr></p:sp>", blip("rId1"));
    let grouped = format!("<p:grpSp>{}{}</p:grpSp>", on_slide("rId1"), on_slide("rId2"));
    let bullet =
        format!("<p:sp><p:txBody><a:p><a:pPr><a:buBlip>{}</a:buBlip></a:pPr></a:p></p:txBody></p:sp>", blip("rId1"));
    let fallback = format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
         <mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        on_slide("rId1")
    );
    let (one, both) = (vec!["ppt/media/a.bmp"], vec!["ppt/media/a.bmp", "ppt/media/b.bmp"]);
    assert_eq!(on_the_slide(&[on_slide("rId1"), hidden, on_slide("rId1")].concat())?, one);
    assert_eq!(on_the_slide(&filled)?, one);
    assert_eq!(on_the_slide(&grouped)?, both);
    assert_eq!(on_the_slide(&[bullet, fallback].concat())?, Vec::<String>::new());
    Ok(())
}

#[test]
fn the_background_of_a_slide_is_a_picture_and_that_of_its_notes_or_a_hidden_slide_is_none() -> Tested<()> {
    let backed = |xml: String| {
        let background = format!("<p:bg><p:bgPr><a:blipFill>{}</a:blipFill></p:bgPr></p:bg>", blip("rId1"));
        xml.replace("<p:cSld>", &format!("<p:cSld>{background}"))
    };
    let hidden = Slide { body: "", notes: None, hidden: true };
    let link =
        format!("<Relationship Id=\"rId7\" Type=\"{NOTES_RELATION}\" Target=\"../notesSlides/notesSlide1.xml\"/>");
    let noted = links(&["../media/a.bmp"]).replace("</Relationships>", &format!("{link}</Relationships>"));
    let photograph = photograph()?;
    let deck = Files::new()
        .with("_rels/.rels", &rooted("ppt/presentation.xml"))
        .with("ppt/presentation.xml", &presentation_xml(2))
        .with("ppt/_rels/presentation.xml.rels", &presentation_rels(2))
        .with("ppt/slides/slide1.xml", &backed(slide_xml(&shown(""))))
        .with(RELATIONS, &noted)
        .with("ppt/slides/slide2.xml", &backed(slide_xml(&hidden)))
        .with("ppt/slides/_rels/slide2.xml.rels", &links(&["../media/b.bmp"]))
        .with("ppt/notesSlides/notesSlide1.xml", &backed(notes_xml("")))
        .with("ppt/notesSlides/_rels/notesSlide1.xml.rels", &links(&["../media/c.bmp"]));
    let held = ["a", "b", "c"].map(|name| format!("ppt/media/{name}.bmp"));
    let bytes = held.iter().fold(deck, |deck, name| deck.holding(name, &photograph)).zipped()?;
    assert_eq!(told("a.pptx", bytes)?, ["ppt/media/a.bmp"]);
    Ok(())
}

#[test]
fn of_the_forms_an_open_document_frame_holds_the_first_that_sift_reads_is_the_picture() -> Tested<()> {
    let forms = |paths: &[&str]| format!("<draw:frame>{}</draw:frame>", joined(paths, |path| image(path)));
    let drawn = [forms(&["Pictures/a.svg", "Pictures/b.bmp"]), forms(&["Pictures/a.bmp", "Pictures/b.bmp"])];
    for (frame, expected) in drawn.iter().zip(["Pictures/b.bmp", "Pictures/a.bmp"]) {
        assert_eq!(in_open("text", "", &format!("<text:p>{frame}</text:p>"))?, [expected], "{frame}");
        assert_eq!(in_open("text", "", frame)?, [expected], "{frame}");
        assert_eq!(in_open("presentation", "", &format!("<draw:page>{frame}</draw:page>"))?, [expected], "{frame}");
    }
    Ok(())
}

#[test]
fn an_open_text_gives_the_pictures_of_its_tables_and_boxes_and_none_that_is_hidden() -> Tested<()> {
    let (pier, quay) = (framed("./Pictures/a.bmp"), framed("PICTURES/A.BMP"));
    let cell = format!("<table:table-cell><text:p>{pier}</text:p></table:table-cell>");
    let table = format!("<table:table><table:table-row>{cell}</table:table-row></table:table>");
    let boxed = format!(
        "<text:p><draw:frame><draw:text-box><text:p>{pier}{quay}</text:p></draw:text-box></draw:frame></text:p>"
    );
    let veiled = format!("<text:p text:style-name=\"unseen\">{}</text:p>", framed("Pictures/b.bmp"));
    let style = veil("paragraph", "unseen", "text-properties text:display=\"none\"");
    for shown in [table, boxed] {
        assert_eq!(in_open("text", &style, &format!("{shown}{veiled}"))?, ["Pictures/a.bmp"], "{shown}");
    }
    Ok(())
}

#[test]
fn a_picture_in_the_header_of_an_open_text_or_in_the_notes_of_a_slide_is_passed_over() -> Tested<()> {
    let photograph = photograph()?;
    let header = format!(
        "<style:master-page><style:header><text:p>{}</text:p></style:header></style:master-page>",
        framed("Pictures/a.bmp")
    );
    let styles = content("", "")
        .replace("<office:body>", &format!("<office:master-styles>{header}</office:master-styles><office:body>"));
    let file = open_document("text", "<text:p>Harbor</text:p>").with("styles.xml", &styles);
    assert_eq!(told("a.odt", file.holding("Pictures/a.bmp", &photograph).zipped()?)?, Vec::<String>::new());
    let noted = format!("<draw:page><presentation:notes>{}</presentation:notes></draw:page>", framed("Pictures/a.bmp"));
    assert_eq!(in_open("presentation", "", &noted)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_sheet_gives_the_pictures_of_the_cells_it_shows_and_those_laid_over_it() -> Tested<()> {
    let cell = |path: &str| format!("<table:table-cell>{}</table:table-cell>", framed(path));
    let hidden_column = "<table:table-column/><table:table-column table:visibility=\"collapse\"/>";
    let row = |cells: &str| format!("<table:table-row>{cells}</table:table-row>");
    let sheet = |inner: &str| format!("<table:table table:name=\"Berths\">{inner}</table:table>");
    let (pier, quay) = (cell("Pictures/a.bmp"), cell("Pictures/b.bmp"));
    let columns = sheet(&format!("{hidden_column}{}", row(&format!("{pier}{quay}"))));
    let rows = sheet(&format!("{}<table:table-row table:visibility=\"collapse\">{quay}</table:table-row>", row(&pier)));
    let over = sheet(&format!("<table:shapes>{}</table:shapes>", framed("Pictures/a.bmp")));
    for shown in [columns, rows, over] {
        assert_eq!(in_open("spreadsheet", "", &shown)?, ["Pictures/a.bmp"], "{shown}");
    }
    Ok(())
}

#[test]
fn a_cell_repeated_past_the_last_column_shows_no_picture_where_every_column_is_hidden() -> Tested<()> {
    let sheet = |visibility: &str| {
        format!(
            "<table:table><table:table-column table:visibility=\"{visibility}\" \
             table:number-columns-repeated=\"16384\"/><table:table-row><table:table-cell \
             table:number-columns-repeated=\"16385\">{}</table:table-cell></table:table-row></table:table>",
            framed("Pictures/a.bmp")
        )
    };
    assert_eq!(in_open("spreadsheet", "", &sheet("collapse"))?, Vec::<String>::new());
    assert_eq!(in_open("spreadsheet", "", &sheet("visible"))?, ["Pictures/a.bmp"]);
    Ok(())
}

#[test]
fn the_name_of_a_picture_counts_in_any_case() -> Tested<()> {
    assert_eq!(in_open("text", "", &format!("<text:p>{}</text:p>", framed("PICTURES/A.BMP")))?, ["Pictures/a.bmp"]);
    Ok(())
}

#[test]
fn a_flat_open_document_gives_no_picture() -> Tested<()> {
    let data = "<draw:image><office:binary-data>iVBORw0KGgo=</office:binary-data></draw:image>";
    let xml = content(
        "",
        &format!(
            "<office:text><text:p>Harbor<draw:frame>{data}{}</draw:frame></text:p></office:text>",
            image("Pictures/a.bmp")
        ),
    );
    let flat = xml.replace("office:document-content", "office:document").into_bytes();
    assert_eq!(told("a.fodt", flat)?, Vec::<String>::new());
    Ok(())
}
