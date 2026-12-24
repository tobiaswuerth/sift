use std::io::Read;
use std::rc::Rc;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::raised::RunHeight;
use crate::symbols::symbol;
use crate::table::span;

use super::form::read_field;
use super::items::{Attachment, Item, NoteKind, NoteMark, Paragraph, ParagraphMark};
use super::merges::{RowDraft, Square, TableDraft, Vertical};
use super::story::{Rules, SECTION, passed_over};
use super::styles::{ParagraphFormat, Visibility};

const PAGE_BREAK: &str = "page";
const MERGE_START: &str = "restart";

#[derive(Clone, Copy)]
enum Sign {
    Letter(&'static str),
    Break,
    Rendered,
    Note(NoteKind),
}

struct Signed {
    name: &'static str,
    sign: Sign,
}

const SIGNS: [Signed; 7] = [
    Signed { name: "tab", sign: Sign::Letter("\t") },
    Signed { name: "cr", sign: Sign::Letter("\n") },
    Signed { name: "noBreakHyphen", sign: Sign::Letter("-") },
    Signed { name: "br", sign: Sign::Break },
    Signed { name: "lastRenderedPageBreak", sign: Sign::Rendered },
    Signed { name: "footnoteReference", sign: Sign::Note(NoteKind::Foot) },
    Signed { name: "endnoteReference", sign: Sign::Note(NoteKind::End) },
];

pub(super) fn read_items<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    found: &mut impl FnMut(Item) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    let mut joined = None;
    read_blocks(events, rules, &mut joined, found)?;
    joined.map_or(Ok(()), |paragraph| found(numbered(paragraph, rules)))
}

fn read_blocks<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    joined: &mut Option<Paragraph>,
    found: &mut impl FnMut(Item) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        read_block(events, rules, &child, joined, found)?;
    }
    Ok(())
}

pub(super) fn collected<R: Read>(events: &mut Events<R>, rules: Rules<'_>) -> Result<Vec<Item>, ConvertFault> {
    let mut items = Vec::new();
    read_items(events, rules, &mut |item: Item| {
        rules.budget.take()?;
        items.push(item);
        Ok(())
    })?;
    Ok(items)
}

fn read_block<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    child: &Tag,
    joined: &mut Option<Paragraph>,
    found: &mut impl FnMut(Item) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    if child.is(Namespace::Word, "p") {
        let mut paragraph = joined.take().map_or_else(Paragraph::new, Paragraph::joined);
        read_inline(events, rules, &mut paragraph, Visibility::Shown)?;
        if paragraph.mark == ParagraphMark::Removed && !paragraph.closes {
            *joined = Some(paragraph);
            return Ok(());
        }
        return found(numbered(paragraph, rules));
    }
    if child.is(Namespace::Word, "tbl") {
        if let Some(paragraph) = joined.take() {
            found(numbered(paragraph, rules))?;
        }
        let mut table = TableDraft::default();
        read_rows(events, rules, &mut table)?;
        return found(Item::Table(table.finish()));
    }
    if child.is(Namespace::Word, "altChunk") {
        let mut holder = Paragraph::new();
        if let Some(part) = rules.relations.held(child, "id") {
            attach(&mut holder, rules, Attachment::Enclosed(Rc::clone(part)))?;
        }
        found(Item::Paragraph(holder))?;
        return events.skip();
    }
    if passed_over(child) {
        return events.skip();
    }
    read_blocks(events, rules, joined, found)
}

fn numbered(mut paragraph: Paragraph, rules: Rules<'_>) -> Item {
    let counts = rules.counts && (paragraph.mark == ParagraphMark::Shown || paragraph.shows());
    if let Some(place) = paragraph.place.filter(|_| counts) {
        paragraph.lead(rules.numbering.label(place, rules.listed()));
    }
    Item::Paragraph(paragraph)
}

fn read_inline<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
    mut sight: Visibility,
) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "fldChar") {
            paragraph.fields.turn(&child);
        }
        if child.is(Namespace::Word, "rPr") {
            sight = read_run_look(events, rules, paragraph)?;
        } else if sight == Visibility::Hidden || passed_over(&child) {
            events.skip()?;
        } else if child.is(Namespace::WordDrawing, "docPr") && child.flagged(Namespace::Unbound, "hidden") {
            sight = Visibility::Hidden;
            events.skip()?;
        } else if child.is(Namespace::Word, "pPr") {
            read_properties(events, rules, paragraph)?;
        } else {
            read_mark(events, rules, paragraph, &child)?;
        }
    }
    Ok(())
}

fn read_run_look<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
) -> Result<Visibility, ConvertFault> {
    let (mut own, mut styled) = (None, None);
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "vanish") {
            own = Some(Visibility::of(&child));
        } else if child.is(Namespace::Word, "rStyle") {
            styled = rules.styles.sight(child.attribute(Namespace::Word, "val"));
        } else if child.is(Namespace::Word, "vertAlign") {
            paragraph.height = RunHeight::of(child.attribute(Namespace::Word, "val"));
        }
        events.skip()?;
    }
    Ok(own.or(styled).unwrap_or(paragraph.sight))
}

fn read_properties<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
) -> Result<(), ConvertFault> {
    let mut style = None;
    let mut own = ParagraphFormat::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "pStyle") {
            style = child.attribute(Namespace::Word, "val").map(str::to_owned);
            events.skip()?;
        } else if child.is(Namespace::Word, SECTION) {
            paragraph.closes = rules.explicit();
            events.skip()?;
        } else if child.is(Namespace::Word, "rPr") {
            paragraph.mark = read_paragraph_mark(events)?;
        } else {
            own.read(events, &child)?;
        }
    }
    paragraph.sight = rules.styles.sight(style.as_deref()).unwrap_or(Visibility::Shown);
    let format = rules.styles.format(style.as_deref(), own);
    paragraph.kind = format.kind();
    paragraph.place = format.place();
    if paragraph.sight == Visibility::Hidden && paragraph.mark == ParagraphMark::Shown {
        paragraph.mark = ParagraphMark::Hidden;
    }
    paragraph.before = rules.explicit() && format.breaks_before();
    Ok(())
}

fn read_paragraph_mark<R: Read>(events: &mut Events<R>) -> Result<ParagraphMark, ConvertFault> {
    let mut mark = ParagraphMark::Shown;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "del") || child.is(Namespace::Word, "moveFrom") {
            mark = ParagraphMark::Removed;
        } else if child.is(Namespace::Word, "vanish") && mark == ParagraphMark::Shown {
            mark = if Visibility::of(&child) == Visibility::Hidden { ParagraphMark::Hidden } else { mark };
        }
        events.skip()?;
    }
    Ok(mark)
}

fn read_mark<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
    child: &Tag,
) -> Result<(), ConvertFault> {
    if let Some(sign) = sign(child) {
        apply(paragraph, rules, sign, child)?;
        return events.skip();
    }
    if child.is(Namespace::Word, "t") {
        paragraph.write(&events.passage()?);
    } else if is_symbol(child) {
        let [font, code] = ["font", "char"].map(|name| child.attribute(child.space(), name));
        draw(paragraph, symbol(font, code));
        events.skip()?;
    } else if let Some(told) = read_field(events, child)? {
        paragraph.write(&told);
    } else if child.is(Namespace::Word, "txbxContent") {
        let items = collected(events, rules.aside())?;
        attach(paragraph, rules, Attachment::TextBox(items))?;
    } else if child.is(Namespace::WordDrawing, "docPr") {
        if let Some(alternative) = described(child) {
            attach(paragraph, rules, Attachment::Picture(alternative.to_owned()))?;
        }
        events.skip()?;
    } else if let Some(part) = rules.relations.picture(child) {
        attach(paragraph, rules, Attachment::Shown(Rc::clone(part)))?;
        events.skip()?;
    } else {
        paragraph.height = RunHeight::Level;
        let sight = if child.is(Namespace::Word, "r") { paragraph.sight } else { Visibility::Shown };
        read_inline(events, rules, paragraph, sight)?;
    }
    Ok(())
}

fn is_symbol(element: &Tag) -> bool {
    element.is(Namespace::Word, "sym") || element.is(Namespace::NewSymbols, "symEx")
}

fn draw(paragraph: &mut Paragraph, sign: Option<char>) {
    if let Some(sign) = sign {
        paragraph.write(sign.encode_utf8(&mut [0; 4]));
    }
}

fn sign(element: &Tag) -> Option<Sign> {
    let signed = SIGNS.iter().find(|signed| signed.name == element.name());
    signed.filter(|_| element.space() == Namespace::Word).map(|signed| signed.sign)
}

fn apply(paragraph: &mut Paragraph, rules: Rules<'_>, sign: Sign, element: &Tag) -> Result<(), ConvertFault> {
    let page = rules.explicit() && element.attribute(Namespace::Word, "type") == Some(PAGE_BREAK);
    match sign {
        Sign::Letter(letter) => paragraph.write(letter),
        Sign::Break if page => turn(paragraph, rules)?,
        Sign::Break => paragraph.write("\n"),
        Sign::Rendered if rules.rendered() => turn(paragraph, rules)?,
        Sign::Rendered => {}
        Sign::Note(kind) => note(paragraph, rules, kind, element)?,
    }
    Ok(())
}

fn turn(paragraph: &mut Paragraph, rules: Rules<'_>) -> Result<(), ConvertFault> {
    rules.budget.take()?;
    paragraph.turn();
    Ok(())
}

fn attach(paragraph: &mut Paragraph, rules: Rules<'_>, attachment: Attachment) -> Result<(), ConvertFault> {
    rules.budget.take()?;
    paragraph.attach(attachment);
    Ok(())
}

fn note(paragraph: &mut Paragraph, rules: Rules<'_>, kind: NoteKind, element: &Tag) -> Result<(), ConvertFault> {
    let Some(id) = element.attribute(Namespace::Word, "id").filter(|_| rules.noted()) else { return Ok(()) };
    attach(paragraph, rules, Attachment::Note(NoteMark { kind, id: id.to_owned() }))
}

fn described(element: &Tag) -> Option<&str> {
    let named = |name: &str| element.attribute(Namespace::Unbound, name).map(str::trim).filter(|text| !text.is_empty());
    named("descr").or_else(|| named("title"))
}

fn read_rows<R: Read>(events: &mut Events<R>, rules: Rules<'_>, table: &mut TableDraft) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "tr") {
            rules.budget.take()?;
            let mut row = RowDraft::default();
            read_cells(events, rules, &mut row)?;
            table.push(row);
        } else if passed_over(&child) {
            events.skip()?;
        } else {
            read_rows(events, rules, table)?;
        }
    }
    Ok(())
}

fn read_cells<R: Read>(events: &mut Events<R>, rules: Rules<'_>, row: &mut RowDraft) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "tc") {
            rules.budget.take()?;
            read_cell(events, Rules { counts: rules.counts && !row.deleted, ..rules }, row)?;
        } else if child.is(Namespace::Word, "trPr") {
            read_row_properties(events, row)?;
        } else if passed_over(&child) {
            events.skip()?;
        } else {
            read_cells(events, rules, row)?;
        }
    }
    Ok(())
}

fn read_row_properties<R: Read>(events: &mut Events<R>, row: &mut RowDraft) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "del") {
            row.delete();
        } else if child.is(Namespace::Word, "gridBefore") {
            let told = child.attribute(Namespace::Word, "val").unwrap_or_default();
            row.begin_after(told.trim().parse().unwrap_or(0));
        }
        events.skip()?;
    }
    Ok(())
}

fn read_cell<R: Read>(events: &mut Events<R>, rules: Rules<'_>, row: &mut RowDraft) -> Result<(), ConvertFault> {
    let mut square = Square::new();
    let mut items = Vec::new();
    let mut keep = |item: Item| {
        rules.budget.take()?;
        items.push(item);
        Ok(())
    };
    let mut joined = None;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "tcPr") {
            read_square(events, &mut square)?;
        } else {
            read_block(events, rules, &child, &mut joined, &mut keep)?;
        }
    }
    joined.map_or(Ok(()), |paragraph| keep(numbered(paragraph, rules)))?;
    let absorbed = items.len();
    row.add(square, items);
    rules.budget.release(absorbed);
    Ok(())
}

fn read_square<R: Read>(events: &mut Events<R>, square: &mut Square) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "gridSpan") {
            square.cell.wide = span(child.attribute(Namespace::Word, "val"))?;
        } else if child.is(Namespace::Word, "vMerge") {
            let restart = child.attribute(Namespace::Word, "val") == Some(MERGE_START);
            square.vertical = if restart { Vertical::Restart } else { Vertical::Continue };
        }
        events.skip()?;
    }
    Ok(())
}
