use std::sync::Arc;

use sift_convert::Converter;
use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::{Body, Readout};
use sift_sync::report::Skipped;
use sift_testkit::converter::{ConverterFake, nest};
use sift_testkit::kit::Kit;

pub(crate) type Tested<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) const INSIDE_UNREAD: &str = "is not a format sift reads inside another file: unpack it";
pub(crate) const INSIDE_TWICE: &str = "is held twice under one name by its file: only the first is read";
pub(crate) const NOT_TEXT: &str = "is not text in UTF-8 or UTF-16: convert it to UTF-8";

pub(crate) fn rig() -> Result<(Arc<ConverterFake>, Kit), Box<dyn std::error::Error>> {
    let fake = Arc::new(ConverterFake::new());
    fake.supporting("aa", "alpha", 1);
    let mut kit = Kit::new()?;
    let held = Arc::clone(&fake);
    let converter: Arc<dyn Converter> = held;
    kit.converter = Some(converter);
    Ok((fake, kit))
}

pub(crate) fn pieces(text: &str) -> Vec<Piece> {
    vec![Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }]
}

fn paragraph(text: &str) -> Body {
    Body::Blocks(pieces(text))
}

pub(crate) fn outer(text: &str) -> Readout {
    Readout { name: String::new(), fields: Vec::new(), body: paragraph(text), to_read: Vec::new(), source: None }
}

pub(crate) fn inner(name: &str, text: &str) -> Readout {
    Readout { name: name.to_owned(), fields: Vec::new(), body: paragraph(text), to_read: Vec::new(), source: None }
}

pub(crate) fn raw(name: &str, bytes: &[u8]) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Raw(bytes.to_vec()),
        to_read: Vec::new(),
        source: None,
    }
}

pub(crate) fn refused(name: &str, reason: &str) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: Vec::new(),
        body: Body::Refused(reason.to_owned()),
        to_read: Vec::new(),
        source: None,
    }
}

pub(crate) fn field(name: &str, value: &str) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_owned() }
}

pub(crate) fn skipped(path: &str, reason: &str) -> Skipped {
    Skipped { path: path.to_owned(), reason: reason.to_owned() }
}

pub(crate) fn pack(fake: &ConverterFake, kit: &Kit, answer: Vec<Readout>) {
    nest(fake, "pack.aa", answer);
    kit.tree.put("pack.aa", "the bytes of the pack");
}

pub(crate) fn fields_of(kit: &Kit, path: &str) -> Result<Vec<FieldValue>, Box<dyn std::error::Error>> {
    let (snapshot, io) = (kit.collection.snapshot(), kit.collection.working());
    let entry = snapshot.catalog().get(io, path)?.ok_or("the document is not in the catalog")?;
    let hash = entry.state.content().ok_or("the document holds no content")?;
    let seat = snapshot.place(io, hash)?.ok_or("the content lies in no segment")?;
    let part = snapshot.parts().get(usize::try_from(seat.part)?).ok_or("the segment is missing")?;
    let content = part.opened.texts.content(io, seat.content)?.ok_or("the content is missing")?;
    Ok(part.opened.texts.fields(io, &content)?)
}

#[test]
fn a_file_with_two_inner_documents_gives_three_documents_each_found_by_its_address() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("one.md", "basalt first"), inner("two", "quartz second")]);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (3, 0));
    assert_eq!(kit.collection.snapshot().manifest().documents, 3);
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#one.md:1-1"]);
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#two:1-1"]);
    assert_eq!(kit.read("kit/pack.aa#one.md:1-1", 4_000)?.text, "basalt first");
    assert_eq!(kit.read("kit/pack.aa#two:1-1", 4_000)?.text, "quartz second");
    assert_eq!(fake.calls(), ["pack.aa"]);
    Ok(())
}

#[test]
fn the_fields_of_the_file_and_of_each_inner_document_are_held() -> Tested {
    let (fake, kit) = rig()?;
    let mut whole = outer("granite outer");
    whole.fields = vec![field("kind", "archive")];
    let mut first = inner("one.md", "basalt first");
    first.fields = vec![field("author", "Ada"), field("topic", "tides")];
    pack(&fake, &kit, vec![whole, first, inner("two", "quartz second")]);
    kit.sync()?;
    assert_eq!(fields_of(&kit, "pack.aa")?, [field("kind", "archive")]);
    assert_eq!(fields_of(&kit, "pack.aa#one.md")?, [field("author", "Ada"), field("topic", "tides")]);
    assert_eq!(fields_of(&kit, "pack.aa#two")?, []);
    Ok(())
}

#[test]
fn an_inner_raw_markdown_is_read_as_markdown_with_its_front_matter_as_fields() -> Tested {
    let (fake, kit) = rig()?;
    let note = b"---\ntitle: Tides\ntags: sea\n---\n# Basalt notes\n\nbasalt under the sea\n";
    pack(&fake, &kit, vec![outer("granite outer"), raw("notes.md", note)]);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(fields_of(&kit, "pack.aa#notes.md")?, [field("title", "Tides"), field("tags", "sea")]);
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#notes.md:5-7"]);
    assert_eq!(kit.found("tides")?, ["kit/pack.aa#notes.md:1-4"]);
    Ok(())
}

#[test]
fn an_inner_raw_text_file_is_read_as_plain_text() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), raw("plain.txt", "quartz caf\u{e9}\nsecond line".as_bytes())]);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (2, 0));
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#plain.txt:1-2"]);
    assert_eq!(kit.read("kit/pack.aa#plain.txt:1-2", 4_000)?.text, "quartz caf\u{e9}\nsecond line");
    Ok(())
}

#[test]
fn an_inner_raw_in_a_format_sift_cannot_read_inside_a_file_fails_alone() -> Tested {
    let (fake, kit) = rig()?;
    let answer = vec![
        outer("granite outer"),
        raw("rows.jsonl", b"{\"id\": \"a\", \"text\": \"x\"}\n"),
        raw("blob.dat", b"bytes"),
        raw("noextension", b"bytes"),
        inner("good", "quartz good"),
    ];
    pack(&fake, &kit, answer);
    let report = kit.sync()?;
    let expected = [
        skipped("pack.aa#blob.dat", INSIDE_UNREAD),
        skipped("pack.aa#noextension", INSIDE_UNREAD),
        skipped("pack.aa#rows.jsonl", INSIDE_UNREAD),
    ];
    assert_eq!(report.failed, expected);
    assert_eq!((report.added, report.failures), (2, 3));
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#good:1-1"]);
    Ok(())
}

#[test]
fn inner_raw_bytes_that_are_no_text_fail_alone() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), raw("bad.txt", &[0xc3, 0x28, 0xa0]), inner("good", "quartz good")]);
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa#bad.txt", NOT_TEXT)]);
    assert_eq!((report.added, report.failures), (2, 1));
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#good:1-1"]);
    Ok(())
}

#[test]
fn an_inner_refusal_fails_only_that_document_with_its_reason() -> Tested {
    let (fake, kit) = rig()?;
    let answer = vec![outer("granite outer"), refused("bad", "the picture is damaged"), inner("good", "quartz good")];
    pack(&fake, &kit, answer);
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa#bad", "the picture is damaged")]);
    assert_eq!((report.added, report.failures), (2, 1));
    assert_eq!(kit.found("granite")?, ["kit/pack.aa:1-1"]);
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#good:1-1"]);
    Ok(())
}

#[test]
fn two_inner_documents_under_one_name_read_the_first_and_fail_the_second() -> Tested {
    let (fake, kit) = rig()?;
    pack(&fake, &kit, vec![outer("granite outer"), inner("dup", "basalt first"), inner("dup", "quartz second")]);
    let report = kit.sync()?;
    assert_eq!(report.failed, [skipped("pack.aa#dup", INSIDE_TWICE)]);
    assert_eq!((report.added, report.failures), (2, 1));
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#dup:1-1"]);
    assert_eq!(kit.found("quartz")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn names_holding_hash_colon_and_percent_are_escaped_in_the_address() -> Tested {
    let (fake, kit) = rig()?;
    let answer = vec![outer("granite outer"), inner("a#b", "basalt"), inner("c:d", "quartz"), inner("e%f", "gneiss")];
    pack(&fake, &kit, answer);
    let report = kit.sync()?;
    assert_eq!((report.added, report.failures), (4, 0));
    assert_eq!(kit.found("basalt")?, ["kit/pack.aa#a%23b:1-1"]);
    assert_eq!(kit.found("quartz")?, ["kit/pack.aa#c%3Ad:1-1"]);
    assert_eq!(kit.found("gneiss")?, ["kit/pack.aa#e%25f:1-1"]);
    Ok(())
}

#[test]
fn the_fields_a_worker_names_are_held_to_the_limits_of_the_store() -> Tested {
    let (fake, kit) = rig()?;
    let mut whole = outer("granite outer");
    whole.fields = vec![
        field("kind", "\"archive\""),
        field("", "nameless"),
        field("long", &"x".repeat(201)),
        field("a=b", "split"),
        field("empty", ""),
        field("kept", &"y".repeat(200)),
    ];
    let mut crowded = inner("many", "basalt many");
    crowded.fields = (0..70).map(|number| field(&format!("f{number:02}"), "v")).collect();
    pack(&fake, &kit, vec![whole, crowded]);
    kit.sync()?;
    assert_eq!(fields_of(&kit, "pack.aa")?, [field("kind", "\"archive\""), field("kept", &"y".repeat(200))]);
    let held = fields_of(&kit, "pack.aa#many")?;
    assert_eq!((held.len(), held.first(), held.last()), (64, Some(&field("f00", "v")), Some(&field("f63", "v"))));
    Ok(())
}
