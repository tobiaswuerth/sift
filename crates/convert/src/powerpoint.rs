use std::collections::BTreeSet;

use sift_core::num::thin;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::archive::{Archive, resolve};
use crate::fault::ConvertFault;
use crate::links::{NOTES_SUFFIX, folder, presentation_rels, related, relationships, slide_ids};
use crate::office::{Skip, append, enabled, flagged, push};
use crate::table::{Cell, Table, Vertical, span};
use crate::xml::{Event, Events, XmlElement};

const NOTES_PREFIX: &str = "Notes: ";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Voice {
    Slide,
    Notes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlideView {
    Visible,
    Hidden,
    Ignored,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlideSpot {
    Outside,
    Paragraph,
    Text,
}

struct SlideDraft {
    text: String,
    span: usize,
    tall: usize,
    skipped: bool,
}

struct Slide {
    pieces: Vec<Piece>,
    number: u32,
    voice: Voice,
    hidden: bool,
    text: String,
    spot: SlideSpot,
    shape_heading: Option<u8>,
    bullet: bool,
    view: SlideView,
    table: Option<Table>,
    row: Vec<Cell>,
    cell: Option<SlideDraft>,
    skip: Skip,
}

impl Slide {
    const fn new(number: u32, voice: Voice) -> Self {
        Self {
            pieces: Vec::new(),
            number,
            voice,
            hidden: false,
            text: String::new(),
            spot: SlideSpot::Outside,
            shape_heading: None,
            bullet: false,
            view: SlideView::Visible,
            table: None,
            row: Vec::new(),
            cell: None,
            skip: Skip::new(),
        }
    }
}

struct SlideResult {
    pieces: Vec<Piece>,
    hidden: bool,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(bytes)?;
    let ids = slide_ids(&mut archive)?;
    let rels = presentation_rels(&mut archive)?;
    let mut seen = BTreeSet::new();
    let mut pieces = Vec::new();
    for (number, id) in (1_usize..).zip(&ids) {
        let target = rels.get(id).ok_or_else(|| missing_slide(id))?;
        let path = resolve("ppt", target)?;
        if !seen.insert(path.clone()) {
            return Err(cycle(&path));
        }
        let slide = read_slide(&mut archive, &path, thin(number), Voice::Slide)?;
        if slide.hidden {
            continue;
        }
        append(&mut pieces, slide.pieces)?;
        let notes = relationships(&mut archive, &related(&path), NOTES_SUFFIX)?;
        let Some(notes_target) = notes.values().next() else { continue };
        let notes_path = resolve(folder(&path), notes_target)?;
        if !seen.insert(notes_path.clone()) {
            return Err(cycle(&notes_path));
        }
        let spoken = read_slide(&mut archive, &notes_path, thin(number), Voice::Notes)?;
        append(&mut pieces, spoken.pieces)?;
    }
    Ok(pieces)
}

fn read_slide(archive: &mut Archive<'_>, path: &str, number: u32, voice: Voice) -> Result<SlideResult, ConvertFault> {
    let Some(entry) = archive.entry(path)? else {
        return Err(ConvertFault::Refused(format!("the deck names `{path}`, which the file does not hold")));
    };
    let mut events = Events::new(entry);
    let mut slide = Slide::new(number, voice);
    while let Some(event) = events.next()? {
        step(&mut slide, event)?;
    }
    Ok(SlideResult { pieces: slide.pieces, hidden: slide.hidden })
}

fn step(slide: &mut Slide, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) => open_element(slide, &element),
        Event::Empty(element) => empty(slide, &element),
        Event::End(name) => close_element(slide, &name),
        Event::Text(text) => {
            if !slide.skip.active() && slide.spot == SlideSpot::Text && visible(slide) {
                slide.text.push_str(&text);
            }
            Ok(())
        }
    }
}

fn open_element(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    if slide.skip.open()? {
        return Ok(());
    }
    let name = element.name();
    if name == "a:tbl" && slide.table.is_some() {
        slide.skip.begin();
        return Ok(());
    }
    if name == "p:sld" {
        slide.hidden = hidden_show(element.attribute("show"));
        return Ok(());
    }
    if is_shape(name) {
        begin_shape(slide);
        return Ok(());
    }
    open_part(slide, element)
}

fn is_shape(name: &str) -> bool {
    matches!(name, "p:sp" | "p:pic" | "p:graphicFrame" | "p:grpSp" | "p:cxnSp")
}

fn open_part(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "a:p" => begin_paragraph(slide),
        "a:t" => slide.spot = SlideSpot::Text,
        "a:tbl" => begin_table(slide),
        "a:tr" => slide.row.clear(),
        "a:tc" => return begin_cell(slide, element),
        _ => return leaf(slide, element),
    }
    Ok(())
}

fn empty(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    if slide.skip.active() {
        return Ok(());
    }
    leaf(slide, element)
}

fn close_element(slide: &mut Slide, name: &str) -> Result<(), ConvertFault> {
    if slide.skip.close() {
        return Ok(());
    }
    match name {
        "a:p" => finish_paragraph(slide)?,
        "a:t" => leave_text(slide),
        "a:tc" => finish_cell(slide),
        "a:tr" => finish_row(slide)?,
        "a:tbl" => finish_table(slide)?,
        _ => {}
    }
    Ok(())
}

fn leaf(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "p:cNvPr" => read_shape_name(slide, element)?,
        "p:ph" => read_placeholder(slide, element),
        "a:pPr" if element.attribute("lvl").is_some() => slide.bullet = true,
        "a:buChar" | "a:buAutoNum" => slide.bullet = true,
        "a:buNone" => slide.bullet = false,
        "a:br" => push_char(slide, '\n'),
        _ => {}
    }
    Ok(())
}

fn begin_shape(slide: &mut Slide) {
    slide.text.clear();
    slide.spot = SlideSpot::Outside;
    slide.shape_heading = None;
    slide.bullet = false;
    slide.view = SlideView::Visible;
}

fn begin_paragraph(slide: &mut Slide) {
    slide.text.clear();
    slide.spot = SlideSpot::Paragraph;
    slide.bullet = false;
}

fn begin_table(slide: &mut Slide) {
    begin_paragraph(slide);
    slide.spot = SlideSpot::Outside;
    slide.table = Some(Table::new());
    slide.row.clear();
    slide.cell = None;
}

fn begin_cell(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    begin_paragraph(slide);
    slide.spot = SlideSpot::Outside;
    let width = span(element.attribute("gridSpan"))?;
    let height = span(element.attribute("rowSpan"))?;
    let skipped = flagged(element.attribute("hMerge")) || flagged(element.attribute("vMerge"));
    slide.cell = Some(SlideDraft { text: String::new(), span: width, tall: height, skipped });
    Ok(())
}

fn leave_text(slide: &mut Slide) {
    if slide.spot == SlideSpot::Text {
        slide.spot = SlideSpot::Paragraph;
    }
}

fn finish_paragraph(slide: &mut Slide) -> Result<(), ConvertFault> {
    let text = std::mem::take(&mut slide.text);
    let body = text.trim();
    if slide.table.is_some() {
        append_cell(slide, body);
    } else if !body.is_empty() && visible(slide) {
        let kind = current_kind(slide);
        let own = if slide.voice == Voice::Notes { format!("{NOTES_PREFIX}{body}") } else { body.to_owned() };
        push(&mut slide.pieces, kind, &own, Place::Slide(slide.number))?;
    }
    slide.bullet = false;
    slide.spot = SlideSpot::Outside;
    Ok(())
}

fn append_cell(slide: &mut Slide, body: &str) {
    let Some(cell) = slide.cell.as_mut() else { return };
    if cell.skipped || body.is_empty() {
        return;
    }
    if !cell.text.is_empty() {
        cell.text.push(' ');
    }
    cell.text.push_str(body);
}

fn finish_cell(slide: &mut Slide) {
    let Some(draft) = slide.cell.take() else { return };
    if draft.skipped {
        return;
    }
    slide.row.push(Cell { text: draft.text, span: draft.span, tall: draft.tall.max(1), vertical: Vertical::None });
}

fn finish_row(slide: &mut Slide) -> Result<(), ConvertFault> {
    let cells = std::mem::take(&mut slide.row);
    if let Some(table) = slide.table.as_mut() {
        table.push(cells)?;
    }
    Ok(())
}

fn finish_table(slide: &mut Slide) -> Result<(), ConvertFault> {
    slide.cell = None;
    slide.row.clear();
    let Some(table) = slide.table.take() else { return Ok(()) };
    let body = table.sealed().rendered();
    if !body.is_empty() && visible(slide) {
        push(&mut slide.pieces, Kind::Table, &body, Place::Slide(slide.number))?;
    }
    Ok(())
}

const fn current_kind(slide: &Slide) -> Kind {
    if let Some(level) = slide.shape_heading {
        return Kind::Heading(level);
    }
    if slide.bullet { Kind::Item } else { Kind::Paragraph }
}

const fn visible(slide: &Slide) -> bool {
    !slide.hidden && matches!(slide.view, SlideView::Visible)
}

fn read_placeholder(slide: &mut Slide, element: &XmlElement) {
    match (element.attribute("type").unwrap_or_default(), slide.view) {
        ("title" | "ctrTitle", _) => slide.shape_heading = Some(1),
        ("subTitle", _) => slide.shape_heading = Some(2),
        ("sldImg" | "sldNum" | "hdr" | "ftr" | "dt", SlideView::Visible) => {
            slide.view = SlideView::Ignored;
        }
        _ => {}
    }
}

fn read_shape_name(slide: &mut Slide, element: &XmlElement) -> Result<(), ConvertFault> {
    if flagged(element.attribute("hidden")) {
        slide.view = SlideView::Hidden;
        return Ok(());
    }
    if !visible(slide) || slide.voice == Voice::Notes {
        return Ok(());
    }
    let named = |name: &str| element.attribute(name).map(str::trim).filter(|text| !text.is_empty());
    let Some(text) = named("descr").or_else(|| named("title")) else { return Ok(()) };
    push(&mut slide.pieces, Kind::Paragraph, text, Place::Slide(slide.number))
}

fn push_char(slide: &mut Slide, letter: char) {
    if slide.spot != SlideSpot::Outside && visible(slide) {
        slide.text.push(letter);
    }
}

fn hidden_show(value: Option<&str>) -> bool {
    value.is_some_and(|text| !enabled(Some(text)))
}

fn missing_slide(id: &str) -> ConvertFault {
    ConvertFault::Refused(format!("the deck names slide relationship `{id}`, which the file does not hold"))
}

fn cycle(path: &str) -> ConvertFault {
    ConvertFault::Refused(format!("the deck references `{path}` in a cycle"))
}
