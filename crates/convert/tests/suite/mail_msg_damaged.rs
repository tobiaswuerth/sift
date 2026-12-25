use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::readout::Readout;

use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_msg::bare;
use crate::mail_msg_rich::{NOT_RICH, UNPACKABLE};
use crate::mail_parts::item;
use crate::msg_build::{
    BODY_HTML, BODY_RICH, BODY_TEXT, Msg, PACKED, Recipient, SENDER_NAME, SENDER_SMTP, STORED, SUBJECT, TO, Token,
    closing, flagged, framed, named, packed, rich_checksum, spoken, stored,
};
use crate::office::Tested;
use crate::zipped_hostile::{first_at, patched};

const TEXT: &[u8] = b"{\\rtf1 Tide}";
const CHECKSUM_AT: usize = 12;
const LETTER_AT: usize = 24;
const ENTRY_SIZE_AT: usize = 120;
const SPECIFIED_SUM: u32 = 0xA7C7_C5F1;
const SPECIFIED_BODY: &[u8] = b"\x03\x00\x0a\x00rcpg125B2\x0a\xf3 hel\x09\x00 bw\x05\xb0ld}\x0a\x80\x0f\xa0";

fn refusal(property: &[u8]) -> Tested<String> {
    let read = read_outlook(bare(&[]).binary("", BODY_RICH, property).build()?);
    Ok(read.err().ok_or("a refusal")?.to_string())
}

fn altered(property: &[u8], at: usize) -> Tested<Vec<u8>> {
    let mut bytes = property.to_vec();
    let byte = bytes.get_mut(at).ok_or("a byte to alter")?;
    *byte ^= 1;
    Ok(bytes)
}

fn overstated(kind: &[u8], body: &[u8]) -> Tested<Vec<u8>> {
    let mut property = framed(kind, u32::try_from(TEXT.len())?, body)?;
    let size = property.first_mut().ok_or("a size")?;
    *size = size.saturating_add(4);
    Ok(property)
}

fn ended() -> Tested<Vec<u8>> {
    Ok(flagged(&[spoken(TEXT), vec![closing(TEXT.len())?]].concat()))
}

fn harbour(body: Msg) -> Msg {
    let who = Recipient { name: "Tomas Reed", smtp: "tomas@example.com", kind: Some(TO) };
    bare(&[])
        .wide("", SUBJECT, "Harbor plan")
        .wide("", SENDER_NAME, "Mara Quill")
        .wide("", SENDER_SMTP, "mara@example.org")
        .recipient("", 0, &who)
        .attachment("", 0, &named("tides.pdf"))
        .with(body)
}

fn harbour_read(body: Vec<Piece>) -> Vec<Readout> {
    let fields =
        vec![field("subject", "Harbor plan"), field("from", "mara@example.org"), field("to", "tomas@example.com")];
    let head = vec![
        piece(Kind::Heading(1), "Harbor plan"),
        paragraph("From: Mara Quill <mara@example.org>\nTo: Tomas Reed <tomas@example.com>"),
    ];
    vec![letter("", fields, [head, body, vec![item("tides.pdf")]].concat())]
}

fn answer(msg: Msg) -> Tested<Result<Vec<Readout>, String>> {
    Ok(read_outlook(msg.build()?).map_err(|refusal| refusal.to_string()))
}

fn broken() -> Msg {
    Msg::new().binary("", BODY_RICH, b"short")
}

#[test]
fn the_test_builder_writes_the_checksum_of_the_specification() {
    assert_eq!(rich_checksum(SPECIFIED_BODY), SPECIFIED_SUM);
}

#[test]
fn a_packed_body_whose_checksum_does_not_match_is_refused() -> Tested<()> {
    let sound = packed(TEXT)?;
    let wrong_sum = altered(&sound, CHECKSUM_AT)?;
    let wrong_letter = altered(&sound, LETTER_AT)?;
    assert_eq!([refusal(&wrong_sum)?, refusal(&wrong_letter)?], [UNPACKABLE; 2]);
    Ok(())
}

#[test]
fn a_packed_body_with_fewer_bytes_than_its_header_says_is_refused() -> Tested<()> {
    let compressed = overstated(PACKED, &ended()?)?;
    let plain = overstated(STORED, TEXT)?;
    assert_eq!([refusal(&compressed)?, refusal(&plain)?], [UNPACKABLE; 2]);
    Ok(())
}

#[test]
fn a_packed_body_that_unpacks_to_fewer_bytes_than_its_raw_size_is_refused() -> Tested<()> {
    let raw = u32::try_from(TEXT.len().saturating_add(1))?;
    let compressed = framed(PACKED, raw, &ended()?)?;
    let plain = framed(STORED, raw, TEXT)?;
    assert_eq!([refusal(&compressed)?, refusal(&plain)?], [UNPACKABLE; 2]);
    Ok(())
}

#[test]
fn a_packed_body_that_ends_inside_a_reference_is_refused() -> Tested<()> {
    let mut body = flagged(&[spoken(TEXT), vec![Token::Reference(0x0D60)]].concat());
    body.pop();
    assert_eq!(refusal(&framed(PACKED, u32::try_from(TEXT.len())?, &body)?)?, UNPACKABLE);
    Ok(())
}

#[test]
fn an_empty_rich_body_reads_as_a_message_without_a_body() -> Tested<()> {
    let msg = harbour(Msg::new().binary("", BODY_RICH, b""));
    assert_eq!(answer(msg)?, Ok(harbour_read(Vec::new())));
    Ok(())
}

#[test]
fn a_damaged_rich_body_beside_a_plain_body_leaves_the_plain_body_to_be_read() -> Tested<()> {
    let msg = harbour(broken().wide("", BODY_TEXT, "Plain words."));
    assert_eq!(answer(msg)?, Ok(harbour_read(vec![paragraph("Plain words.")])));
    Ok(())
}

#[test]
fn a_damaged_rich_body_beside_a_web_body_leaves_the_web_body_to_be_read() -> Tested<()> {
    let msg = harbour(broken().binary("", BODY_HTML, b"<p>Web words.</p>"));
    assert_eq!(answer(msg)?, Ok(harbour_read(vec![paragraph("Web words.")])));
    Ok(())
}

#[test]
fn a_damaged_rich_body_beside_a_web_body_without_words_is_noted_and_does_not_refuse_the_message() -> Tested<()> {
    let msg = harbour(broken().binary("", BODY_HTML, b"<p><img src=\"pier.png\"></p>"));
    let note = "This message holds a rich text body that cannot be read: open it in a mail program to read it";
    assert_eq!(answer(msg)?, Ok(harbour_read(vec![paragraph(note)])));
    Ok(())
}

#[test]
fn a_damaged_rich_body_that_is_the_only_body_refuses_the_message() -> Tested<()> {
    let unreadable = stored(b"plain words")?;
    assert_eq!([refusal(b"short")?, refusal(&unreadable)?], [UNPACKABLE, NOT_RICH]);
    Ok(())
}

fn cut_page(msg: Msg) -> Tested<Vec<u8>> {
    let whole = msg.binary("", BODY_HTML, b"<p>Web words.</p>").build()?;
    let entry: Vec<u8> = "__substg1.0_10130102".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let size = first_at(&whole, &entry)?.saturating_add(ENTRY_SIZE_AT);
    patched(whole, size, &(1_u64 << 20).to_le_bytes())
}

fn shown_unknown() -> Piece {
    paragraph(
        "The list of the pictures that the text of this message shows cannot be read (is not an Outlook message that \
         can be read: Found reference to sector 9, but FAT has only 4 entries): open the message in a mail \
         program to read it",
    )
}

#[test]
fn a_web_body_that_is_cut_costs_neither_the_plain_body_nor_the_attachments() -> Tested<()> {
    let read = read_outlook(cut_page(harbour(Msg::new().wide("", BODY_TEXT, "Plain words.")))?)?;
    assert_eq!(read, harbour_read(vec![shown_unknown(), paragraph("Plain words.")]));
    Ok(())
}

#[test]
fn a_web_body_that_is_cut_leaves_the_rich_body_to_be_read() -> Tested<()> {
    let read = read_outlook(cut_page(harbour(Msg::new().binary("", BODY_RICH, &stored(TEXT)?)))?)?;
    assert_eq!(read, harbour_read(vec![shown_unknown(), paragraph("Tide")]));
    Ok(())
}
