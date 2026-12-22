use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::Readout;
use sift_testkit::seeded::Seeded;

use crate::mail_build::{letter, paragraph, piece, read_outlook};
use crate::mail_hostile::{hostile, sound};
use crate::mail_msg::bare;
use crate::mail_parts::item;
use crate::msg_build::{ATTACHED_LONG, BODY_HTML, BODY_TEXT, EMBEDDED_HEADER, Msg, attachment_at, embedded_at};
use crate::office::Tested;
use crate::zipped::refused;

const BODY_RICH: u16 = 0x1009;
const PACKED: &[u8] = b"LZFu";
const STORED: &[u8] = b"MELA";
const MOST_RAW: u32 = 64 << 20;
const ROOMY: u32 = 1 << 16;
const GROUP: usize = 8;
const UNPACKABLE: &str = "holds a rich text body that cannot be unpacked";
const NOT_RICH: &str = "is not rich text that can be read";
const ROUNDS: usize = 300;
const SPECIFIED: &[u8] = b"\x2d\x00\x00\x00\x2b\x00\x00\x00\x4c\x5a\x46\x75\xf1\xc5\xc7\xa7\x03\x00\x0a\x00\
\x72\x63\x70\x67\x31\x32\x35\x42\x32\x0a\xf3\x20\x68\x65\x6c\x09\x00\x20\x62\x77\x05\xb0\x6c\x64\x7d\x0a\x80\
\x0f\xa0";

fn framed(kind: &[u8], raw: u32, body: &[u8]) -> Tested<Vec<u8>> {
    let size = u32::try_from(body.len().saturating_add(12))?;
    Ok([&size.to_le_bytes()[..], &raw.to_le_bytes(), kind, &[0; 4], body].concat())
}

fn literals(text: &[u8]) -> Vec<u8> {
    text.chunks(GROUP).flat_map(|group| [&[0_u8][..], group].concat()).collect()
}

fn stored(text: &[u8]) -> Tested<Vec<u8>> {
    framed(STORED, u32::try_from(text.len())?, text)
}

fn packed(text: &[u8]) -> Tested<Vec<u8>> {
    framed(PACKED, u32::try_from(text.len())?, &literals(text))
}

fn rich(property: &[u8]) -> Msg {
    bare(&[]).binary("", BODY_RICH, property)
}

fn body_of(msg: Msg) -> Tested<Vec<Readout>> {
    read_outlook(msg.build()?)
}

fn body_only(pieces: Vec<Piece>) -> Vec<Readout> {
    vec![letter("", Vec::new(), pieces)]
}

fn said(text: &str) -> Vec<Readout> {
    body_only(vec![paragraph(text)])
}

fn refusal(msg: Msg) -> Tested<String> {
    Ok(read_outlook(msg.build()?).err().ok_or("a refusal")?.to_string())
}

#[test]
fn the_specified_packed_body_gives_its_paragraph() -> Tested<()> {
    assert_eq!(body_of(rich(SPECIFIED))?, said("hello world"));
    Ok(())
}

#[test]
fn a_stored_body_and_a_body_of_literals_give_their_text() -> Tested<()> {
    let text = b"{\\rtf1 Lanterns burn over the harbour.}";
    assert_eq!(body_of(rich(&stored(text)?))?, said("Lanterns burn over the harbour."));
    assert_eq!(body_of(rich(&packed(text)?))?, said("Lanterns burn over the harbour."));
    Ok(())
}

#[test]
fn a_stored_body_shorter_than_its_stated_size_is_read_whole() -> Tested<()> {
    assert_eq!(body_of(rich(&framed(STORED, ROOMY, b"{\\rtf1 Tide}")?))?, said("Tide"));
    Ok(())
}

#[test]
fn a_reference_reads_from_the_primed_dictionary() -> Tested<()> {
    let body = [&[0x01, 0x00, 0x04][..], b" Tide}"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, 12, &body)?))?, said("Tide"));
    Ok(())
}

#[test]
fn a_reference_that_overlaps_the_write_position_repeats_what_it_writes() -> Tested<()> {
    let body = [&literals(b"{\\rtf1 a")[..], &[0x01, 0x0D, 0x6F], b"}"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, ROOMY, &body)?))?, said(&"a".repeat(18)));
    Ok(())
}

#[test]
fn output_stops_at_the_stated_size_even_inside_a_reference() -> Tested<()> {
    let body = [&literals(b"{\\rtf1 a")[..], &[0x01, 0x0D, 0x6F], b"}"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, 11, &body)?))?, said("aaaa"));
    let text = b"{\\rtf1 Tide table}";
    assert_eq!(body_of(rich(&framed(PACKED, 11, &literals(text))?))?, said("Tide"));
    assert_eq!(body_of(rich(&framed(STORED, 11, text)?))?, said("Tide"));
    Ok(())
}

#[test]
fn a_reference_to_the_write_position_ends_the_body() -> Tested<()> {
    let body = [&literals(b"{\\rtf1 a")[..], &[0x02], b"}", &[0x0D, 0x80], b" lost"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, ROOMY, &body)?))?, said("a"));
    Ok(())
}

#[test]
fn the_dictionary_wraps_and_a_reference_reads_across_its_end() -> Tested<()> {
    let text = format!("{{\\rtf1{{\\*\\pad {}}}Harbour ", "x".repeat(3873));
    let body = [&literals(text.as_bytes())[..], &[0x01, 0xFF, 0xF6], b"}"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, ROOMY, &body)?))?, said("Harbour Harbour"));
    Ok(())
}

#[test]
fn a_stream_cut_short_gives_what_was_unpacked_up_to_there() -> Tested<()> {
    let whole = packed(b"{\\rtf1 Lanterns burn}")?;
    let cut = whole.get(..31).ok_or("a prefix")?;
    assert_eq!(body_of(rich(cut))?, said("Lanter"));
    let half = [&literals(b"{\\rtf1 a")[..], &[0x01, 0x0D]].concat();
    assert_eq!(body_of(rich(&framed(PACKED, ROOMY, &half)?))?, said("a"));
    Ok(())
}

#[test]
fn a_body_that_is_a_web_page_wrapped_in_rich_text_is_read_as_the_page() -> Tested<()> {
    let text = b"{\\rtf1\\ansi\\fromhtml1 {\\*\\htmltag <h1>}Harbour{\\*\\htmltag </h1>}}";
    assert_eq!(body_of(rich(&packed(text)?))?, body_only(vec![piece(Kind::Heading(1), "Harbour")]));
    Ok(())
}

#[test]
fn a_header_that_is_short_of_an_unknown_kind_or_states_too_much_is_refused() -> Tested<()> {
    let short = framed(STORED, 0, b"")?;
    let cases = [
        short.get(..15).ok_or("a prefix")?.to_vec(),
        framed(b"ABCD", 4, b"text")?,
        framed(STORED, MOST_RAW.saturating_add(1), b"{\\rtf1 a}")?,
        framed(PACKED, u32::MAX, &literals(b"{\\rtf1 a}"))?,
    ];
    let mut reasons = Vec::new();
    for case in cases {
        reasons.push(refusal(rich(&case))?);
    }
    assert_eq!(reasons, vec![UNPACKABLE.to_owned(); 4]);
    Ok(())
}

#[test]
fn a_stated_size_of_exactly_64_mib_is_read() -> Tested<()> {
    assert_eq!(body_of(rich(&framed(STORED, MOST_RAW, b"{\\rtf1 a}")?))?, said("a"));
    assert_eq!(body_of(rich(&framed(PACKED, MOST_RAW, &literals(b"{\\rtf1 a}"))?))?, said("a"));
    Ok(())
}

#[test]
fn a_body_that_unpacks_to_no_rich_text_is_refused() -> Tested<()> {
    assert_eq!(refusal(rich(&stored(b"plain words")?))?, NOT_RICH);
    assert_eq!(refusal(rich(&packed(b"")?))?, NOT_RICH);
    Ok(())
}

#[test]
fn a_plain_body_and_a_web_body_win_over_the_rich_one() -> Tested<()> {
    let broken = b"short";
    let plain = rich(broken).wide("", BODY_TEXT, "Plain words.");
    let binary = rich(broken).binary("", BODY_HTML, b"<p>Web words.</p>");
    let wide = rich(broken).wide("", BODY_HTML, "<p>Page words.</p>");
    assert_eq!(body_of(plain)?, said("Plain words."));
    assert_eq!(body_of(binary)?, said("Web words."));
    assert_eq!(body_of(wide)?, said("Page words."));
    Ok(())
}

#[test]
fn empty_plain_and_web_texts_leave_room_for_the_rich_body() -> Tested<()> {
    let msg = rich(&stored(b"{\\rtf1 Tide}")?).wide("", BODY_TEXT, "").wide("", BODY_HTML, "");
    assert_eq!(body_of(msg)?, said("Tide"));
    Ok(())
}

#[test]
fn a_web_body_of_no_bytes_leaves_room_for_the_rich_body() -> Tested<()> {
    let tide = stored(b"{\\rtf1 Tide}")?;
    for msg in [rich(&tide).binary("", BODY_HTML, b""), rich(&tide).narrow("", BODY_HTML, b"")] {
        assert_eq!(body_of(msg)?, said("Tide"));
    }
    Ok(())
}

#[test]
fn bytes_after_the_stated_packed_size_are_not_read() -> Tested<()> {
    let text: &[u8] = b"{\\rtf1 a";
    let unpacked = [framed(PACKED, ROOMY, &literals(text))?, literals(b" lost}")].concat();
    let plain = [framed(STORED, ROOMY, text)?, b" lost}".to_vec()].concat();
    assert_eq!(body_of(rich(&unpacked))?, said("a"));
    assert_eq!(body_of(rich(&plain))?, said("a"));
    Ok(())
}

#[test]
fn a_reference_to_a_place_never_written_gives_zero_bytes() -> Tested<()> {
    let body = [&literals(b"{\\rtf1 a")[..], &[0x01, 0x7D, 0x02], b"b}"].concat();
    assert_eq!(body_of(rich(&framed(PACKED, ROOMY, &body)?))?, said("ab"));
    Ok(())
}

#[test]
fn an_embedded_message_with_a_broken_rich_body_is_refused_alone() -> Tested<()> {
    let inner = embedded_at("", 0);
    let msg = bare(&[])
        .wide(&attachment_at("", 0), ATTACHED_LONG, "a")
        .fixed(&inner, EMBEDDED_HEADER, &[])
        .binary(&inner, BODY_RICH, b"short");
    let expected = vec![letter("", Vec::new(), vec![item("a.msg")]), refused("a.msg", UNPACKABLE)];
    assert_eq!(body_of(msg)?, expected);
    Ok(())
}

#[test]
fn hostile_packed_rich_text_is_read_or_refused() -> Tested<()> {
    let mut random = Seeded::new(0x6d41_0303);
    let valid = [SPECIFIED.to_vec(), packed(b"{\\rtf1 Harbour {\\b plan}\\par }")?, stored(b"{\\rtf1 Tide}")?];
    let mut unsound = Vec::new();
    for (round, base) in (0..ROUNDS).zip(valid.iter().cycle()) {
        let count = usize::try_from(random.below(512))?;
        let raw = u32::try_from(random.below(u64::from(MOST_RAW)))?;
        let noise = framed(PACKED, raw, &[&literals(b"{\\rtf1 ")[..], &random.bytes(count)].concat())?;
        for property in [hostile(&mut random, round, base), noise] {
            if !sound(body_of(rich(&property))) {
                unsound.push(round);
            }
        }
    }
    assert_eq!(unsound, Vec::<usize>::new());
    Ok(())
}
