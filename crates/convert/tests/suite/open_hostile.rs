use sift_core::num::far;
use sift_proto::block::fits;
use sift_testkit::seeded::Seeded;

use crate::office::{Files, Tested, convert, joined};
use crate::open_kit::{archived, body_of, boxed, content, grid, line, refusal_of, veil, words};

const ROUNDS: usize = 600;
const KINDS: [&str; 3] = ["text", "spreadsheet", "presentation"];
const NAMES: [&str; 3] = ["hostile.odt", "hostile.ods", "hostile.odp"];
const SOUP: [&str; 20] = [
    "<text:p>loose</text:p>",
    "<text:h text:outline-level=\"99\">high</text:h>",
    "<text:s text:c=\"4000000000\"/>",
    "<text:list>",
    "</text:list>",
    "<text:note><text:note-body><text:p>note</text:p></text:note-body></text:note>",
    "<table:table table:name=\"Soup\">",
    "</table:table>",
    "<table:table-column table:visibility=\"collapse\" table:number-columns-repeated=\"4000000000\"/>",
    "<table:table-row table:number-rows-repeated=\"4000000000\">",
    "</table:table-row>",
    "<table:table-cell table:number-columns-repeated=\"9000\"><text:p>v</text:p></table:table-cell>",
    "<table:table-cell table:number-columns-spanned=\"4000000000\" table:number-rows-spanned=\"9\">",
    "</table:table-cell>",
    "<table:covered-table-cell/>",
    "<draw:page>",
    "</draw:page>",
    "<presentation:notes>",
    "<draw:frame presentation:class=\"title\">",
    "</draw:frame>",
];

fn index(random: &mut Seeded, length: usize) -> usize {
    far(random.below(u64::try_from(length).unwrap_or(u64::MAX)))
}

fn sound(kind: &str) -> Tested<Vec<u8>> {
    let table = grid("T", &[line(&boxed("Head")), line(&boxed("v"))].concat());
    let inner = match kind {
        "spreadsheet" => table,
        "presentation" => format!("<draw:page><draw:frame>{}{table}</draw:frame></draw:page>", words("amber")),
        _ => [words("amber"), table].concat(),
    };
    body_of(kind, &veil("table", "Gone", "table-properties table:display=\"false\""), &inner)
}

fn souped(random: &mut Seeded, kind: &str) -> Tested<Vec<u8>> {
    let mut inner = String::new();
    for _ in 0..=random.below(30) {
        inner.push_str(SOUP.get(index(random, SOUP.len())).copied().unwrap_or_default());
    }
    body_of(kind, "", &inner)
}

fn mangled(random: &mut Seeded, kind: &str) -> Tested<Vec<u8>> {
    let mut xml = content("", &format!("<office:{kind}>{}</office:{kind}>", words("amber"))).into_bytes();
    let position = index(random, xml.len());
    xml.truncate(if random.below(2) == 0 { position } else { xml.len() });
    let change = u8::try_from(random.below(127)).unwrap_or(0);
    if let Some(byte) = xml.get_mut(position) {
        *byte ^= change;
    }
    archived(&String::from_utf8_lossy(&xml))
}

fn damaged(random: &mut Seeded, mut bytes: Vec<u8>) -> Vec<u8> {
    let position = index(random, bytes.len());
    if random.below(2) == 0 {
        bytes.truncate(position);
    } else if let Some(byte) = bytes.get_mut(position) {
        *byte ^= u8::try_from(random.below(255)).unwrap_or(0);
    }
    bytes
}

fn nested(random: &mut Seeded, kind: &str) -> Tested<Vec<u8>> {
    let tags = ["text:span", "text:list", "table:table", "draw:g", "presentation:notes", "text:p"];
    let tag = tags.get(index(random, tags.len())).copied().unwrap_or_default();
    let depth = index(random, 400);
    let inner = format!("{}{}", format!("<{tag}>").repeat(depth), format!("</{tag}>").repeat(depth));
    body_of(kind, "", &format!("<draw:page><text:p>{inner}</text:p></draw:page>{inner}"))
}

#[test]
fn hostile_open_documents_are_read_or_refused() -> Tested<()> {
    let mut random = Seeded::new(0x0d0c_1222);
    let mut violations = Vec::new();
    for round in 0..ROUNDS {
        let of_kind = index(&mut random, KINDS.len());
        let kind = KINDS.get(of_kind).copied().unwrap_or("text");
        let bytes = match round.checked_rem(5) {
            Some(0) => {
                let length = index(&mut random, 128);
                random.bytes(length)
            }
            Some(1) => damaged(&mut random, sound(kind)?),
            Some(2) => souped(&mut random, kind)?,
            Some(3) => mangled(&mut random, kind)?,
            _ => nested(&mut random, kind)?,
        };
        let name = NAMES.get(of_kind).copied().unwrap_or("hostile.odt");
        let held = match convert(name, bytes) {
            Ok(blocks) => fits(&blocks),
            Err(reason) => !reason.to_string().is_empty() && !reason.to_string().contains("broke"),
        };
        if !held {
            violations.push(round);
        }
    }
    assert_eq!(violations, Vec::<usize>::new());
    Ok(())
}

#[test]
fn open_repeats_that_multiply_to_a_flood_are_refused() -> Tested<()> {
    let row = format!(
        "<table:table-row table:number-rows-repeated=\"1048576\">{}</table:table-row>",
        boxed(&"v".repeat(16_000))
    );
    let refusal = refusal_of("flood.ods", body_of("spreadsheet", "", &grid("S", &row))?)?;
    assert_eq!(refusal, "the file holds more text than the converter returns");
    Ok(())
}

#[test]
fn open_archives_without_content_are_refused() -> Tested<()> {
    let bytes = Files::new().with("styles.xml", "<x/>").zipped()?;
    let refusal = refusal_of("empty.odt", bytes)?;
    assert_eq!(refusal, "is not an OpenDocument file: it holds no content.xml");
    Ok(())
}

#[test]
fn open_files_that_are_no_archive_are_refused() -> Tested<()> {
    let refusal = refusal_of("plain.ods", b"amber".to_vec())?;
    assert_eq!(refusal, "the file is not a readable archive: invalid Zip archive: Could not find EOCD");
    Ok(())
}

#[test]
fn open_content_that_is_no_sound_xml_is_refused() -> Tested<()> {
    let whole = content("", &format!("<office:text>{}</office:text>", words("amber")));
    let cut = whole.get(..whole.find("amber").unwrap_or_default()).unwrap_or_default().to_owned();
    let deep = body_of("text", "", &joined(0..300, |_| "<text:span>".to_owned()))?;
    let refusals = [
        refusal_of("cut.odt", archived(&cut)?)?,
        refusal_of("none.odt", archived("")?)?,
        refusal_of("crossed.odt", body_of("text", "", "<text:p></text:h>")?)?,
        refusal_of("secret.odt", body_of("text", "", "<text:p>&secret;</text:p>")?)?,
        refusal_of("typed.odt", archived("<!DOCTYPE office><office/>")?)?,
        refusal_of("deep.odt", deep)?,
    ];
    let expected = [
        "the XML ends inside an element",
        "the XML holds no element",
        "the XML cannot be read: ill-formed document: expected `</text:p>`, but `</text:h>` was found",
        "the XML names an entity `secret` that office files do not define",
        "the XML declares a document type with entities, which office files do not hold",
        "the XML nests deeper than 256 elements",
    ];
    assert_eq!(refusals, expected);
    Ok(())
}
