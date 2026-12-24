use sift_core::text::Kind;

use crate::office::{Files, Tested, convert, deck_files, joined, notes_xml, shown};

const DECK_SPACES: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DOT: &str = "<a:buChar char=\"•\"/>";
const FIGURE: &str = "<a:buAutoNum type=\"arabicPeriod\"/>";
const NONE: &str = "<a:buNone/>";
const DOTTED: &str = "<p:txStyles><p:titleStyle><a:lvl1pPr><a:buNone/></a:lvl1pPr></p:titleStyle><p:bodyStyle>\
     <a:lvl1pPr><a:buFont typeface=\"Arial\"/><a:buChar char=\"•\"/></a:lvl1pPr><a:lvl2pPr><a:buChar char=\"–\"/></a:lvl2pPr>\
     </p:bodyStyle><p:otherStyle><a:lvl1pPr><a:buChar char=\"x\"/></a:lvl1pPr></p:otherStyle></p:txStyles>";

fn relations(targets: &[(&str, &str)]) -> String {
    let listed = joined((1_usize..).zip(targets), |(number, (kind, target))| {
        format!("<Relationship Id=\"rId{number}\" Type=\"{RELATION}/{kind}\" Target=\"{target}\"/>")
    });
    format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{listed}</Relationships>"
    )
}

fn holder(mark: &str, styled: &str, lines: &str) -> String {
    let held = if styled.is_empty() { String::new() } else { format!("<a:lstStyle>{styled}</a:lstStyle>") };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Body\"/><p:cNvSpPr/><p:nvPr>{mark}</p:nvPr></p:nvSpPr>\
         <p:txBody><a:bodyPr/>{held}{lines}</p:txBody></p:sp>"
    )
}

fn first(bullet: &str) -> String {
    format!("<a:lvl1pPr>{bullet}</a:lvl1pPr>")
}

fn line(properties: &str, text: &str) -> String {
    format!("<a:p>{properties}<a:r><a:t>{text}</a:t></a:r></a:p>")
}

fn sheet(name: &str, shapes: &str, rest: &str) -> String {
    format!("<p:{name} {DECK_SPACES}><p:cSld><p:spTree>{shapes}</p:spTree></p:cSld>{rest}</p:{name}>")
}

struct Designed<'t> {
    layout: &'t str,
    master: &'t str,
    styles: &'t str,
}

fn designed(slides: &[&str], design: &Designed<'_>) -> Files {
    let slides: Vec<_> = slides.iter().map(|body| shown(body)).collect();
    let mut files = deck_files(&slides)
        .with("ppt/slideLayouts/slideLayout1.xml", &sheet("sldLayout", design.layout, ""))
        .with(
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            &relations(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
        )
        .with("ppt/slideMasters/slideMaster1.xml", &sheet("sldMaster", design.master, design.styles));
    for number in 1..=slides.len() {
        let told = relations(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]);
        files = files.with(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &told);
    }
    files
}

fn told(files: Files) -> Tested<Vec<(Kind, String)>> {
    Ok(convert("talk.pptx", files.zipped()?)?.into_iter().map(|piece| (piece.kind, piece.text)).collect())
}

fn said(kinds: &[(Kind, &str)]) -> Vec<(Kind, String)> {
    kinds.iter().map(|(kind, text)| (*kind, (*text).to_owned())).collect()
}

#[test]
fn powerpoint_a_body_takes_its_bullets_from_the_master_and_a_text_box_does_not() -> Tested<()> {
    let lines =
        [line("", "Cast off"), line("<a:pPr lvl=\"1\"/>", "the bow line"), line("<a:pPr lvl=\"2\"/>", "the knot")];
    let slide = [
        holder("<p:ph type=\"title\"/>", "", &line("", "Leaving")),
        holder("<p:ph idx=\"1\"/>", "", &lines.concat()),
        holder("", "", &line("", "Beside the quay")),
    ];
    let design = Designed { layout: "", master: "", styles: DOTTED };
    let expected = [
        (Kind::Heading(1), "Leaving"),
        (Kind::Item, "Cast off"),
        (Kind::Item, "the bow line"),
        (Kind::Item, "the knot"),
        (Kind::Paragraph, "Beside the quay"),
    ];
    assert_eq!(told(designed(&[&slide.concat()], &design))?, said(&expected));
    Ok(())
}

#[test]
fn powerpoint_the_nearest_word_on_a_bullet_counts() -> Tested<()> {
    let two = format!("{}{}", line("", "Cast off"), line("", "Haul in"));
    let body = "<p:ph type=\"body\" idx=\"1\"/>";
    let (plain, item) = (
        [(Kind::Paragraph, "Cast off"), (Kind::Paragraph, "Haul in")],
        [(Kind::Item, "Cast off"), (Kind::Item, "Haul in")],
    );
    let counted = [(Kind::Item, "1. Cast off"), (Kind::Item, "2. Haul in")];
    let cases = [
        (first(FIGURE), first(DOT), first(NONE), two.clone(), counted),
        (String::new(), first(FIGURE), first(NONE), two.clone(), counted),
        (String::new(), String::new(), first(FIGURE), two.clone(), counted),
        (String::new(), String::new(), String::new(), two.clone(), item),
        (String::new(), first(NONE), String::new(), two.clone(), plain),
        (first(NONE), first(FIGURE), String::new(), two.clone(), plain),
        (first("<a:buSzPct val=\"80\"/>"), first(FIGURE), String::new(), two, counted),
        (
            first(FIGURE),
            String::new(),
            String::new(),
            ["Cast off", "Haul in"].map(|text| line("<a:pPr><a:buNone/></a:pPr>", text)).concat(),
            plain,
        ),
        (
            first(NONE),
            String::new(),
            String::new(),
            ["Cast off", "Haul in"].map(|text| line("<a:pPr><a:buBlip/></a:pPr>", text)).concat(),
            item,
        ),
    ];
    for (own, layout, master, lines, expected) in cases {
        let (layout, master) = (holder(body, &layout, ""), holder("<p:ph type=\"body\"/>", &master, ""));
        let design = Designed { layout: &layout, master: &master, styles: DOTTED };
        assert_eq!(told(designed(&[&holder(body, &own, &lines)], &design))?, said(&expected), "{layout} {master}");
    }
    Ok(())
}

#[test]
fn powerpoint_each_box_of_a_slide_follows_the_box_of_the_layout_with_its_number() -> Tested<()> {
    let layout = [
        "<a:ext><p:sp/></a:ext>".to_owned(),
        holder("<p:ph type=\"dt\" idx=\"10\"/>", &first(FIGURE), ""),
        format!("<p:grpSp>{}</p:grpSp>", holder("<p:ph type=\"body\" idx=\"1\"/>", &first(NONE), "")),
        holder("<p:ph idx=\"2\"/>", &first(FIGURE), ""),
        holder("<p:ph type=\"ctrTitle\"/>", &first(FIGURE), ""),
    ];
    let slide = [
        holder("<p:ph type=\"title\"/>", "", &line("", "Tides")),
        holder("<p:ph idx=\"2\"/>", "", &line("", "Flood")),
        holder("<p:ph type=\"body\" idx=\"1\"/>", "", &line("", "Ebb")),
        holder("<p:ph idx=\"77\"/>", "", &line("", "Slack water")),
        holder("<p:ph idx=\"none\"/>", "", &line("", "Neap")),
    ];
    let design = Designed { layout: &layout.concat(), master: "", styles: DOTTED };
    let expected = [
        (Kind::Heading(1), "1. Tides"),
        (Kind::Item, "1. Flood"),
        (Kind::Paragraph, "Ebb"),
        (Kind::Paragraph, "Slack water"),
        (Kind::Paragraph, "Neap"),
    ];
    assert_eq!(told(designed(&[&slide.concat()], &design))?, said(&expected));
    Ok(())
}

#[test]
fn powerpoint_a_layout_or_master_that_is_not_there_changes_nothing() -> Tested<()> {
    let body = holder("<p:ph idx=\"1\"/>", "", &line("", "Cast off"));
    let link = |kind: &str| relations(&[(kind, "../slideLayouts/slideLayout9.xml")]);
    for kind in ["slideLayout", "theme"] {
        let files = deck_files(&[shown(&body)]).with("ppt/slides/_rels/slide1.xml.rels", &link(kind));
        assert_eq!(told(files)?, said(&[(Kind::Paragraph, "Cast off")]), "{kind}");
    }
    let itself = relations(&[("slideMaster", "slideLayout9.xml")]);
    let circle = deck_files(&[shown(&body)])
        .with("ppt/slides/_rels/slide1.xml.rels", &link("slideLayout"))
        .with(
            "ppt/slideLayouts/slideLayout9.xml",
            &sheet("sldLayout", &holder("<p:ph idx=\"1\"/>", &first(DOT), ""), ""),
        )
        .with("ppt/slideLayouts/_rels/slideLayout9.xml.rels", &itself);
    assert_eq!(told(circle)?, said(&[(Kind::Item, "Cast off")]));
    Ok(())
}

#[test]
fn powerpoint_the_notes_of_a_slide_take_nothing_from_its_layout() -> Tested<()> {
    let body = holder("<p:ph type=\"body\" idx=\"1\"/>", "", &line("", "Cast off"));
    let both = relations(&[
        ("slideLayout", "../slideLayouts/slideLayout1.xml"),
        ("notesSlide", "../notesSlides/notesSlide1.xml"),
    ]);
    let files = deck_files(&[shown(&body)])
        .with("ppt/notesSlides/notesSlide1.xml", &notes_xml(&body))
        .with("ppt/slides/_rels/slide1.xml.rels", &both)
        .with("ppt/slideLayouts/slideLayout1.xml", &sheet("sldLayout", "", DOTTED));
    assert_eq!(told(files)?, said(&[(Kind::Item, "Cast off"), (Kind::Paragraph, "Notes: Cast off")]));
    Ok(())
}

#[test]
fn powerpoint_a_layout_that_many_slides_share_is_read_once() -> Tested<()> {
    let body = holder("<p:ph idx=\"1\"/>", "", &line("", "Cast off"));
    let slides = vec![body.as_str(); 24];
    let wide = format!("<!--{}-->", " ".repeat(24 << 20));
    let design = Designed { layout: &wide, master: "", styles: DOTTED };
    assert_eq!(told(designed(&slides, &design))?, said(&[(Kind::Item, "Cast off"); 24]));
    Ok(())
}

#[test]
fn powerpoint_a_layout_that_cannot_be_read_costs_the_bullets_alone_and_is_named_once() -> Tested<()> {
    let body = holder("<p:ph idx=\"1\"/>", "", &line("", "Cast off"));
    let link = relations(&[("slideLayout", "../slideLayouts/slideLayout1.xml")]);
    let broken = [
        ("<p:sldLayout".to_owned(), String::new()),
        (sheet("sldLayout", "", DOTTED), "<Relationships".to_owned()),
        (format!("<!--{}--><p:cSld", " ".repeat(24 << 20)), String::new()),
    ];
    for (layout, behind) in broken {
        let mut files = deck_files(&(0..24).map(|_| shown(&body)).collect::<Vec<_>>())
            .with("ppt/slideLayouts/slideLayout1.xml", &layout);
        for number in 1..=24 {
            files = files.with(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &link);
        }
        if !behind.is_empty() {
            files = files.with("ppt/slideLayouts/_rels/slideLayout1.xml.rels", &behind);
        }
        let read = told(files)?;
        let (note, rest) = read.split_first().ok_or("a note")?;
        assert_eq!(note.0, Kind::Paragraph);
        assert!(note.1.starts_with("The bullets that slides take from their layout could not be read: "), "{}", note.1);
        assert_eq!(rest, vec![(Kind::Paragraph, "Cast off".to_owned()); 24]);
    }
    Ok(())
}

#[test]
fn powerpoint_a_title_follows_the_titles_above_it() -> Tested<()> {
    let slide = holder("<p:ph type=\"title\"/>", "", &line("", "Tides"));
    let styles = format!(
        "<p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle></p:txStyles>",
        first(FIGURE),
        first(NONE)
    );
    let title = holder("<p:ph type=\"title\"/>", "", "");
    for (layout, master) in [("", ""), (title.as_str(), ""), ("", title.as_str()), (title.as_str(), title.as_str())] {
        let design = Designed { layout, master, styles: &styles };
        assert_eq!(told(designed(&[&slide], &design))?, said(&[(Kind::Heading(1), "1. Tides")]), "{layout} {master}");
    }
    Ok(())
}

#[test]
fn powerpoint_a_line_below_the_last_level_is_one_of_the_last() -> Tested<()> {
    let styled = "<a:lvl1pPr><a:buChar char=\"-\"/></a:lvl1pPr><a:lvl9pPr><a:buNone/></a:lvl9pPr><a:lvl0pPr/><a:lvl10pPr/>\
                  <p:lvl1pPr><a:buNone/></p:lvl1pPr>";
    let lines = [
        line("<a:pPr lvl=\"8\"/>", "ninth"),
        line("<a:pPr lvl=\"12\"/>", "deeper"),
        line("<a:pPr lvl=\"1\"/>", "second"),
        line("<a:pPr><p:buNone/></a:pPr>", "first"),
        line(&format!("<a:pPr><a:buAutoNum type=\"arabic{}Period\"/></a:pPr>", "x".repeat(30)), "counted"),
    ];
    let expected = [
        (Kind::Paragraph, "ninth"),
        (Kind::Paragraph, "deeper"),
        (Kind::Item, "second"),
        (Kind::Item, "first"),
        (Kind::Item, "1 counted"),
    ];
    assert_eq!(told(deck_files(&[shown(&holder("", styled, &lines.concat()))]))?, said(&expected));
    Ok(())
}

#[test]
fn powerpoint_bullets_are_taken_from_as_many_layouts_and_boxes_as_are_held() -> Tested<()> {
    let body = holder("<p:ph idx=\"1\"/>", "", &line("", "Cast off"));
    let slides: Vec<_> = (0..513).map(|_| shown(&body)).collect();
    let dotted = sheet("sldLayout", &holder("<p:ph idx=\"1\"/>", &first(DOT), ""), "");
    let mut files = deck_files(&slides);
    for number in 1..=slides.len() {
        let link = relations(&[("slideLayout", &format!("../slideLayouts/slideLayout{number}.xml"))]);
        files = files
            .with(&format!("ppt/slides/_rels/slide{number}.xml.rels"), &link)
            .with(&format!("ppt/slideLayouts/slideLayout{number}.xml"), &dotted);
    }
    let read = told(files)?;
    let (last, before) = read.split_last().ok_or("the slides")?;
    assert_eq!((last.0, before.len()), (Kind::Paragraph, 512));
    assert!(before.iter().all(|piece| piece.0 == Kind::Item));
    let layout = joined(1..=65, |number| {
        holder(&format!("<p:ph idx=\"{number}\"/>"), &first(if number == 1 { NONE } else { DOT }), "")
    });
    let design = Designed { layout: &layout, master: "", styles: "" };
    let slide = [64, 65].map(|number| holder(&format!("<p:ph idx=\"{number}\"/>"), "", &line("", "Cast off"))).concat();
    let expected = [(Kind::Item, "Cast off"), (Kind::Paragraph, "Cast off")];
    assert_eq!(told(designed(&[&slide], &design))?, said(&expected));
    Ok(())
}
