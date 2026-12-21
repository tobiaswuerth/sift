use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::archive::Archive;
use crate::fault::ConvertFault;
use crate::office::{Skip, enabled, push};
use crate::table::{Cell, Table, Vertical, span};
use crate::xml::{Event, Events, XmlElement};

const DOCUMENT: &str = "word/document.xml";

#[derive(Clone, Copy)]
enum DraftKind {
    Paragraph,
    Item,
    Heading(u8),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WordSpot {
    Outside,
    Paragraph,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RowState {
    Open,
    Props,
    Skipped,
}

struct WordDraft {
    text: String,
    span: usize,
    vertical: Vertical,
}

struct WordScan {
    pieces: Vec<Piece>,
    page: u32,
    text: String,
    draft: DraftKind,
    hidden: bool,
    spot: WordSpot,
    row_state: RowState,
    table: Option<Table>,
    row: Vec<Cell>,
    cell: Option<WordDraft>,
    skip: Skip,
}

impl WordScan {
    const fn new() -> Self {
        Self {
            pieces: Vec::new(),
            page: 1,
            text: String::new(),
            draft: DraftKind::Paragraph,
            hidden: false,
            spot: WordSpot::Outside,
            row_state: RowState::Open,
            table: None,
            row: Vec::new(),
            cell: None,
            skip: Skip::new(),
        }
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let mut archive = Archive::open(bytes)?;
    let Some(entry) = archive.entry(DOCUMENT)? else {
        return Err(ConvertFault::Refused("the Word file does not hold word/document.xml".to_owned()));
    };
    let mut events = Events::new(entry);
    let mut word = WordScan::new();
    while let Some(event) = events.next()? {
        step(&mut word, event)?;
    }
    Ok(word.pieces)
}

fn step(word: &mut WordScan, event: Event) -> Result<(), ConvertFault> {
    match event {
        Event::Start(element) => open_element(word, &element),
        Event::Empty(element) => empty(word, &element),
        Event::End(name) => close_element(word, &name),
        Event::Text(text) => {
            if !word.skip.active() && word.spot == WordSpot::Text && !word.hidden {
                word.text.push_str(&text);
            }
            Ok(())
        }
    }
}

fn open_element(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if word.skip.open()? {
        return Ok(());
    }
    if begins_skip(word, element) {
        word.skip.begin();
        return Ok(());
    }
    match element.name() {
        "w:p" => begin_paragraph(word),
        "w:tbl" => begin_table(word),
        "w:tr" => begin_row(word),
        "w:trPr" => mark_props(word),
        "w:tc" => begin_cell(word),
        "w:r" => word.hidden = false,
        "w:t" => word.spot = WordSpot::Text,
        _ => leaf(word, element)?,
    }
    Ok(())
}

fn begins_skip(word: &WordScan, element: &XmlElement) -> bool {
    let name = element.name();
    matches!(name, "w:del" | "w:moveFrom") || (name == "w:tbl" && word.table.is_some())
}

fn empty(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if word.skip.active() {
        return Ok(());
    }
    mark_row(word, element);
    leaf(word, element)
}

fn mark_row(word: &mut WordScan, element: &XmlElement) {
    if element.name() == "w:del" && word.row_state == RowState::Props {
        word.row_state = RowState::Skipped;
    }
}

fn close_element(word: &mut WordScan, name: &str) -> Result<(), ConvertFault> {
    if word.skip.close() {
        return Ok(());
    }
    close_part(word, name)
}

fn close_part(word: &mut WordScan, name: &str) -> Result<(), ConvertFault> {
    match name {
        "w:p" => finish_paragraph(word)?,
        "w:t" => leave_text(word),
        "w:tc" => finish_cell(word),
        "w:tr" => finish_row(word)?,
        "w:trPr" => leave_props(word),
        "w:tbl" => finish_table(word)?,
        _ => {}
    }
    Ok(())
}

fn leaf(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "w:pStyle" => read_style(word, element),
        "w:outlineLvl" => read_outline(word, element),
        "w:numPr" if !matches!(word.draft, DraftKind::Heading(_)) => word.draft = DraftKind::Item,
        "w:gridSpan" => read_span(word, element)?,
        "w:vMerge" => read_merge(word, element),
        "wp:docPr" => add_alt(word, element),
        _ => marks(word, element)?,
    }
    Ok(())
}

fn marks(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    match element.name() {
        "w:tab" => push_char(word, '\t'),
        "w:cr" => push_char(word, '\n'),
        "w:noBreakHyphen" => push_char(word, '-'),
        "w:br" => line_break(word, element)?,
        "w:lastRenderedPageBreak" | "w:pageBreakBefore" => page_break(word)?,
        "w:vanish" => word.hidden = word.hidden || enabled(element.attribute("w:val")),
        _ => {}
    }
    Ok(())
}

fn begin_paragraph(word: &mut WordScan) {
    word.text.clear();
    word.draft = DraftKind::Paragraph;
    word.hidden = false;
    word.spot = WordSpot::Paragraph;
}

fn begin_table(word: &mut WordScan) {
    begin_paragraph(word);
    word.spot = WordSpot::Outside;
    word.table = Some(Table::new());
    word.row.clear();
    word.cell = None;
    word.row_state = RowState::Open;
}

fn begin_row(word: &mut WordScan) {
    word.row.clear();
    word.row_state = RowState::Open;
}

fn begin_cell(word: &mut WordScan) {
    begin_paragraph(word);
    word.spot = WordSpot::Outside;
    word.cell = Some(WordDraft { text: String::new(), span: 1, vertical: Vertical::None });
}

fn mark_props(word: &mut WordScan) {
    if word.row_state == RowState::Open {
        word.row_state = RowState::Props;
    }
}

fn leave_props(word: &mut WordScan) {
    if word.row_state == RowState::Props {
        word.row_state = RowState::Open;
    }
}

fn leave_text(word: &mut WordScan) {
    if word.spot == WordSpot::Text {
        word.spot = WordSpot::Paragraph;
    }
}

fn finish_paragraph(word: &mut WordScan) -> Result<(), ConvertFault> {
    let text = std::mem::take(&mut word.text);
    let body = text.trim();
    if word.table.is_some() {
        if let Some(cell) = word.cell.as_mut()
            && !body.is_empty()
        {
            if !cell.text.is_empty() {
                cell.text.push(' ');
            }
            cell.text.push_str(body);
        }
    } else if !body.is_empty() {
        let kind = current_kind(word);
        push(&mut word.pieces, kind, body, Place::Page(word.page))?;
    }
    word.draft = DraftKind::Paragraph;
    word.hidden = false;
    word.spot = WordSpot::Outside;
    Ok(())
}

fn finish_cell(word: &mut WordScan) {
    let Some(draft) = word.cell.take() else { return };
    if word.row_state == RowState::Skipped {
        return;
    }
    word.row.push(Cell { text: draft.text, span: draft.span, tall: 1, vertical: draft.vertical });
}

fn finish_row(word: &mut WordScan) -> Result<(), ConvertFault> {
    let state = word.row_state;
    word.row_state = RowState::Open;
    let cells = std::mem::take(&mut word.row);
    if state == RowState::Skipped {
        return Ok(());
    }
    if let Some(table) = word.table.as_mut() {
        table.push(cells)?;
    }
    Ok(())
}

fn finish_table(word: &mut WordScan) -> Result<(), ConvertFault> {
    word.row_state = RowState::Open;
    word.cell = None;
    word.row.clear();
    let Some(table) = word.table.take() else { return Ok(()) };
    let body = table.sealed().rendered();
    if !body.is_empty() {
        push(&mut word.pieces, Kind::Table, &body, Place::Page(word.page))?;
    }
    Ok(())
}

const fn current_kind(word: &WordScan) -> Kind {
    match word.draft {
        DraftKind::Heading(level) => Kind::Heading(level),
        DraftKind::Item => Kind::Item,
        DraftKind::Paragraph => Kind::Paragraph,
    }
}

fn read_style(word: &mut WordScan, element: &XmlElement) {
    if let Some(level) = element.attribute("w:val").and_then(heading_level) {
        word.draft = DraftKind::Heading(level);
    }
}

fn heading_level(style: &str) -> Option<u8> {
    let lowered = style.trim().to_ascii_lowercase();
    let rest = lowered.strip_prefix("heading")?.trim();
    let level = number(rest)?;
    (1..=6).contains(&level).then_some(level)
}

fn read_outline(word: &mut WordScan, element: &XmlElement) {
    let level = element
        .attribute("w:val")
        .and_then(|value| number(value.trim()))
        .and_then(|value| value.checked_add(1))
        .filter(|level| (1..=6).contains(level));
    if let Some(level) = level {
        word.draft = DraftKind::Heading(level);
    }
}

fn number(text: &str) -> Option<u8> {
    let mut letters = text.chars();
    let first = letters.next()?.to_digit(10)?;
    if letters.next().is_some() {
        return None;
    }
    Some(u8::try_from(first).unwrap_or(0))
}

fn read_span(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    let width = span(element.attribute("w:val"))?;
    if let Some(cell) = word.cell.as_mut() {
        cell.span = width;
    }
    Ok(())
}

fn read_merge(word: &mut WordScan, element: &XmlElement) {
    let Some(cell) = word.cell.as_mut() else { return };
    cell.vertical = if element.attribute("w:val") == Some("restart") { Vertical::Restart } else { Vertical::Continue };
}

fn add_alt(word: &mut WordScan, element: &XmlElement) {
    if word.spot == WordSpot::Outside || word.hidden {
        return;
    }
    let named = |name: &str| element.attribute(name).map(str::trim).filter(|text| !text.is_empty());
    let Some(text) = named("descr").or_else(|| named("title")) else { return };
    if word.text.chars().last().is_some_and(|letter| !letter.is_whitespace()) {
        word.text.push(' ');
    }
    word.text.push_str(text);
}

fn line_break(word: &mut WordScan, element: &XmlElement) -> Result<(), ConvertFault> {
    if word.hidden {
        return Ok(());
    }
    if element.attribute("w:type") == Some("page") {
        return page_break(word);
    }
    push_char(word, '\n');
    Ok(())
}

fn push_char(word: &mut WordScan, letter: char) {
    if word.spot != WordSpot::Outside && !word.hidden {
        word.text.push(letter);
    }
}

fn page_break(word: &mut WordScan) -> Result<(), ConvertFault> {
    if word.hidden {
        return Ok(());
    }
    if word.table.is_none() && word.spot != WordSpot::Outside {
        let text = std::mem::take(&mut word.text);
        if !text.trim().is_empty() {
            let kind = current_kind(word);
            push(&mut word.pieces, kind, text.trim(), Place::Page(word.page))?;
        }
    }
    word.page = word.page.saturating_add(1);
    Ok(())
}
