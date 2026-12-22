use mail_parser::{AddressList, DateTime, MessageParser, MessagePart};
use sift_proto::block::Piece;

use crate::codepage;
use crate::fault::ConvertFault;
use crate::html;
use crate::mail::letter::{Enclosed, Enclosure, Letter, Party, leaf, suffixed, tell_apart};
use crate::plain;

const NO_MESSAGE: &str = "is not a message that can be read";
const NO_SAVED_PAGE: &str = "is not a saved web page that can be read";
const EML_SUFFIX: &str = ".eml";
const SUBTYPES: &[Named] = &[
    Named { subtype: "pdf", extension: ".pdf" },
    Named { subtype: "html", extension: ".html" },
    Named { subtype: "plain", extension: ".txt" },
    Named { subtype: "zip", extension: ".zip" },
];

struct Named {
    subtype: &'static str,
    extension: &'static str,
}

const ESCAPE: u8 = 0x1B;
const WIDE_CHARSETS: &[WideCharset] = &[
    WideCharset { label: "gb2312", page: 936 },
    WideCharset { label: "gbk", page: 936 },
    WideCharset { label: "gb18030", page: 54936 },
    WideCharset { label: "big5", page: 950 },
    WideCharset { label: "big5-hkscs", page: 950 },
    WideCharset { label: "shift_jis", page: 932 },
    WideCharset { label: "shift-jis", page: 932 },
    WideCharset { label: "sjis", page: 932 },
    WideCharset { label: "windows-31j", page: 932 },
    WideCharset { label: "euc-jp", page: 51932 },
    WideCharset { label: "iso-2022-jp", page: 50220 },
    WideCharset { label: "euc-kr", page: 51949 },
    WideCharset { label: "ks_c_5601-1987", page: 949 },
    WideCharset { label: "windows-949", page: 949 },
    WideCharset { label: "iso-2022-kr", page: 50225 },
];

struct WideCharset {
    label: &'static str,
    page: u32,
}

pub(crate) fn parse(bytes: &[u8], wanted: fn(&str) -> bool) -> Result<Letter, ConvertFault> {
    let message = MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_MESSAGE.to_owned()))?;
    let mut letter = Letter {
        subject: message.subject().unwrap_or_default().to_owned(),
        from: parties(message.from()),
        to: parties(message.to()),
        cc: parties(message.cc()),
        sent: message
            .date()
            .filter(DateTime::is_valid)
            .map(|date| date.to_timestamp())
            .filter(|sent| *sent >= 0)
            .map(i64::unsigned_abs),
        ..Letter::default()
    };
    letter.body = said(message.text_body())?;
    letter.enclosed =
        (1_usize..).zip(message.attachments()).map(|(number, part)| enclosure(number, &part, wanted)).collect();
    tell_apart(&mut letter.enclosed);
    Ok(letter)
}

pub(crate) fn page(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let message =
        MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_SAVED_PAGE.to_owned()))?;
    said(message.html_body())
}

fn said<'a>(parts: impl Iterator<Item = MessagePart<'a>>) -> Result<Vec<Piece>, ConvertFault> {
    let mut blocks = Vec::new();
    for part in parts {
        let Some(text) = part.text() else { continue };
        legible(&part, &text)?;
        if part.is_content_type("text", "html") {
            blocks.extend(html::read(&text)?);
        } else {
            blocks.extend(plain::parse(text.as_bytes()));
        }
    }
    Ok(blocks)
}

fn legible(part: &MessagePart<'_>, text: &str) -> Result<(), ConvertFault> {
    let written = part.content_type().and_then(|kind| kind.attribute("charset")).unwrap_or_default();
    let unread = WIDE_CHARSETS.iter().find(|wide| wide.label.eq_ignore_ascii_case(written.trim()));
    let plain = text.bytes().all(|byte| byte.is_ascii() && byte != ESCAPE);
    unread.filter(|_| !plain).map_or(Ok(()), |wide| Err(ConvertFault::Refused(codepage::unread(wide.page))))
}

fn parties(list: Option<AddressList<'_>>) -> Vec<Party> {
    let party = |name: Option<&str>, address: Option<&str>| Party {
        name: name.unwrap_or_default().trim().to_owned(),
        address: address.unwrap_or_default().trim().to_owned(),
    };
    list.map_or_default(|list| list.mailboxes().map(|mailbox| party(mailbox.name(), mailbox.address())).collect())
}

fn enclosure(number: usize, part: &MessagePart<'_>, wanted: fn(&str) -> bool) -> Enclosure {
    let given = part.attachment_name().map(leaf).filter(|name| !name.is_empty());
    if let Some(nested) = part.nested() {
        let name = given.map_or_else(|| format!("message-{number}{EML_SUFFIX}"), |name| suffixed(name, EML_SUFFIX));
        return Enclosure { name, held: Enclosed::Bytes(nested.raw().to_vec()) };
    }
    let name = given.map_or_else(|| unnamed(number, part), str::to_owned);
    let held = if wanted(&name) { Enclosed::Bytes(part.decoded().into_owned()) } else { Enclosed::Unread };
    Enclosure { name, held }
}

fn unnamed(number: usize, part: &MessagePart<'_>) -> String {
    let known = SUBTYPES.iter().find(|named| {
        part.content_type()
            .is_some_and(|kind| kind.subtype().is_some_and(|sub| sub.eq_ignore_ascii_case(named.subtype)))
    });
    format!("part-{number}{}", known.map_or("", |named| named.extension))
}
