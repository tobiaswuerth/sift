use sift_proto::block::Piece;

use crate::html_text::prose;
use crate::office::{Files, Tested, convert};
use crate::open_furniture::{body, flat, page, styled};
use crate::open_kit::{boxed, grid, line, refusal_of, words};

const PICTURE_OVER_THE_LIMIT: usize = 65 << 20;
const DEEPEST_XML: usize = 256;
const LAYERS_AROUND: usize = 4;
const UNREAD: &str = "The headers and footers of this file could not be read: ";
const REPEATED: &str = "<table:table table:name=\"T\"><table:table-row table:number-rows-repeated=\"20000\"><table:table-cell><text:p>\
     Berth</text:p></table:table-cell></table:table-row></table:table>";

struct FlatFile {
    kind: &'static str,
    inner: String,
    name: &'static str,
    text: &'static str,
}

fn headed(inner: &str) -> String {
    page("A", &format!("<style:header>{inner}</style:header>"))
}

fn nested(layers: usize) -> String {
    let (open, close) = ("<text:section>".repeat(layers), "</text:section>".repeat(layers));
    headed(&format!("{open}<text:p>Harbor</text:p>{close}"))
}

fn letter(pages: &str) -> Vec<u8> {
    flat(pages, "text", &words("Dawn.")).into_bytes()
}

fn told(read: &[Piece]) -> Vec<&str> {
    read.iter().map(|piece| piece.text.strip_prefix(UNREAD).map_or(piece.text.as_str(), |_| UNREAD)).collect()
}

#[test]
fn a_header_beyond_a_limit_is_noted_in_a_flat_text_as_in_a_packed_one() -> Tested<()> {
    let packed = Files::new().with("content.xml", &body("text", &words("Dawn.")));
    let packed = packed.with("styles.xml", &styled("", &headed(REPEATED))).zipped()?;
    let expected = convert("letter.odt", packed)?;
    assert_eq!(told(&expected), ["Dawn.", UNREAD]);
    assert_eq!(convert("letter.fodt", letter(&headed(REPEATED)))?, expected);
    Ok(())
}

#[test]
fn a_header_beyond_a_limit_does_not_concern_a_flat_sheet_or_deck() -> Tested<()> {
    let sheet = grid("Berths", &[line(&boxed("Boat")), line(&boxed("Heron"))].concat());
    let deck = format!("<draw:page><draw:frame>{}</draw:frame></draw:page>", words("Tides"));
    let files = [
        FlatFile { kind: "spreadsheet", inner: sheet, name: "a.fods", text: "| Boat |\n| --- |\n| Heron |" },
        FlatFile { kind: "presentation", inner: deck, name: "a.fodp", text: "Tides" },
    ];
    for FlatFile { kind, inner, name, text } in files {
        let read = convert(name, flat(&headed(REPEATED), kind, &inner).into_bytes())?;
        assert_eq!(told(&read), [text], "{name}");
    }
    Ok(())
}

#[test]
fn a_header_that_cannot_be_read_never_costs_the_text_after_it() -> Tested<()> {
    let deep = DEEPEST_XML - LAYERS_AROUND - 1;
    assert_eq!(told(&convert("letter.fodt", letter(&nested(deep)))?), ["Harbor", "Dawn."]);
    assert_eq!(told(&convert("letter.fodt", letter(&nested(deep + 1)))?), ["Dawn.", UNREAD]);
    assert_eq!(told(&convert("letter.fodt", letter(&nested(deep * 4)))?), ["Dawn.", UNREAD]);
    let unknown = letter(&headed("<text:p>Ref. &harbor; 4 &pier;</text:p><text:p/>"));
    assert_eq!(told(&convert("letter.fodt", unknown)?), ["Dawn.", UNREAD]);
    Ok(())
}

#[test]
fn a_flat_file_whose_xml_is_broken_in_a_header_is_refused_with_the_first_reason() -> Tested<()> {
    let refusal = refusal_of("letter.fodt", letter(&headed("<text:p>Harbor</text:h>")))?;
    assert!(refusal.starts_with("the XML cannot be read: "), "{refusal}");
    let whole = letter(&headed("<text:p>&harbor;"));
    let cut = whole.get(..whole.len().saturating_sub(200)).ok_or("a start")?.to_vec();
    let ending = refusal_of("letter.fodt", cut)?;
    assert_eq!(ending, "the XML cannot be read: syntax error: tag not closed: `>` not found before end of input");
    Ok(())
}

#[test]
fn a_picture_of_any_size_inside_a_flat_file_is_passed_over() -> Tested<()> {
    let data = "iVBO".repeat(PICTURE_OVER_THE_LIMIT.div_ceil(4));
    let picture = format!(
        "<text:p>Pier<draw:frame><draw:image><office:binary-data>{data}</office:binary-data></draw:image></draw:frame>\
         </text:p><text:p>Dawn.</text:p>"
    );
    assert_eq!(convert("letter.fodt", flat("", "text", &picture).into_bytes())?, [prose("Pier"), prose("Dawn.")]);
    Ok(())
}

#[test]
fn what_is_passed_over_ends_where_its_element_ends() -> Tested<()> {
    let odd = "a &amp; b &#65; &harbor;<x/>c<!-- d --> e &lt; f<x>g<y/>h</x><![CDATA[</office:annotation>]]>i<?j k?>l";
    for passed in [odd, "", "<x></x>", "&", "<x/>"] {
        let forms = format!("<office:annotation>{passed}</office:annotation>");
        let inner = format!("{}{forms}<office:annotation/>{}", words("Pier"), words("Dawn."));
        let read = convert("a.fodt", flat("", "text", &inner).into_bytes())?;
        assert_eq!(read, [prose("Pier"), prose("Dawn.")], "{passed}");
    }
    Ok(())
}
