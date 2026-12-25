use crate::excel::{book_with, shared_xml, shown as sheet};
use crate::html_text::page;
use crate::office::{Docx, Files, Tested, convert, deck, joined, shown, styles, word};
use crate::office_lost::named;
use crate::open_kit::{content, text_document, words};
use crate::rtf_text::rich;

struct Run {
    text: &'static str,
    raised: bool,
}

const fn plain(text: &'static str) -> Run {
    Run { text, raised: false }
}

const fn high(text: &'static str) -> Run {
    Run { text, raised: true }
}

const RUNS: [Run; 9] = [
    plain("10"),
    high("-"),
    high("9"),
    plain(" mol/m"),
    high("2"),
    plain(" for 5,000"),
    high("1, 2"),
    plain(" on the 3"),
    high("rd"),
];
const SHOWN: &str = "10⁻⁹ mol/m2 for 5,000¹, ² on the 3rd";

fn runs(write: impl Fn(&Run) -> String) -> String {
    joined(&RUNS, write)
}

#[test]
fn raised_figures_stand_apart_from_the_number_before_them_in_every_format() -> Tested<()> {
    let told = |name: &str, bytes: Vec<u8>| -> Tested<Vec<String>> {
        Ok(convert(name, bytes)?.into_iter().map(|piece| piece.text).collect())
    };
    let of_word = runs(|Run { text, raised }| {
        let look = if *raised { "<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>" } else { "" };
        format!("<w:r>{look}<w:t xml:space=\"preserve\">{text}</w:t></w:r>")
    });
    assert_eq!(told("plan.docx", word(&format!("<w:p>{of_word}</w:p>"))?)?, [SHOWN]);
    let of_slide = runs(|Run { text, raised }| {
        let look = if *raised { "baseline=\"30000\"" } else { "baseline=\"-25000\"" };
        format!("<a:r><a:rPr lang=\"en-US\" {look}/><a:t>{text}</a:t></a:r>")
    });
    let slide = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"B\"/></p:nvSpPr><p:txBody><a:p>{of_slide}</a:p></p:txBody></p:sp>"
    );
    assert_eq!(told("talk.pptx", deck(&[shown(&slide)])?)?, [SHOWN]);
    let of_sheet = runs(|Run { text, raised }| {
        let look =
            if *raised { "<rPr><vertAlign val=\"superscript\"/><sz val=\"9\"/></rPr>" } else { "<rPr><b/></rPr>" };
        format!("<r>{look}<t xml:space=\"preserve\">{text}</t></r>")
    });
    let cell = "<sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c></row></sheetData>";
    let strings = shared_xml(&format!("<si>{of_sheet}</si>"));
    let ledger = book_with(&[sheet("Units", cell)], Some(&strings), None)?;
    assert_eq!(told("units.xlsx", ledger)?, [format!("| {SHOWN} |\n| --- |")]);
    let of_text = runs(|Run { text, raised }| {
        let style = if *raised { "T1" } else { "T2" };
        format!("<text:span text:style-name=\"{style}\">{text}</text:span>")
    });
    let styles = "<style:style style:name=\"T1\" style:family=\"text\"><style:text-properties style:text-position=\"super 58%\"/></style:style>\
                  <style:style style:name=\"T2\" style:family=\"text\"><style:text-properties style:text-position=\"sub 58%\"/></style:style>";
    let open = text_document(styles, &words(&of_text))?;
    assert_eq!(open.into_iter().map(|piece| piece.text).collect::<Vec<String>>(), [SHOWN]);
    let of_rich = runs(|Run { text, raised }| if *raised { format!(r"{{\super {text}}}") } else { (*text).to_owned() });
    assert_eq!(
        rich(&format!(r" {of_rich}\par"))?.into_iter().map(|piece| piece.text).collect::<Vec<String>>(),
        [SHOWN]
    );
    let of_page = runs(|Run { text, raised }| if *raised { format!("<sup>{text}</sup>") } else { (*text).to_owned() });
    assert_eq!(
        page(&format!("<p>{of_page}</p>"))?.into_iter().map(|piece| piece.text).collect::<Vec<String>>(),
        [SHOWN]
    );
    Ok(())
}

#[test]
fn what_is_raised_is_written_as_it_reads() -> Tested<()> {
    let cases = [
        ("Na<sup>+</sup> and Cl<sup>&minus;</sup>", "Na⁺ and Cl⁻"),
        ("x<sup>n-1</sup>, 2<sup>(n+1)</sup>, a<sup>i</sup>", "xⁿ⁻¹, 2⁽ⁿ⁺¹⁾, aⁱ"),
        ("tide<sup><a href=\"#n1\">1</a>,<a href=\"#n2\">12</a></sup>.", "tide¹,¹²."),
        ("tide<sup>3–5</sup>", "tide³–⁵"),
        ("5,000<sup>1a</sup>", "5,000¹a"),
        ("tide<sup>[12]</sup>", "tide[12]"),
        ("M<sup>me</sup> Berl<sup>in</sup> the 1<sup>st</sup>", "Mme Berlin the 1st"),
        ("<sup>1</sup> See the tide, <sup>2</sup> then the quay", "1 See the tide, 2 then the quay"),
        ("tide<sup> 1</sup> and tide <sup>2</sup>", "tide 1 and tide 2"),
        ("CO<sub>2</sub>", "CO2"),
        ("tide<sup>*</sup>", "tide*"),
        ("tide<sup></sup>9", "tide9"),
        ("2<sup>n + 1</sup>, 2<sup>i,n</sup>", "2ⁿ ⁺ ¹, 2ⁱ,ⁿ"),
        ("120 m<sup>2</sup>, 9 km<sup>2</sup>, 3 sec<sup>2</sup>", "120 m2, 9 km2, 3 sec2"),
        ("tide<sup>2</sup><sup>3</sup>", "tide²³"),
        ("3x10<sup>8</sup>, FY2024<sup>1</sup>, A4<sup>2</sup>", "3x10⁸, FY2024¹, A4²"),
        ("9 cm<sup>4</sup> 9 cm<sup>3</sup>. 9 m<sup>2 </sup>of", "9 cm4 9 cm3. 9 m2 of"),
        ("of<sup>1</sup> of<sup>5</sup> of<sup>12</sup> of<sup>23</sup> of<sup>2a</sup>", "of¹ of⁵ of¹² of²³ of²a"),
        ("quay<sup>2</sup> pier<sup>3</sup> dock\u{e9}<sup>4</sup>", "quay² pier³ dock\u{e9}⁴"),
        ("9 m<sup>-2</sup>, E=mc<sup>2</sup>, CO<sup>2</sup>", "9 m⁻², E=mc2, CO2"),
        ("2<sup>n</sup><sup>+1</sup>, 2<sup>n</sup><sup>2</sup>", "2ⁿ⁺¹, 2ⁿ²"),
        ("tide.<sup>1</sup> (a)<sup>2</sup> 5,000.<sup>3</sup>", "tide.¹ (a)² 5,000.³"),
        ("tide<sup>1</sup>9", "tide¹9"),
        ("1<sup>0123456789</sup>", "1⁰¹²³⁴⁵⁶⁷⁸⁹"),
        ("10<sup hidden>2</sup>", "10"),
    ];
    for (html, expected) in cases {
        let told: Vec<String> = page(&format!("<p>{html}</p>"))?.into_iter().map(|piece| piece.text).collect();
        assert_eq!(told, [expected], "{html}");
    }
    Ok(())
}

#[test]
fn a_raising_that_is_left_open_ends_with_its_paragraph_or_run() -> Tested<()> {
    let read: Vec<String> =
        page("<p>10<sup>2</p><p>tide</p><p>x<b>9</b></p>")?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(read, ["10²", "tide", "x9"]);
    let told = |body: &str| -> Tested<Vec<String>> { Ok(rich(body)?.into_iter().map(|piece| piece.text).collect()) };
    assert_eq!(told(r" 10\super 2\nosupersub 5 7\super 3\plain 4\par")?, ["10²5 7³4"]);
    assert_eq!(told(r" 10\super 2\super0 5\par tide{\footnote 7{\super 2}}\par")?, ["10²5", "tide", "7²"]);
    assert_eq!(told(r"tide{\super\chftn{\footnote 7 boats,{\b 12} men}}\par")?, ["tide", "7 boats,12 men"]);
    let linked = r"10{\super{\field{\*\fldinst HYPERLINK tides}{\fldrslt 2}}}5\par";
    assert_eq!(told(&format!(" {linked}"))?, ["10²5"]);
    let runs = "<w:p><w:r><w:t>m</w:t></w:r><w:r><w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr><w:t>2</w:t></w:r>\
                <w:r><w:t>5</w:t></w:r><w:r><w:rPr><w:vertAlign w:val=\"baseline\"/></w:rPr><w:t>6</w:t></w:r></w:p>";
    let runs = runs.replacen("<w:t>m</w:t>", "<w:t>10</w:t>", 1);
    assert_eq!(convert("plan.docx", word(&runs)?)?.first().map(|piece| piece.text.clone()), Some("10²56".to_owned()));
    Ok(())
}

#[test]
fn a_long_row_of_raised_figures_is_read_in_a_time_that_grows_with_it() -> Tested<()> {
    let row = "<sup>1</sup>".repeat(50_000);
    let told = page(&format!("<p>7{row}</p>"))?;
    let shown: usize = told.iter().map(|piece| piece.text.matches('¹').count()).sum();
    assert_eq!(shown, 50_000);
    Ok(())
}

fn first_of(name: &str, bytes: Vec<u8>) -> Tested<String> {
    Ok(convert(name, bytes)?.into_iter().next().ok_or("a block")?.text)
}

#[test]
fn what_is_level_or_lowered_stays_a_plain_figure() -> Tested<()> {
    let run =
        |look: &str, text: &str| format!("<w:r><w:rPr>{look}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>");
    let aligned = |to: &str, text: &str| run(&format!("<w:vertAlign w:val=\"{to}\"/>"), text);
    let of_word = [run("<w:b/>", "10"), aligned("subscript", "5"), run("", " see "), aligned("superscript", "2")];
    assert_eq!(first_of("plan.docx", word(&format!("<w:p>{}</w:p>", of_word.concat()))?)?, "105 see 2");
    let spoken = |look: &str, text: &str| format!("<a:r><a:rPr {look}/><a:extLst/><a:t>{text}</a:t></a:r>");
    let lowered = [
        spoken("", "10"),
        spoken("baseline=\"-25000\"", "5"),
        spoken("baseline=\"0\"", "7"),
        spoken("baseline=\"9000\"", "8"),
    ];
    let box_of = format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"B\"/></p:nvSpPr><p:txBody><a:p>{}</a:p></p:txBody></p:sp>",
        lowered.concat()
    );
    assert_eq!(first_of("talk.pptx", deck(&[shown(&box_of)])?)?, "1057⁸");
    Ok(())
}

#[test]
fn an_open_document_raises_what_its_nearest_style_raises() -> Tested<()> {
    let style = |name: &str, parent: &str, position: &str| {
        let told = if position.is_empty() { String::new() } else { format!(" style:text-position=\"{position}\"") };
        named("text", name, parent, &format!("text-properties style:font-name=\"Lora\"{told}"))
    };
    let common = [style("Higher", "Up", ""), style("Up", "", "super 58%"), style("Sunk", "Up", "-33% 58%")].concat();
    let own =
        [style("T1", "Higher", ""), style("T2", "T1", "0% 100%"), style("T3", "", "33% 58%"), style("T4", "Sunk", "")];
    let span = |name: &str, inner: &str| format!("<text:span text:style-name=\"{name}\">{inner}</text:span>");
    let body = [
        format!("10{}5", span("T1", "2")),
        format!("10{}5", span("T2", "2")),
        format!("10{}5", span("T3", &format!("2{}4", span("T9", "3")))),
        format!("10{}5", span("T4", "2")),
        format!("10{}5", span("Higher", "2")),
    ];
    let body = format!("<office:text>{}</office:text>", joined(&body, |line| words(line)));
    let styles = content("", "").replace("document-content", "document-styles").replace(
        "<office:automatic-styles>",
        &format!("<office:styles>{common}</office:styles><office:automatic-styles>"),
    );
    let bytes =
        Files::new().with("content.xml", &content(&own.concat(), &body)).with("styles.xml", &styles).zipped()?;
    let read: Vec<String> = convert("notes.odt", bytes)?.into_iter().map(|piece| piece.text).collect();
    assert_eq!(read, ["10²5", "1025", "10²³⁴5", "1025", "10²5"]);
    Ok(())
}

#[test]
fn a_figure_that_a_named_word_style_raises_stands_apart_too() -> Tested<()> {
    let look = |id: &str, rest: &str| {
        format!("<w:style w:type=\"character\" w:styleId=\"{id}\"><w:name w:val=\"{id}\"/>{rest}</w:style>")
    };
    let high = "<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr>";
    let table = styles(&[look("Mark", high), look("Small", "<w:basedOn w:val=\"Mark\"/>")].concat());
    let told = |own: &str| {
        let body = format!(
            "<w:p><w:r><w:t>5,000</w:t></w:r><w:r><w:rPr>{own}</w:rPr><w:t>1</w:t></w:r><w:r><w:t>2</w:t></w:r></w:p>"
        );
        let read = convert("plan.docx", Docx::new(&body).linked("styles", "styles.xml", &table).zipped()?)?;
        Tested::Ok(read.into_iter().map(|piece| piece.text).collect::<Vec<String>>())
    };
    let lowered = "<w:rStyle w:val=\"Mark\"/><w:vertAlign w:val=\"baseline\"/>";
    let forms = ["<w:rStyle w:val=\"Mark\"/>", "<w:rStyle w:val=\"Small\"/>", lowered, "<w:rStyle w:val=\"None\"/>"];
    let expected = ["5,000¹2", "5,000¹2", "5,00012", "5,00012"];
    for (own, shown) in forms.into_iter().zip(expected) {
        assert_eq!(told(own)?, [shown], "{own}");
    }
    Ok(())
}
