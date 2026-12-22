use std::io::{Cursor, Write};

use cfb::CompoundFile;

use crate::office::Tested;

pub(crate) const SUBJECT: u16 = 0x0037;
pub(crate) const SUBMITTED: u16 = 0x0039;
pub(crate) const RECIPIENT_KIND: u16 = 0x0C15;
pub(crate) const SENDER_NAME: u16 = 0x0C1A;
pub(crate) const SENDER_ADDRESS: u16 = 0x0C1F;
pub(crate) const DELIVERED: u16 = 0x0E06;
pub(crate) const BODY_TEXT: u16 = 0x1000;
pub(crate) const BODY_HTML: u16 = 0x1013;
pub(crate) const BODY_RICH: u16 = 0x1009;
pub(crate) const PACKED: &[u8] = b"LZFu";
pub(crate) const STORED: &[u8] = b"MELA";
const COUNTED_HEADER: usize = 12;
const CHECKSUM_POLYNOMIAL: u32 = 0xEDB8_8320;
const BYTE_BITS: u32 = 8;
const GROUP: usize = 8;
const PRIMED_LENGTH: usize = 207;
const WINDOW: usize = 4096;
const LENGTH_BITS: u32 = 4;
pub(crate) const SHOWN_NAME: u16 = 0x3001;
pub(crate) const ADDRESS: u16 = 0x3003;
pub(crate) const ATTACHED_DATA: u16 = 0x3701;
pub(crate) const ATTACHED_SHORT: u16 = 0x3704;
pub(crate) const ATTACHED_LONG: u16 = 0x3707;
pub(crate) const ADDRESS_SMTP: u16 = 0x39FE;
pub(crate) const SENDER_SMTP: u16 = 0x5D01;
pub(crate) const TOP_HEADER: usize = 32;
pub(crate) const EMBEDDED_HEADER: usize = 24;
pub(crate) const PART_HEADER: usize = 8;
pub(crate) const SENT: u64 = 1_773_135_000;
pub(crate) const TO: u64 = 1;
pub(crate) const CC: u64 = 2;
pub(crate) const BCC: u64 = 3;
const WIDE: u16 = 0x001F;
const NARROW: u16 = 0x001E;
const BINARY: u16 = 0x0102;
const OBJECT: u16 = 0x000D;
const INTEGER: u16 = 0x0003;
const TIME: u16 = 0x0040;
const TICKS_PER_SECOND: u64 = 10_000_000;
const SECONDS_TO_1970: u64 = 11_644_473_600;

pub(crate) struct Fixed {
    pub(crate) id: u16,
    pub(crate) kind: u16,
    pub(crate) value: u64,
}

pub(crate) struct Recipient<'a> {
    pub(crate) name: &'a str,
    pub(crate) smtp: &'a str,
    pub(crate) kind: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Attachment<'a> {
    pub(crate) long: Option<&'a str>,
    pub(crate) short: Option<&'a str>,
    pub(crate) shown: Option<&'a str>,
    pub(crate) data: Option<&'a [u8]>,
}

#[derive(Clone, Copy)]
pub(crate) enum Token {
    Literal(u8),
    Reference(u16),
}

pub(crate) fn spoken(text: &[u8]) -> Vec<Token> {
    text.iter().copied().map(Token::Literal).collect()
}

pub(crate) fn closing(unpacked: usize) -> Tested<Token> {
    let place = u16::try_from(PRIMED_LENGTH.saturating_add(unpacked) % WINDOW)?;
    Ok(Token::Reference(place << LENGTH_BITS))
}

pub(crate) fn flagged(tokens: &[Token]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for group in tokens.chunks(GROUP) {
        let marks = group.iter().zip(0_u32..).filter(|(token, _)| matches!(token, Token::Reference(_)));
        bytes.push(marks.fold(0_u8, |flags, (_, bit)| flags | (1_u8 << bit)));
        for token in group {
            match token {
                Token::Literal(byte) => bytes.push(*byte),
                Token::Reference(pair) => bytes.extend(pair.to_be_bytes()),
            }
        }
    }
    bytes
}

pub(crate) fn rich_checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0_u32, |sum, byte| {
        (0..BYTE_BITS).fold(sum ^ u32::from(*byte), |held, _| {
            if held & 1 == 1 { (held >> 1) ^ CHECKSUM_POLYNOMIAL } else { held >> 1 }
        })
    })
}

pub(crate) fn framed(kind: &[u8], raw: u32, body: &[u8]) -> Tested<Vec<u8>> {
    let size = u32::try_from(body.len().saturating_add(COUNTED_HEADER))?;
    let sum = if kind == STORED { 0 } else { rich_checksum(body) };
    Ok([&size.to_le_bytes()[..], &raw.to_le_bytes(), kind, &sum.to_le_bytes(), body].concat())
}

pub(crate) fn stored(text: &[u8]) -> Tested<Vec<u8>> {
    framed(STORED, u32::try_from(text.len())?, text)
}

pub(crate) fn packed(text: &[u8]) -> Tested<Vec<u8>> {
    let tokens = [spoken(text), vec![closing(text.len())?]].concat();
    framed(PACKED, u32::try_from(text.len())?, &flagged(&tokens))
}

pub(crate) struct Msg {
    files: Vec<(String, Vec<u8>)>,
}

pub(crate) const fn time(id: u16, unix: u64) -> Fixed {
    Fixed { id, kind: TIME, value: unix.saturating_add(SECONDS_TO_1970).saturating_mul(TICKS_PER_SECOND) }
}

pub(crate) const fn number(id: u16, value: u64) -> Fixed {
    Fixed { id, kind: INTEGER, value }
}

pub(crate) fn recipient_at(at: &str, index: u32) -> String {
    format!("{at}/__recip_version1.0_#{index:08X}")
}

pub(crate) fn attachment_at(at: &str, index: u32) -> String {
    format!("{at}/__attach_version1.0_#{index:08X}")
}

pub(crate) fn embedded_at(at: &str, index: u32) -> String {
    format!("{}/__substg1.0_{ATTACHED_DATA:04X}{OBJECT:04X}", attachment_at(at, index))
}

pub(crate) fn named(name: &str) -> Attachment<'_> {
    Attachment { long: Some(name), ..Attachment::default() }
}

pub(crate) fn texts<'a>(name: &'a str, data: &'a [u8]) -> Attachment<'a> {
    Attachment { long: Some(name), data: Some(data), ..Attachment::default() }
}

pub(crate) fn level(at: &str, subject: &str) -> Msg {
    Msg::new().fixed(at, EMBEDDED_HEADER, &[]).wide(at, SUBJECT, subject)
}

pub(crate) fn chained() -> Tested<Vec<u8>> {
    let first = embedded_at("", 0);
    let second = embedded_at(&first, 0);
    let third = embedded_at(&second, 0);
    standard_msg("", TOP_HEADER)
        .attachment("", 0, &named("a"))
        .with(level(&first, "A").attachment(&first, 0, &named("b")))
        .with(level(&second, "B").attachment(&second, 0, &named("c")))
        .with(level(&third, "C"))
        .build()
}

pub(crate) fn single() -> Tested<Vec<u8>> {
    let first = embedded_at("", 0);
    standard_msg("", TOP_HEADER).attachment("", 0, &named("a")).with(level(&first, "A")).build()
}

pub(crate) fn single_damaged() -> Tested<Vec<u8>> {
    let first = embedded_at("", 0);
    standard_msg("", TOP_HEADER).attachment("", 0, &named("a")).wide(&first, SUBJECT, "No properties").build()
}

pub(crate) fn standard_msg(at: &str, header: usize) -> Msg {
    let who = Recipient { name: "Tomas Reed", smtp: "tomas@example.com", kind: Some(TO) };
    Msg::new()
        .fixed(at, header, &[time(SUBMITTED, SENT)])
        .wide(at, SUBJECT, "Harbor plan")
        .wide(at, BODY_TEXT, "Ferries leave at dawn.")
        .wide(at, SENDER_NAME, "Mara Quill")
        .wide(at, SENDER_SMTP, "mara@example.org")
        .recipient(at, 0, &who)
}

impl Msg {
    pub(crate) const fn new() -> Self {
        Self { files: Vec::new() }
    }

    pub(crate) fn with(mut self, other: Self) -> Self {
        self.files.extend(other.files);
        self
    }

    pub(crate) fn put(mut self, at: &str, name: &str, bytes: Vec<u8>) -> Self {
        self.files.push((format!("{at}/{name}"), bytes));
        self
    }

    pub(crate) fn wide(self, at: &str, id: u16, text: &str) -> Self {
        let bytes = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.put(at, &format!("__substg1.0_{id:04X}{WIDE:04X}"), bytes)
    }

    pub(crate) fn narrow(self, at: &str, id: u16, bytes: &[u8]) -> Self {
        self.put(at, &format!("__substg1.0_{id:04X}{NARROW:04X}"), bytes.to_vec())
    }

    pub(crate) fn binary(self, at: &str, id: u16, bytes: &[u8]) -> Self {
        self.put(at, &format!("__substg1.0_{id:04X}{BINARY:04X}"), bytes.to_vec())
    }

    pub(crate) fn fixed(self, at: &str, header: usize, entries: &[Fixed]) -> Self {
        let mut bytes = vec![0_u8; header];
        for entry in entries {
            bytes.extend(entry.kind.to_le_bytes());
            bytes.extend(entry.id.to_le_bytes());
            bytes.extend([0_u8; 4]);
            bytes.extend(entry.value.to_le_bytes());
        }
        self.put(at, "__properties_version1.0", bytes)
    }

    pub(crate) fn recipient(self, at: &str, index: u32, who: &Recipient<'_>) -> Self {
        let place = recipient_at(at, index);
        let named = self.wide(&place, SHOWN_NAME, who.name).wide(&place, ADDRESS_SMTP, who.smtp);
        match who.kind {
            Some(kind) => named.fixed(&place, PART_HEADER, &[number(RECIPIENT_KIND, kind)]),
            None => named,
        }
    }

    pub(crate) fn attachment(self, at: &str, index: u32, what: &Attachment<'_>) -> Self {
        let place = attachment_at(at, index);
        let texts = [(ATTACHED_LONG, what.long), (ATTACHED_SHORT, what.short), (SHOWN_NAME, what.shown)];
        let mut named = self;
        for (id, text) in texts {
            if let Some(text) = text {
                named = named.wide(&place, id, text);
            }
        }
        match what.data {
            Some(data) => named.binary(&place, ATTACHED_DATA, data),
            None => named,
        }
    }

    pub(crate) fn build(self) -> Tested<Vec<u8>> {
        let mut file = CompoundFile::create(Cursor::new(Vec::new()))?;
        for (path, bytes) in self.files {
            if let Some((parent, _)) = path.rsplit_once('/').filter(|(parent, _)| !parent.is_empty()) {
                file.create_storage_all(parent)?;
            }
            file.create_stream(&path)?.write_all(&bytes)?;
        }
        file.flush()?;
        Ok(file.into_inner().into_inner())
    }
}
