use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::html_text::prose;
use crate::office::{Docx, Files, Tested, convert, deck, notes, paragraph, placed, shown, style, styles, word};
use crate::open_furniture::styled;
use crate::open_kit::{body_of, content, veil, words};

const HIDDEN: &str = "text-properties text:display=\"none\"";
const MOST_PARTS: usize = 1 << 19;
const TOO_MUCH: &str = "a table or a note holds more parts than the converter keeps at once: split the file";

fn sectioned(text: &str, kind: &str) -> String {
    let own = format!("<w:sectPr><w:type w:val=\"{kind}\"/></w:sectPr>");
    format!("<w:p><w:pPr>{own}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn read(body: &str) -> Tested<Vec<Piece>> {
    convert("plan.docx", word(body)?)
}

fn said(body: &str) -> Tested<Vec<String>> {
    Ok(read(body)?.into_iter().map(|piece| piece.text).collect())
}

#[test]
fn a_section_begins_as_its_own_mark_says_and_not_the_one_before_it() -> Tested<()> {
    let last = "<w:sectPr><w:type w:val=\"continuous\"/></w:sectPr>";
    let body = [sectioned("One", "continuous"), sectioned("Two", "nextPage"), paragraph("Three"), last.to_owned()];
    let expected =
        [placed(1, Kind::Paragraph, "One"), placed(2, Kind::Paragraph, "Two"), placed(2, Kind::Paragraph, "Three")];
    assert_eq!(read(&body.concat())?, expected);
    let old = "<w:sectPr><w:type w:val=\"continuous\"/><w:sectPrChange><w:sectPr><w:type w:val=\"nextPage\"/>\
               </w:sectPr></w:sectPrChange></w:sectPr>";
    let changed = format!("<w:p><w:pPr>{old}</w:pPr><w:r><w:t>One</w:t></w:r></w:p>{}{last}", paragraph("Two"));
    assert_eq!(read(&changed)?, [placed(1, Kind::Paragraph, "One"), placed(1, Kind::Paragraph, "Two")]);
    Ok(())
}

fn row(properties: &str, cells: &[&str]) -> String {
    let cells = cells.iter().map(|cell| format!("<w:tc>{cell}</w:tc>")).collect::<Vec<_>>().concat();
    format!("<w:tr><w:trPr>{properties}</w:trPr>{cells}</w:tr>")
}

fn table(rows: &[String]) -> String {
    format!("<w:tbl>{}</w:tbl>", rows.concat())
}

#[test]
fn a_row_that_begins_after_the_first_columns_keeps_its_cells_under_theirs() -> Tested<()> {
    let [one, two, three, four] = ["A", "B", "C", "D"].map(paragraph);
    let shifted = [row("", &[&one, &two, &three]), row("<w:gridBefore w:val=\"1\"/>", &[&four, &three])];
    assert_eq!(said(&table(&shifted))?, ["| A | B | C |\n| --- | --- | --- |\n|  | D | C |"]);
    let merged = |text: &str, mark: &str| format!("<w:tcPr><w:vMerge{mark}/></w:tcPr>{text}");
    let (first, next) = (merged(&two, " w:val=\"restart\""), merged(&paragraph(""), ""));
    let merging = [row("", &[&one, &first, &three]), row("<w:gridBefore w:val=\"1\"/>", &[&next, &four])];
    let html = "<table>\n<tr><td>A</td><td rowspan=\"2\">B</td><td>C</td></tr>\n<tr><td></td><td>D</td></tr>\n</table>";
    assert_eq!(said(&table(&merging))?, [html]);
    let wider = [row("", &[&one, &two, &three]), row("<w:gridBefore w:val=\"2\"/>", &[&four])];
    assert_eq!(
        said(&table(&wider))?,
        ["<table>\n<tr><td>A</td><td>B</td><td>C</td></tr>\n<tr><td colspan=\"2\"></td><td>D</td></tr>\n</table>"]
    );
    let unmoved = [row("<w:gridBefore w:val=\"0\"/>", &[&one, &two]), row("<w:gridBefore/>", &[&three, &four])];
    assert_eq!(said(&table(&unmoved))?, ["| A | B |\n| --- | --- |\n| C | D |"]);
    let bare = [row("", &[&one, &two]), row("<w:gridBefore w:val=\"1\"/>", &[])];
    assert_eq!(said(&table(&bare))?, ["| A | B |\n| --- | --- |"]);
    Ok(())
}

#[test]
fn the_reading_above_a_word_is_not_mixed_into_it() -> Tested<()> {
    let ruby = |reading: &str, base: &str| {
        let part = |name: &str, text: &str| format!("<w:{name}><w:r><w:t>{text}</w:t></w:r></w:{name}>");
        format!("<w:r><w:ruby><w:rubyPr/>{}{}</w:ruby></w:r>", part("rt", reading), part("rubyBase", base))
    };
    let body = format!("<w:p>{}{}</w:p>", ruby("とう", "東"), ruby("きょう", "京"));
    assert_eq!(said(&body)?, ["東京"]);
    Ok(())
}

#[test]
fn a_symbol_is_the_letter_its_font_shows() -> Tested<()> {
    let signs = |font: &str, codes: &[&str]| -> Tested<String> {
        let runs = codes
            .iter()
            .map(|code| format!("<w:r><w:sym w:font=\"{font}\" w:char=\"{code}\"/></w:r>"))
            .collect::<Vec<_>>()
            .concat();
        Ok(said(&format!("<w:p><w:r><w:t>a</w:t></w:r>{runs}<w:r><w:t>z</w:t></w:r></w:p>"))?.concat())
    };
    assert_eq!(signs("Symbol", &["F0B3", "F061", "F057", "F0A3", "f0b7", "0044"])?, "a≥αΩ≤•Δz");
    assert_eq!(signs("symbol", &["F021", "F07E", "F0A0", "F0E5", "F0F1", "F0F2", "F020"])?, "a!∼€∑⟩∫ z");
    assert_eq!(
        signs("Symbol", &["F07F", "F09F", "F0E6", "F0FF", "F01F"])?,
        "a\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}z"
    );
    assert_eq!(signs("Wingdings", &["F0FC", "F0FB", "F0E0", "F04A", "F0FE", "F0A8", "F001"])?, "a✓✗→☺☑◻\u{fffd}z");
    assert_eq!(signs("Webdings", &["F0FC"])?, "a\u{fffd}z");
    assert_eq!(signs("Times New Roman", &["2265", "00B0"])?, "a≥°z");
    assert_eq!(signs("Symbol", &["2265"])?, "a≥z");
    assert_eq!(signs("Wingdings", &["2713"])?, "a✓z");
    assert_eq!(signs("Arial", &["F0B7"])?, "a\u{fffd}z");
    assert_eq!(signs("Symbol", &["", "xyz", "FFFFFFFFF"])?, "az");
    assert_eq!(signs("Arial", &["D800"])?, "a\u{fffd}z");
    Ok(())
}

fn veiled(kind: &str, id: &str, based: &str, vanish: &str) -> String {
    let based = if based.is_empty() { String::new() } else { format!("<w:basedOn w:val=\"{based}\"/>") };
    format!("<w:style w:type=\"{kind}\" w:styleId=\"{id}\">{based}<w:rPr>{vanish}</w:rPr></w:style>")
}

#[test]
fn text_hidden_by_a_named_style_is_left_out_and_what_a_run_says_itself_counts() -> Tested<()> {
    let known = [
        veiled("character", "Secret", "", "<w:vanish/>"),
        veiled("character", "Deeper", "Secret", "<w:b/>"),
        veiled("character", "Open", "Secret", "<w:vanish w:val=\"0\"/>"),
        veiled("paragraph", "Veil", "", "<w:vanish/>"),
        veiled("paragraph", "Under", "Veil", ""),
        style("Plain", "Body Text", ""),
    ];
    let run = |properties: &str, text: &str| format!("<w:r><w:rPr>{properties}</w:rPr><w:t>{text}</w:t></w:r>");
    let styled = |style: &str, text: &str| run(&format!("<w:rStyle w:val=\"{style}\"/>"), text);
    let shown = "<w:vanish w:val=\"0\"/>";
    let first = [
        run("", "a"),
        styled("Secret", "x"),
        styled("Deeper", "x"),
        styled("Open", "b"),
        run(&format!("<w:rStyle w:val=\"Secret\"/>{shown}"), "c"),
        run("<w:rStyle w:val=\"Open\"/><w:vanish/>", "x"),
        styled("Unknown", "d"),
    ];
    let under = |style: &str, runs: &str| format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{runs}</w:p>");
    let bare = "<w:r><w:t>x</w:t></w:r><w:hyperlink><w:r><w:tab/><w:t>x</w:t></w:r></w:hyperlink>";
    let body = [
        under("Plain", &first.concat()),
        under("Veil", &[bare.to_owned(), run("<w:b/>", "x"), styled("Unknown", "x")].concat()),
        under("Under", &[bare.to_owned(), run(shown, "e"), styled("Open", "f")].concat()),
    ];
    let bytes = Docx::new(&body.concat()).linked("styles", "styles.xml", &styles(&known.concat())).zipped()?;
    let texts: Vec<String> = convert("plan.docx", bytes)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(texts, ["abcd", "ef"]);
    Ok(())
}

#[test]
fn a_shape_with_an_alternative_inside_a_group_is_read_as_one_beside_it() -> Tested<()> {
    let line = |text: &str| format!("<p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>");
    let alternative = format!(
        "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\">\
         <mc:Choice Requires=\"p14\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
        line("Newer"),
        line("Older")
    );
    let body = format!("<p:grpSp>{}{alternative}</p:grpSp>", line("Beside"));
    let blocks = convert("talk.pptx", deck(&[shown(&body)])?)?;
    let texts: Vec<String> = blocks.into_iter().map(|piece| piece.text).collect();
    assert_eq!(texts, ["Beside", "Newer"]);
    Ok(())
}

pub(crate) fn named(family: &str, name: &str, parent: &str, properties: &str) -> String {
    let parent = if parent.is_empty() { String::new() } else { format!(" style:parent-style-name=\"{parent}\"") };
    let properties = if properties.is_empty() { String::new() } else { format!("<style:{properties}/>") };
    format!("<style:style style:name=\"{name}\" style:family=\"{family}\"{parent}>{properties}</style:style>")
}

#[test]
fn text_hidden_by_a_named_style_of_an_open_document_is_left_out() -> Tested<()> {
    let common = [
        named("text", "Below", "Secret", ""),
        named("text", "Secret", "", HIDDEN),
        named("text", "Open", "Secret", "text-properties text:display=\"true\""),
        named("paragraph", "Veil", "", HIDDEN),
        named("paragraph", "Secret", "", "text-properties"),
        named("text", "Loop", "Pool", ""),
        named("text", "Pool", "Loop", ""),
    ];
    let own = [
        named("text", "T1", "Below", ""),
        named("text", "T2", "Below", "text-properties text:display=\"true\""),
        named("text", "T3", "Open", ""),
        veil("text", "T4", HIDDEN),
        named("paragraph", "P1", "Veil", "text-properties"),
    ];
    let span = |style: &str, text: &str| format!("<text:span text:style-name=\"{style}\">{text}</text:span>");
    let spans = [("Below", "x"), ("Secret", "x"), ("Open", "a"), ("T1", "x"), ("T2", "b"), ("T3", "c"), ("T4", "x")];
    let spans: String = spans.iter().map(|(style, text)| span(style, text)).collect();
    let hidden = |style: &str| format!("<text:p text:style-name=\"{style}\">x</text:p>");
    let text = [words(&format!("{spans}{}", span("Loop", "d"))), hidden("Veil"), hidden("P1"), words("e")].concat();
    let body = content(&own.concat(), &format!("<office:text>{text}</office:text>"));
    let sheet = styled("", "").replace(
        "<office:automatic-styles>",
        &format!("<office:styles>{}</office:styles><office:automatic-styles>", common.concat()),
    );
    let expected = [prose("abcd"), prose("e")];
    let bytes = Files::new().with("content.xml", &body).with("styles.xml", &sheet).zipped()?;
    assert_eq!(convert("notes.odt", bytes)?, expected);
    let flat = body.replace("document-content", "document").replace(
        "<office:automatic-styles>",
        &format!("<office:styles>{}</office:styles><office:automatic-styles>", common.concat()),
    );
    assert_eq!(convert("notes.fodt", flat.into_bytes())?, expected);
    let broken = Files::new().with("content.xml", &body).with("styles.xml", "<torn").zipped()?;
    let read = convert("notes.odt", broken)?;
    assert!(read.iter().any(|piece| piece.text.contains('x')), "{read:?}");
    Ok(())
}

fn many_styles(before: usize) -> Tested<Vec<Piece>> {
    let style = |number: usize| format!("<style:style style:name=\"N{number}\" style:family=\"text\"/>");
    let named = [(0..before).map(style).collect::<Vec<_>>().concat(), named("text", "Secret", "", HIDDEN)].concat();
    let body = content(
        "",
        &format!("<office:text>{}</office:text>", words("a<text:span text:style-name=\"Secret\">x</text:span>")),
    );
    let own = "<office:automatic-styles>";
    let flat = body.replace("document-content", "document");
    convert("notes.fodt", flat.replace(own, &format!("<office:styles>{named}</office:styles>{own}")).into_bytes())
}

#[test]
fn the_named_styles_of_an_open_document_are_read_up_to_their_bound() -> Tested<()> {
    assert_eq!(many_styles((1 << 16) - 1)?, [prose("a")]);
    assert_eq!(many_styles(1 << 16)?, [prose("ax")]);
    Ok(())
}

#[test]
fn a_row_of_word_is_refused_at_more_columns_than_the_converter_reads() -> Tested<()> {
    let cells = |count: usize| {
        let rows = format!("<w:tr><w:tc>{}</w:tc></w:tr><w:tr>{}</w:tr>", paragraph("b"), "<w:tc/>".repeat(count));
        format!("<w:tbl>{rows}</w:tbl>{}", paragraph("a"))
    };
    assert_eq!(said(&cells(16_384))?.last().map(String::as_str), Some("a"));
    let wide = "a table holds more columns than the converter reads".to_owned();
    assert_eq!(said(&cells(16_385)).err().map(|fault| fault.to_string()), Some(wide));
    Ok(())
}

#[test]
fn a_table_of_a_deck_keeps_a_hidden_style_out_too() -> Tested<()> {
    let own = named("text", "T1", "", HIDDEN);
    let box_of =
        |text: &str| format!("<draw:page><draw:frame><draw:text-box>{text}</draw:text-box></draw:frame></draw:page>");
    let text = words("Seen<text:span text:style-name=\"T1\">x</text:span>");
    let blocks = convert("talk.odp", body_of("presentation", &own, &box_of(&text))?)?;
    assert_eq!(blocks.into_iter().map(|piece| piece.text).collect::<Vec<_>>(), ["Seen"]);
    Ok(())
}

fn rows(count: usize) -> Tested<Vec<Piece>> {
    read(&format!("<w:tbl>{}</w:tbl>", "<w:tr/>".repeat(count)))
}

#[test]
fn a_table_of_as_many_parts_as_are_kept_is_read() -> Tested<()> {
    assert_eq!(rows(MOST_PARTS)?, Vec::new());
    Ok(())
}

#[test]
fn a_table_of_one_part_more_is_refused_before_the_memory_is_used_up() {
    assert_eq!(rows(MOST_PARTS + 1).err().map(|fault| fault.to_string()), Some(TOO_MUCH.to_owned()));
}

#[test]
fn the_parts_of_one_table_do_not_count_for_the_next() -> Tested<()> {
    let table = format!("<w:tbl>{}</w:tbl>", "<w:tr/>".repeat(MOST_PARTS / 2 + 1));
    assert_eq!(read(&format!("{table}{table}{}", paragraph("a")))?, [placed(1, Kind::Paragraph, "a")]);
    Ok(())
}

#[test]
fn the_parts_of_all_notes_count_together() -> Tested<()> {
    let note = |id: usize| format!("<w:footnote w:id=\"{id}\">{}</w:footnote>", "<w:p/>".repeat(MOST_PARTS / 2 + 1));
    let body = notes("footnote", &[note(1), note(2)].concat());
    let bytes = Docx::new(&paragraph("a")).linked("footnotes", "footnotes.xml", &body).zipped()?;
    assert_eq!(convert("plan.docx", bytes).err().map(|fault| fault.to_string()), Some(TOO_MUCH.to_owned()));
    Ok(())
}

fn refusal(body: &str) -> Option<String> {
    read(body).err().map(|fault| fault.to_string())
}

#[test]
fn the_empty_cells_of_a_row_count_among_its_parts() {
    let row = format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", "<w:tc/>".repeat(MOST_PARTS));
    assert_eq!(refusal(&row).as_deref(), Some(TOO_MUCH));
}

#[test]
fn the_paragraphs_of_a_cell_count_only_until_the_cell_is_read() -> Tested<()> {
    let cell = format!("<w:tc>{}</w:tc>", "<w:p/>".repeat(1 << 16));
    assert_eq!(read(&format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", cell.repeat(9)))?, Vec::new());
    Ok(())
}

#[test]
fn the_pictures_of_one_paragraph_count_too() {
    let drawing = "xmlns:d=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"";
    let pictures = format!("<w:p><w:r {drawing}>{}</w:r></w:p>", "<d:docPr title=\"a\"/>".repeat(MOST_PARTS + 1));
    assert_eq!(refusal(&pictures).as_deref(), Some(TOO_MUCH));
}

#[test]
fn the_page_breaks_of_one_paragraph_count_too() {
    let pages = format!("<w:p><w:r>{}</w:r></w:p>", "<w:br w:type=\"page\"/>".repeat(MOST_PARTS + 1));
    assert_eq!(refusal(&pages).as_deref(), Some(TOO_MUCH));
}

#[test]
fn a_row_of_a_slide_is_refused_at_its_first_cell_too_many() -> Tested<()> {
    let read = |cells: usize| {
        let cells = "<a:tc/>".repeat(cells);
        let slide =
            format!("<p:graphicFrame><a:graphic><a:tbl><a:tr>{cells}</a:tr></a:tbl></a:graphic></p:graphicFrame>");
        convert("talk.pptx", deck(&[shown(&slide)])?)
    };
    assert_eq!(read(16_384)?.len(), 1);
    let wide = "a table holds more columns than the converter reads".to_owned();
    assert_eq!(read(16_385).err().map(|fault| fault.to_string()), Some(wide));
    Ok(())
}

fn own_styles(before: usize) -> Tested<Vec<Piece>> {
    let hidden = |name: &str| named("text", name, "", HIDDEN);
    let styles: String = (0..before).map(|number| hidden(&format!("N{number}"))).chain([hidden("Secret")]).collect();
    let body = words("a<text:span text:style-name=\"Secret\">x</text:span>");
    convert("notes.odt", body_of("text", &styles, &body)?)
}

#[test]
fn the_own_styles_of_an_open_document_are_read_up_to_their_bound() -> Tested<()> {
    assert_eq!([own_styles((1 << 16) - 1)?, own_styles(1 << 16)?], [[prose("a")], [prose("ax")]]);
    Ok(())
}
