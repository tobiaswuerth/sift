use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::office::{Docx, Tested, convert, joined, paragraph, placed, style, styles, word};

struct Level<'a> {
    form: &'a str,
    text: &'a str,
    rest: &'a str,
}

const fn level<'a>(form: &'a str, text: &'a str) -> Level<'a> {
    Level { form, text, rest: "" }
}

fn levels(levels: &[Level<'_>]) -> String {
    joined((0..).zip(levels), |(number, Level { form, text, rest })| {
        let start = if rest.contains("<w:start ") { "" } else { "<w:start w:val=\"1\"/>" };
        format!(
            "<w:lvl w:ilvl=\"{number}\">{start}<w:numFmt w:val=\"{form}\"/>{rest}<w:lvlText w:val=\"{text}\"/></w:lvl>"
        )
    })
}

pub(crate) fn scheme(id: u32, inner: &str) -> String {
    format!("<w:abstractNum w:abstractNumId=\"{id}\">{inner}</w:abstractNum>")
}

pub(crate) fn list(id: u32, scheme: u32, changes: &str) -> String {
    format!("<w:num w:numId=\"{id}\"><w:abstractNumId w:val=\"{scheme}\"/>{changes}</w:num>")
}

fn numbering(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><w:numbering xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
         {body}</w:numbering>"
    )
}

pub(crate) fn entry(list: u32, level: u32, text: &str) -> String {
    format!(
        "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr></w:pPr>\
         <w:r><w:t>{text}</w:t></w:r></w:p>"
    )
}

fn entries(places: &[(u32, u32)]) -> String {
    joined(places, |(list, level)| entry(*list, *level, "x"))
}

pub(crate) fn read(body: &str, numbers: &str) -> Tested<Vec<Piece>> {
    convert("plan.docx", Docx::new(body).linked("numbering", "numbering.xml", &numbering(numbers)).zipped()?)
}

fn labels(places: &[(u32, u32)], numbers: &str) -> Tested<Vec<String>> {
    let told = read(&entries(places), numbers)?;
    Ok(told.iter().map(|piece| piece.text.strip_suffix('x').unwrap_or(&piece.text).trim_end().to_owned()).collect())
}

pub(crate) fn outline() -> String {
    levels(&[level("decimal", "%1"), level("decimal", "%1.%2"), level("lowerLetter", "%3)")])
}

#[test]
fn numbered_headings_and_clauses_carry_the_numbers_that_word_shows() -> Tested<()> {
    let numbered =
        |level: u32| format!("<w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>");
    let sheet = styles(&[style("H1", "heading 1", &numbered(0)), style("H2", "heading 2", &numbered(1))].concat());
    let said = |name: &str, text: &str| crate::office::styled_paragraph(name, text);
    let body = [
        said("H1", "Scope"),
        said("H2", "Terms"),
        paragraph("By berth we mean a place at the quay."),
        said("H2", "Dues"),
        entry(1, 2, "in summer"),
        entry(1, 2, "in winter"),
        said("H1", "Termination"),
        said("H2", "Notice"),
        entry(1, 2, "in writing"),
    ];
    let bytes = Docx::new(&body.concat())
        .linked("styles", "styles.xml", &sheet)
        .linked("numbering", "numbering.xml", &numbering(&[scheme(4, &outline()), list(1, 4, "")].concat()))
        .zipped()?;
    let expected = [
        (Kind::Heading(1), "1 Scope"),
        (Kind::Heading(2), "1.1 Terms"),
        (Kind::Paragraph, "By berth we mean a place at the quay."),
        (Kind::Heading(2), "1.2 Dues"),
        (Kind::Item, "a) in summer"),
        (Kind::Item, "b) in winter"),
        (Kind::Heading(1), "2 Termination"),
        (Kind::Heading(2), "2.1 Notice"),
        (Kind::Item, "a) in writing"),
    ];
    assert_eq!(convert("plan.docx", bytes)?, expected.map(|(kind, text)| placed(1, kind, text)));
    Ok(())
}

#[test]
fn each_form_of_a_number_is_written_as_word_writes_it() -> Tested<()> {
    let cases = [
        ("decimal", "%1.", "27."),
        ("decimalZero", "%1", "27"),
        ("lowerLetter", "(%1)", "(aa)"),
        ("upperLetter", "%1", "AA"),
        ("lowerRoman", "%1.", "xxvii."),
        ("upperRoman", "Part %1", "Part XXVII"),
        ("ordinal", "%1", "27"),
        ("none", "§", "§"),
        ("none", "%1", ""),
        ("bullet", "%1", ""),
        ("bullet", "o", ""),
        ("decimal", "%1 of 100%", "27 of 100%"),
        ("decimal", "", ""),
    ];
    for (form, text, shown) in cases {
        let begun = Level { form, text, rest: "<w:start w:val=\"27\"/>" };
        let told = labels(&[(1, 0)], &[scheme(1, &levels(&[begun])), list(1, 1, "")].concat())?;
        assert_eq!(told, [shown], "{form} {text}");
    }
    let padded = [scheme(1, &levels(&[level("decimalZero", "%1")])), list(1, 1, "")].concat();
    assert_eq!(labels(&[(1, 0), (1, 0)], &padded)?, ["01", "02"]);
    Ok(())
}

#[test]
fn a_level_begins_anew_behind_each_higher_one_unless_it_says_otherwise() -> Tested<()> {
    let places = [(1, 0), (1, 1), (1, 2), (1, 2), (1, 1), (1, 2), (1, 0), (1, 1), (1, 2)];
    let of = |rest: &str| {
        let third = Level { form: "decimal", text: "%3", rest };
        [scheme(1, &levels(&[level("decimal", "%1"), level("decimal", "%1.%2"), third])), list(1, 1, "")].concat()
    };
    let shown = |thirds: [&'static str; 4]| {
        let [first, second, third, fourth] = thirds;
        ["1", "1.1", first, second, "1.2", third, "2", "2.1", fourth]
    };
    assert_eq!(labels(&places, &of(""))?, shown(["1", "2", "1", "1"]));
    assert_eq!(labels(&places, &of("<w:lvlRestart w:val=\"0\"/>"))?, shown(["1", "2", "3", "4"]));
    assert_eq!(labels(&places, &of("<w:lvlRestart w:val=\"1\"/>"))?, shown(["1", "2", "3", "1"]));
    assert_eq!(labels(&places, &of("<w:lvlRestart w:val=\"2\"/>"))?, shown(["1", "2", "1", "1"]));
    Ok(())
}

#[test]
fn a_higher_level_that_was_not_used_shows_its_first_number_and_has_used_it() -> Tested<()> {
    let plain = [scheme(1, &outline()), list(1, 1, "")].concat();
    assert_eq!(labels(&[(1, 1), (1, 1), (1, 0), (1, 1)], &plain)?, ["1.1", "1.2", "2", "2.1"]);
    let unstated = scheme(1, "<w:lvl w:ilvl=\"0\"><w:lvlText w:val=\"%1.\"/></w:lvl>");
    assert_eq!(labels(&[(1, 0), (1, 0)], &[unstated, list(1, 1, "")].concat())?, ["0.", "1."]);
    Ok(())
}

#[test]
fn lists_of_one_scheme_count_on_and_one_that_is_told_to_begin_anew_does_so_once() -> Tested<()> {
    let anew = "<w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"5\"/></w:lvlOverride>";
    let numbers = [scheme(1, &outline()), list(1, 1, ""), list(2, 1, ""), list(3, 1, anew), list(4, 9, "")].concat();
    let places = [(1, 0), (2, 0), (3, 0), (3, 0), (1, 0), (3, 1), (4, 0), (7, 0)];
    assert_eq!(labels(&places, &numbers)?, ["1", "2", "5", "6", "7", "7.1", "", ""]);
    Ok(())
}

#[test]
fn a_list_may_change_a_level_and_a_scheme_may_follow_the_one_of_a_list_style() -> Tested<()> {
    let own = "<w:lvlOverride w:ilvl=\"1\"><w:lvl w:ilvl=\"1\"><w:start w:val=\"3\"/><w:numFmt w:val=\"upperLetter\"/>\
               <w:lvlText w:val=\"%1-%2\"/></w:lvl></w:lvlOverride>";
    let changed = [scheme(1, &outline()), list(1, 1, own)].concat();
    assert_eq!(labels(&[(1, 0), (1, 1), (1, 1)], &changed)?, ["1", "1-C", "1-D"]);
    let linked = [
        scheme(1, "<w:numStyleLink w:val=\"Clauses\"/>"),
        scheme(2, &format!("<w:styleLink w:val=\"Clauses\"/>{}", outline())),
        list(1, 1, ""),
        list(2, 2, ""),
    ];
    assert_eq!(labels(&[(1, 0), (1, 1), (2, 0)], &linked.concat())?, ["1", "1.1", "1"]);
    let around = scheme(1, "<w:numStyleLink w:val=\"Clauses\"/><w:styleLink w:val=\"Clauses\"/>");
    assert_eq!(labels(&[(1, 0)], &[around, list(1, 1, "")].concat())?, [""]);
    Ok(())
}

#[test]
fn a_changed_start_holds_whenever_its_level_begins_anew() -> Tested<()> {
    let from = "<w:lvlOverride w:ilvl=\"1\"><w:startOverride w:val=\"4\"/></w:lvlOverride>";
    let numbers = [scheme(1, &outline()), list(1, 1, from)].concat();
    let places = [(1, 0), (1, 1), (1, 1), (1, 0), (1, 1)];
    assert_eq!(labels(&places, &numbers)?, ["1", "1.4", "1.5", "2", "2.4"]);
    assert_eq!(labels(&[(1, 2), (1, 1)], &numbers)?, ["a)", "1.4"]);
    Ok(())
}

#[test]
fn a_list_that_a_paragraph_names_itself_begins_at_the_first_level_whatever_its_style_says() -> Tested<()> {
    let numbered = "<w:pPr><w:numPr><w:ilvl w:val=\"1\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>";
    let own = |properties: &str| {
        format!(
            "<w:p><w:pPr><w:pStyle w:val=\"S\"/><w:numPr>{properties}</w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"
        )
    };
    let body = [own("<w:numId w:val=\"1\"/>"), own("<w:ilvl w:val=\"2\"/>"), own("")].concat();
    let bytes = Docx::new(&body)
        .linked("styles", "styles.xml", &styles(&style("S", "Clause", numbered)))
        .linked("numbering", "numbering.xml", &numbering(&[scheme(1, &outline()), list(1, 1, "")].concat()))
        .zipped()?;
    let said: Vec<_> = convert("plan.docx", bytes)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(said, ["1 x", "a) x", "1.2 x"]);
    Ok(())
}

#[test]
fn a_level_of_legal_numbers_writes_every_part_in_figures() -> Tested<()> {
    let legal = Level { form: "decimalZero", text: "%1.%2", rest: "<w:isLgl/>" };
    let off = Level { form: "decimal", text: "%1.%2.%3", rest: "<w:isLgl w:val=\"0\"/>" };
    let numbers = [scheme(1, &levels(&[level("upperRoman", "Article %1"), legal, off])), list(1, 1, "")].concat();
    assert_eq!(labels(&[(1, 0), (1, 0), (1, 1), (1, 2)], &numbers)?, ["Article I", "Article II", "2.1", "II.01.1"]);
    Ok(())
}

#[test]
fn an_empty_numbered_paragraph_counts_and_a_hidden_one_does_not() -> Tested<()> {
    let sheet = styles(&style("Unseen", "Unseen", "<w:rPr><w:vanish/></w:rPr>"));
    let hidden = "<w:p><w:pPr><w:pStyle w:val=\"Unseen\"/><w:numPr><w:numId w:val=\"1\"/></w:numPr></w:pPr>\
                  <w:r><w:t>secret</w:t></w:r></w:p>";
    let body = [entry(1, 0, "one"), entry(1, 0, " "), hidden.to_owned(), entry(1, 0, "three")].concat();
    let bytes = Docx::new(&body)
        .linked("styles", "styles.xml", &sheet)
        .linked("numbering", "numbering.xml", &numbering(&[scheme(1, &outline()), list(1, 1, "")].concat()))
        .zipped()?;
    assert_eq!(convert("plan.docx", bytes)?, ["1 one", "3 three"].map(|text| placed(1, Kind::Item, text)));
    Ok(())
}

#[test]
fn numbers_stand_in_cells_and_before_a_page_break_and_a_text_box_counts_for_itself() -> Tested<()> {
    let numbers = [scheme(1, &outline()), list(1, 1, "")].concat();
    let cells =
        format!("<w:tbl><w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>", entry(1, 0, "a"), entry(1, 0, "b"));
    let boxed = format!(
        "<w:p><w:r><w:t>Box</w:t></w:r><w:r><w:pict><w:txbxContent>{}</w:txbxContent></w:pict></w:r></w:p>",
        entry(1, 0, "inside")
    );
    let broken = entry(1, 0, "<w:lastRenderedPageBreak/>").replace(
        "<w:t><w:lastRenderedPageBreak/></w:t>",
        "<w:tab/><w:t>first</w:t><w:lastRenderedPageBreak/><w:t>second</w:t>",
    );
    let read = read(&[cells, boxed, broken].concat(), &numbers)?;
    let expected = [
        placed(1, Kind::Table, "| 1 a | 2 b |\n| --- | --- |"),
        placed(1, Kind::Paragraph, "Box"),
        placed(1, Kind::Item, "1 inside"),
        placed(1, Kind::Item, "3 first"),
        placed(2, Kind::Item, "second"),
    ];
    assert_eq!(read, expected);
    Ok(())
}

#[test]
fn a_damaged_list_of_numbers_costs_the_numbers_and_says_so() -> Tested<()> {
    let bytes = Docx::new(&entry(1, 0, "Rope")).linked("numbering", "numbering.xml", "<w:numbering>").zipped()?;
    let read = convert("plan.docx", bytes)?;
    let [note, item] = read.as_slice() else { return Err("two blocks".into()) };
    assert_eq!(item, &placed(1, Kind::Item, "Rope"));
    assert!(
        note.text.starts_with("The numbers of the lists and headings of this file could not be read: "),
        "{note:?}"
    );
    assert_eq!(convert("plan.docx", word(&entry(1, 0, "Rope"))?)?, [placed(1, Kind::Item, "Rope")]);
    Ok(())
}

#[test]
fn numbers_of_any_size_and_levels_out_of_reach_are_answered() -> Tested<()> {
    let far = |form: &str| {
        let begun = Level { form, text: "%1.%9.%0", rest: "<w:start w:val=\"4294967295\"/>" };
        [scheme(1, &levels(&[begun])), list(1, 1, "")].concat()
    };
    for form in ["decimal", "lowerLetter", "upperRoman", "decimalZero"] {
        let most = "4294967295.0.%0";
        assert_eq!(labels(&[(1, 0), (1, 0)], &far(form))?, [most, most], "{form}");
    }
    assert_eq!(labels(&[(1, 200)], &[scheme(1, &outline()), list(1, 1, "")].concat())?, [""]);
    Ok(())
}

#[test]
fn of_two_schemes_that_define_one_list_style_the_first_stands() -> Tested<()> {
    let defining = |id: u32, text: &str| {
        scheme(id, &format!("<w:styleLink w:val=\"Zone\"/>{}", levels(&[level("decimal", text)])))
    };
    let numbers = [
        scheme(1, "<w:numStyleLink w:val=\"Zone\"/>"),
        defining(2, "%1)"),
        defining(3, "%1."),
        list(1, 1, ""),
        list(3, 3, ""),
    ];
    assert_eq!(labels(&[(1, 0), (3, 0)], &numbers.concat())?, ["1)", "1."]);
    Ok(())
}

#[test]
fn a_part_as_word_writes_it_is_read_past_what_says_nothing_of_numbers() -> Tested<()> {
    let level = |number: u32, form: &str, text: &str| {
        format!(
            "<w:lvl w:ilvl=\"{number}\" w:tplc=\"04090001\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{form}\"/>\
             <w:pStyle w:val=\"H{number}\"/><w:suff w:val=\"space\"/><w:lvlText w:val=\"{text}\"/>\
             <w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Symbol\"/></w:rPr>\
             </w:lvl>"
        )
    };
    let numbers = [
        "<w:numPicBullet w:numPicBulletId=\"0\"><w:pict/></w:numPicBullet>".to_owned(),
        "<w:abstractNum w:abstractNumId=\"0\"><w:nsid w:val=\"0A1B2C3D\"/><w:multiLevelType w:val=\"multilevel\"/>"
            .to_owned(),
        "<w:tmpl w:val=\"0A1B2C3D\"/>".to_owned(),
        level(0, "decimal", "%1."),
        level(1, "bullet", "\u{f0b7}"),
        "</w:abstractNum><w:num w:numId=\"1\" w:durableId=\"7\"><w:abstractNumId w:val=\"0\"/><w:other/>".to_owned(),
        "<w:lvlOverride w:ilvl=\"0\"><w:other/><w:startOverride w:val=\"3\"/></w:lvlOverride></w:num>".to_owned(),
        "<w:numIdMacAtCleanup w:val=\"1\"/>".to_owned(),
    ];
    assert_eq!(labels(&[(1, 0), (1, 1), (1, 0)], &numbers.concat())?, ["3.", "", "4."]);
    Ok(())
}

#[test]
fn more_lists_than_are_read_cost_the_numbers_and_not_the_text() -> Tested<()> {
    let most = joined(0..1_u32 << 16, |id| format!("<w:num w:numId=\"{id}\"/>"));
    let within = read(&entry(1, 0, "Rope"), &most)?;
    assert_eq!(within, [placed(1, Kind::Item, "Rope")]);
    let beyond = read(&entry(1, 0, "Rope"), &[most, list(1 << 16, 1, "")].concat())?;
    let said: Vec<_> = beyond.iter().map(|piece| piece.text.as_str()).collect();
    let note = "The numbers of the lists and headings of this file could not be read: \
                the file defines more lists than the converter reads";
    assert_eq!(said, [note, "Rope"]);
    Ok(())
}

#[test]
fn a_number_longer_than_128_bytes_is_not_told_and_counts() -> Tested<()> {
    let of = |length: usize| {
        let text = format!("{}%1", "a".repeat(length));
        let begun = Level { form: "decimal", text: &text, rest: "<w:start w:val=\"99\"/>" };
        labels(&[(1, 0), (1, 0)], &[scheme(1, &levels(&[begun])), list(1, 1, "")].concat())
    };
    assert_eq!(of(126)?, [format!("{}99", "a".repeat(126)), String::new()]);
    assert_eq!(of(127)?, ["", ""]);
    let repeated = |times: usize| {
        labels(&[(1, 0)], &[scheme(1, &levels(&[level("decimal", &"%1".repeat(times))])), list(1, 1, "")].concat())
    };
    assert_eq!((repeated(64)?, repeated(65)?), (vec!["1".repeat(64)], vec![String::new()]));
    let begun = Level { form: "lowerLetter", text: "%1", rest: "<w:start w:val=\"780\"/>" };
    let told = labels(&[(1, 0), (1, 0)], &[scheme(1, &levels(&[begun])), list(1, 1, "")].concat())?;
    assert_eq!(told, ["z".repeat(30), "781".to_owned()]);
    Ok(())
}
