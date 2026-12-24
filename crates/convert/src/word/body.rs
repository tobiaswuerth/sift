use std::io::Read;
use std::rc::Rc;

use crate::fault::ConvertFault;
use crate::office::xml::{Events, Namespace, Tag};
use crate::table::span;

use super::items::{Attachment, Item, NoteKind, NoteMark, Paragraph};
use super::merges::{RowDraft, Square, TableDraft, Vertical};
use super::story::Rules;
use super::styles::ParagraphFormat;

const PASSED_OVER: [&str; 16] = [
    "del",
    "moveFrom",
    "pPrChange",
    "rPrChange",
    "tcPrChange",
    "trPrChange",
    "tblPrChange",
    "sectPrChange",
    "instrText",
    "delText",
    "delInstrText",
    "softHyphen",
    "sym",
    "tblPr",
    "tblGrid",
    "tblPrEx",
];
const PAGE_SECTIONS: [&str; 3] = ["nextPage", "oddPage", "evenPage"];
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
    while let Some(child) = events.child()? {
        read_block(events, rules, &child, found)?;
    }
    Ok(())
}

pub(super) fn collected<R: Read>(events: &mut Events<R>, rules: Rules<'_>) -> Result<Vec<Item>, ConvertFault> {
    let mut items = Vec::new();
    read_items(events, rules, &mut |item: Item| {
        items.push(item);
        Ok(())
    })?;
    Ok(items)
}

fn read_block<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    child: &Tag,
    found: &mut impl FnMut(Item) -> Result<(), ConvertFault>,
) -> Result<(), ConvertFault> {
    if child.is(Namespace::Word, "p") {
        let mut paragraph = Paragraph::new();
        read_inline(events, rules, &mut paragraph)?;
        return found(Item::Paragraph(paragraph));
    }
    if child.is(Namespace::Word, "tbl") {
        let mut table = TableDraft::default();
        read_rows(events, rules, &mut table)?;
        return found(Item::Table(table.finish()));
    }
    if passed_over(child) {
        return events.skip();
    }
    read_items(events, rules, found)
}

fn passed_over(element: &Tag) -> bool {
    let word = element.space() == Namespace::Word && PASSED_OVER.contains(&element.name());
    word || element.is(Namespace::Compatibility, "Fallback")
}

fn read_inline<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
) -> Result<(), ConvertFault> {
    let mut hidden = false;
    while let Some(child) = events.child()? {
        if hidden || passed_over(&child) {
            events.skip()?;
        } else if child.is(Namespace::Word, "rPr") {
            hidden = vanished(events)?;
        } else if child.is(Namespace::WordDrawing, "docPr") && child.flagged(Namespace::Unbound, "hidden") {
            hidden = true;
            events.skip()?;
        } else if child.is(Namespace::Word, "pPr") {
            read_properties(events, rules, paragraph)?;
        } else {
            read_mark(events, rules, paragraph, &child)?;
        }
    }
    Ok(())
}

fn vanished<R: Read>(events: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut hidden = false;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "vanish") {
            hidden = child.on(Namespace::Word, "val");
        }
        events.skip()?;
    }
    Ok(hidden)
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
        } else if child.is(Namespace::Word, "sectPr") {
            let starts = section_starts_page(events)?;
            paragraph.after = rules.explicit() && starts;
        } else {
            own.read(events, &child)?;
        }
    }
    let format = rules.styles.format(style.as_deref(), own);
    paragraph.kind = format.kind();
    paragraph.before = rules.explicit() && format.breaks_before();
    Ok(())
}

fn section_starts_page<R: Read>(events: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut starts = true;
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "type") {
            starts = child.attribute(Namespace::Word, "val").is_none_or(|kind| PAGE_SECTIONS.contains(&kind));
        }
        events.skip()?;
    }
    Ok(starts)
}

fn read_mark<R: Read>(
    events: &mut Events<R>,
    rules: Rules<'_>,
    paragraph: &mut Paragraph,
    child: &Tag,
) -> Result<(), ConvertFault> {
    if let Some(sign) = sign(child) {
        apply(paragraph, rules, sign, child);
        return events.skip();
    }
    if child.is(Namespace::Word, "t") {
        paragraph.write(&events.passage()?);
    } else if child.is(Namespace::Word, "txbxContent") {
        paragraph.attach(Attachment::TextBox(collected(events, rules.aside())?));
    } else if child.is(Namespace::WordDrawing, "docPr") {
        if let Some(alternative) = described(child) {
            paragraph.attach(Attachment::Picture(alternative.to_owned()));
        }
        events.skip()?;
    } else if let Some(part) = rules.relations.picture(child) {
        paragraph.attach(Attachment::Shown(Rc::clone(part)));
        events.skip()?;
    } else {
        read_inline(events, rules, paragraph)?;
    }
    Ok(())
}

fn sign(element: &Tag) -> Option<Sign> {
    let signed = SIGNS.iter().find(|signed| signed.name == element.name());
    signed.filter(|_| element.space() == Namespace::Word).map(|signed| signed.sign)
}

fn apply(paragraph: &mut Paragraph, rules: Rules<'_>, sign: Sign, element: &Tag) {
    let page = rules.explicit() && element.attribute(Namespace::Word, "type") == Some(PAGE_BREAK);
    match sign {
        Sign::Letter(letter) => paragraph.write(letter),
        Sign::Break if page => paragraph.turn(),
        Sign::Break => paragraph.write("\n"),
        Sign::Rendered if rules.rendered() => paragraph.turn(),
        Sign::Rendered => {}
        Sign::Note(kind) => note(paragraph, rules, kind, element),
    }
}

fn note(paragraph: &mut Paragraph, rules: Rules<'_>, kind: NoteKind, element: &Tag) {
    let Some(id) = element.attribute(Namespace::Word, "id").filter(|_| rules.noted()) else { return };
    paragraph.attach(Attachment::Note(NoteMark { kind, id: id.to_owned() }));
}

fn described(element: &Tag) -> Option<&str> {
    let named = |name: &str| element.attribute(Namespace::Unbound, name).map(str::trim).filter(|text| !text.is_empty());
    named("descr").or_else(|| named("title"))
}

fn read_rows<R: Read>(events: &mut Events<R>, rules: Rules<'_>, table: &mut TableDraft) -> Result<(), ConvertFault> {
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "tr") {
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
            read_cell(events, rules, row)?;
        } else if child.is(Namespace::Word, "trPr") {
            if deleted(events)? {
                row.delete();
            }
        } else if passed_over(&child) {
            events.skip()?;
        } else {
            read_cells(events, rules, row)?;
        }
    }
    Ok(())
}

fn deleted<R: Read>(events: &mut Events<R>) -> Result<bool, ConvertFault> {
    let mut deleted = false;
    while let Some(child) = events.child()? {
        deleted = deleted || child.is(Namespace::Word, "del");
        events.skip()?;
    }
    Ok(deleted)
}

fn read_cell<R: Read>(events: &mut Events<R>, rules: Rules<'_>, row: &mut RowDraft) -> Result<(), ConvertFault> {
    let mut square = Square::new();
    let mut items = Vec::new();
    let mut keep = |item: Item| {
        items.push(item);
        Ok(())
    };
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "tcPr") {
            read_square(events, &mut square)?;
        } else {
            read_block(events, rules, &child, &mut keep)?;
        }
    }
    row.add(square, items);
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
