use sift_core::markup::markdown;
use sift_core::page::{FOOTER_BEGIN, HEADER_END};
use sift_core::text::Kind;
use sift_infer::lines::page_text::{PageWriting, RegionSaid, every_region, page_text, standing};
use sift_infer::lines::region_texts::RegionText;
use sift_infer::page_regions::PageRegion;
use sift_testkit::seeded::Seeded;

use crate::Tested;

const FULL: [f32; 4] = [0.0, 0.0, 600.0, 800.0];
const LABELS: [&str; 6] = ["text", "inline_formula", "image", "table", "doc_title", "display_formula"];

const fn corners([left, top, right, bottom]: [f32; 4]) -> [f32; 8] {
    [left, top, right, top, right, bottom, left, bottom]
}

const fn placed<'a>(label: &'a str, bounds: [f32; 4], text: &'a str) -> RegionSaid<'a> {
    RegionSaid { label, corners: corners(bounds), text }
}

const fn said<'a>(label: &'a str, text: &'a str) -> RegionSaid<'a> {
    placed(label, FULL, text)
}

fn written(label: &str, text: &str) -> String {
    page_text(&[said(label, text)]).text
}

#[test]
fn headers_stand_first_footers_last_and_the_number_of_the_page_nowhere() {
    let page = [
        said("footer", "Harbour Press"),
        said("number", "14"),
        said("doc_title", "Tides"),
        said("header", "A Primer of Tides"),
        said("text", "The water rises."),
        said("footer_image", ""),
        said("header", "Chapter 2"),
        said("aside_text", "Draft"),
        said("header_image", ""),
        said("vision_footnote", "* At noon."),
    ];
    let body = "# Tides\n\nThe water rises.\n\nDraft\n\n* At noon.";
    let wanted =
        format!("A Primer of Tides\n\nChapter 2\n\n![](){HEADER_END}{body}{FOOTER_BEGIN}Harbour Press\n\n![]()");
    assert_eq!(page_text(&page), PageWriting { text: wanted, pictures: vec![8, 5] });
    assert_eq!(page_text(&[]), PageWriting::default());
}

#[test]
fn a_sign_of_a_header_or_footer_stands_only_where_the_page_has_one() {
    let text = |page: &[RegionSaid<'_>]| page_text(page).text;
    assert_eq!(text(&[said("text", "Tides")]), "Tides");
    assert_eq!(text(&[said("header", "Ports")]), format!("Ports{HEADER_END}"));
    assert_eq!(text(&[said("footer", "Ports")]), format!("{FOOTER_BEGIN}Ports"));
    let odd = format!("Tides{HEADER_END} and{FOOTER_BEGIN} ports");
    assert_eq!(
        text(&[said("text", &odd), said("header", &odd)]),
        format!("Tides and ports{HEADER_END}Tides and ports")
    );
}

#[test]
fn a_title_is_one_line_and_its_number_says_how_deep_it_stands() {
    assert_eq!(written("doc_title", "The har-\nbour at\nNorth-\nSea"), "# The harbour at North-Sea");
    assert_eq!(written("doc_title", " Tides -\nand winds "), "# Tides - and winds");
    assert_eq!(written("doc_title", "har\u{ad}\nbour har\u{2010}\nbours"), "# harbour harbours");
    let levels = [
        ("Methods", 2),
        ("1. Methods", 2),
        ("2.1 Methods", 3),
        ("2.1. Methods", 3),
        ("A.3.1 Proofs", 4),
        ("1.2.3.4.5.6 Deep", 6),
        ("12.05.2022 Meeting", 2),
        ("1996.5 Years", 2),
        ("a.b Letters", 2),
        ("AB.1 Ships", 2),
        ("3.x Versions", 2),
    ];
    for (title, level) in levels {
        assert_eq!(written("paragraph_title", title), format!("{} {title}", "#".repeat(level)));
    }
    assert_eq!([written("paragraph_title", "—"), written("doc_title", "")], ["", ""]);
}

#[test]
fn rows_keep_their_breaks_and_hyphens_and_open_nothing_by_accident() {
    assert_eq!(written("text", " The har-\nbour lies\n  north. "), "The har-\nbour lies\nnorth.");
    let rows = "one\n# two\n#3 three\n```\n~~~ four\n| five\n---\n--\n- six\n#";
    let wanted = "one\n\\# two\n#3 three\n\\```\n\\~~~ four\n\\| five\n\\---\n--\n- six\n\\#";
    assert_eq!(written("text", rows), wanted);
    assert_eq!(
        [written("text", "•\n—"), written("header", "☒"), written("caption of a kind unknown", "x")],
        ["", "", "x"]
    );
}

#[test]
fn a_formula_stands_between_dollars_with_the_number_beside_it() {
    let shown = ["\\[ a =\n b \\]", "$$a = b$$", "\\(a = b\\)", "$a = b$", " a  = b "];
    assert_eq!(shown.map(|formula| written("display_formula", formula)), ["$$a = b$$"; 5]);
    let page = [
        placed("display_formula", [50.0, 100.0, 400.0, 140.0], "\\[a = b\\]"),
        placed("formula_number", [500.0, 110.0, 540.0, 130.0], "(3)"),
        placed("display_formula", [50.0, 90.0, 400.0, 300.0], ""),
        placed("formula_number", [500.0, 210.0, 540.0, 230.0], "(4)"),
        placed("display_formula", [50.0, 195.0, 400.0, 220.0], "c"),
        placed("display_formula", [50.0, 100.0, 400.0, 150.0], "d"),
    ];
    assert_eq!(page_text(&page).text, "$$a = b \\tag*{(3)}$$\n\n$$c \\tag*{(4)}$$\n\n$$d$$");
    let two = [
        placed("display_formula", [50.0, 100.0, 400.0, 200.0], "e"),
        placed("formula_number", [500.0, 110.0, 540.0, 130.0], "(5)"),
        placed("formula_number", [500.0, 160.0, 540.0, 180.0], "(6)"),
        placed("formula_number", [500.0, 170.0, 540.0, 190.0], "·"),
        placed("formula_number", [500.0, 700.0, 540.0, 720.0], "(7)"),
    ];
    assert_eq!(page_text(&two).text, "$$e \\tag*{(5), (6)}$$\n\n(7)");
}

#[test]
fn a_formula_in_a_sentence_is_written_once() {
    let sentence = placed("text", [0.0, 0.0, 400.0, 40.0], "Let \\( n > 1 \\) and \\[ m \\] be");
    let inside = placed("inline_formula", [20.0, 5.0, 60.0, 30.0], "\\(n > 1\\)");
    let alone = placed("inline_formula", [20.0, 100.0, 60.0, 130.0], "\\(k\\)");
    let page = [inside, sentence, alone];
    assert_eq!(page_text(&page).text, "Let $n > 1$ and $$m$$ be\n\n$k$");
    let unread = [placed("text", [0.0, 0.0, 400.0, 40.0], ""), placed("inline_formula", [20.0, 5.0, 60.0, 30.0], "k")];
    assert_eq!(page_text(&unread).text, "$k$");
    assert_eq!([written("inline_formula", ""), written("text", "a \\(b and \\[c")], ["", "a \\(b and \\[c"]);
}

#[test]
fn a_table_of_the_reader_becomes_rows_of_cells() {
    let marks = "<fcel>Port<fcel>Depth | m<nl>\n<fcel>North  <fcel>\\(12\\)<fcel>new<nl><nl><fcel>South<ecel><nl>";
    let wanted = "| Port | Depth \\| m |  |\n| --- | --- | --- |\n| North | $12$ | new |\n| South |  |  |";
    assert_eq!(written("table", marks), wanted);
    assert_eq!(written("table", "<fcel>a < b"), "| a < b |\n| --- |");
    assert_eq!(
        [written("table", " as it came\n"), written("table", "<b>"), written("table", "")],
        ["as it came", "<b>", ""]
    );
}

#[test]
fn a_table_without_marks_is_read_by_its_bars_or_written_as_it_came() {
    assert_eq!(written("table", "Port | Depth\nNorth | 12"), "| Port | Depth |\n| --- | --- |\n| North | 12 |");
    assert_eq!(written("table", "```\nNorth"), "\\```\nNorth");
    assert_eq!([written("table", "|"), written("table", "<ecel><lcel><nl>")], ["", ""]);
}

#[test]
fn merged_cells_make_a_table_of_spans() {
    let marks = "<fcel>Port<fcel>Depth & width<lcel><lcel><nl><ucel><fcel>low<fcel>high<ecel><nl><ucel><fcel>1<xcel><fcel><4><nl>";
    let wanted = "<table>\n<tr><td rowspan=\"3\">Port</td><td colspan=\"3\">Depth &amp; width</td></tr>\n\
                  <tr><td>low</td><td>high</td><td></td></tr>\n<tr><td>1</td><td>&lt;4&gt;</td></tr>\n</table>";
    assert_eq!(written("table", marks), wanted);
    let nothing_beside = "<lcel><ucel><xcel><nl><lcel><fcel>d<nl><xcel><fcel>e";
    assert_eq!(written("table", nothing_beside), "|  |  |  |\n| --- | --- | --- |\n|  | d |  |\n|  | e |  |");
    let astray = "Depths <fcel>a<lcel>b<nl> in metres <ucel>c<xcel>d<nl>";
    let rows = "| Depths |  |\n| --- | --- |\n| a | b |\n| in metres |  |\n| c | d |";
    assert_eq!(written("table", astray), rows);
}

#[test]
fn a_chart_that_was_read_is_a_table_and_a_picture_keeps_its_place_with_the_words_on_it() {
    assert_eq!(
        written("chart", "Year | Ships\n\n2021 | 14\n2022 |"),
        "| Year | Ships |\n| --- | --- |\n| 2021 | 14 |\n| 2022 |  |"
    );
    assert_eq!([written("chart", "Ships a year"), written("chart", " | ")], ["Ships a year", "![]()"]);
    let page = [said("image", "HARBOUR\nCLOSED"), said("text", "Seen today."), said("seal", "☒"), said("chart", "")];
    let wanted = PageWriting {
        text: "![]()\n\nHARBOUR\nCLOSED\n\nSeen today.\n\n![]()\n\n![]()".to_owned(),
        pictures: vec![0, 2, 3],
    };
    assert_eq!(page_text(&page), wanted);
    let told = PageWriting { text: "\\![]()\n2021 | 14".to_owned(), pictures: Vec::new() };
    assert_eq!(page_text(&[said("text", "![]()\n2021 | 14")]), told);
}

fn region(label: &str, bounds: [f32; 4], sure: f32) -> PageRegion {
    let kind = LABELS.iter().position(|known| *known == label).unwrap_or(usize::MAX);
    PageRegion { kind, sure, corners: corners(bounds), rank: 0 }
}

fn left(regions: &[PageRegion]) -> Vec<usize> {
    let labels = LABELS.map(str::to_owned);
    let kept = standing(regions.to_vec(), &labels);
    kept.iter().filter_map(|held| regions.iter().position(|region| region == held)).collect()
}

#[test]
fn what_another_region_reads_already_does_not_stand_alone() {
    let sentence = region("text", [0.0, 0.0, 100.0, 20.0], 0.9);
    let inline = |left: f32| region("inline_formula", [left, 5.0, left + 20.0, 15.0], 0.9);
    assert_eq!(left(&[inline(88.0), sentence.clone()]), [1]);
    assert_eq!(left(&[inline(89.0), sentence.clone()]), [0, 1]);
    assert_eq!(left(&[region("image", [0.0, 0.0, 100.0, 20.0], 0.9), inline(10.0)]), [0, 1]);
    assert_eq!(left(&[inline(10.0), region("inline_formula", [5.0, 0.0, 95.0, 20.0], 0.9)]), [0, 1]);
    let twin = |label: &str, sure: f32| region(label, [0.0, 0.0, 100.0, 20.0], sure);
    assert_eq!(left(&[twin("text", 0.6), twin("doc_title", 0.7)]), [1]);
    assert_eq!(left(&[twin("text", 0.7), twin("doc_title", 0.6)]), [0]);
    assert_eq!(left(&[twin("text", 0.7), twin("doc_title", 0.7)]), [0]);
    let nested = |label: &str| left(&[region(label, [10.0, 5.0, 60.0, 15.0], 0.9), twin(label, 0.8)]);
    assert_eq!(["table", "display_formula", "text"].map(nested), [vec![1], vec![1], vec![0, 1]]);
    assert_eq!(left(&[twin("table", 0.7), region("table", [2.0, 0.0, 99.0, 20.0], 0.9)]), [0]);
    assert_eq!(left(&[region("table", [10.0, 5.0, 60.0, 15.0], 0.9), sentence]), [0, 1]);
}

#[test]
fn regions_without_a_line_come_back_at_their_rank() {
    let ranked = |rank: usize| PageRegion { rank, ..region("text", FULL, 0.9) };
    let regions = [ranked(2), ranked(0), ranked(1), ranked(3), ranked(2)];
    let text = |region: Option<usize>, text: &str| RegionText { region, text: text.to_owned() };
    let made = every_region(&regions, vec![text(Some(1), "one"), text(None, "loose"), text(Some(0), "three")]);
    let places: Vec<Option<usize>> = made.iter().map(|back| back.region).collect();
    assert_eq!(places, [Some(1), None, Some(2), Some(0), Some(4), Some(3)]);
    let texts: Vec<&str> = made.iter().map(|back| back.text.as_str()).collect();
    assert_eq!(texts, ["one", "loose", "", "three", "", ""]);
    let bare: Vec<Option<usize>> = every_region(&regions, Vec::new()).iter().map(|back| back.region).collect();
    assert_eq!(bare, [Some(1), Some(2), Some(0), Some(4), Some(3)]);
}

#[test]
fn whatever_the_reader_answers_every_word_of_it_is_written() -> Tested {
    let mut seeded = Seeded::new(61);
    let marks =
        ["<fcel>", "<ecel>", "<lcel>", "<ucel>", "<xcel>", "<nl>", "|", "\n", "\\(", "\\)", "$$", "```\n", "# "];
    let labels = ["table", "chart", "display_formula", "text", "paragraph_title", "image", "inline_formula", "footer"];
    for _ in 0..400 {
        let mut text = String::new();
        let mut wanted = Vec::new();
        for number in 0..seeded.below(12) {
            text.push_str(marks.get(usize::try_from(seeded.below(13))?).copied().unwrap_or_default());
            let word = format!("word{number}");
            text.extend([word.as_str(), " "]);
            wanted.push(word);
        }
        let label = labels.get(usize::try_from(seeded.below(8))?).copied().unwrap_or("text");
        let page = written(label, &text);
        let lost: Vec<&String> = wanted.iter().filter(|word| !page.contains(word.as_str())).collect();
        assert_eq!(lost, Vec::<&String>::new(), "{label}: {text:?} gave {page:?}");
    }
    Ok(())
}

#[test]
fn sift_s_own_reader_of_markdown_finds_the_blocks_that_were_written() {
    let page = [
        said("header", "---"),
        said("header", "title: none\n---"),
        said("doc_title", "Tides\nof 1996"),
        said("paragraph_title", "1.2 Ports"),
        said("text", "```\n# not a title\n| no table\nlast"),
        said("table", "<fcel>Port<fcel>Depth<nl><fcel>North<fcel>12<nl>"),
        said("display_formula", "\\[ - a\n - b \\]"),
        said("text", "2. a second port"),
    ];
    let read = markdown(&page_text(&page).text.replace(HEADER_END, "\n\n"));
    let kinds: Vec<Kind> = read.blocks().iter().map(|block| block.kind).collect();
    let wanted = [
        Kind::Paragraph,
        Kind::Heading(1),
        Kind::Heading(3),
        Kind::Paragraph,
        Kind::Table,
        Kind::Paragraph,
        Kind::Item,
    ];
    assert_eq!(kinds, wanted);
}
