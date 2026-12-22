use mail_parser::{AddressList, DateTime, MessageParser, MessagePart};
use sift_proto::block::Piece;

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
    for part in message.text_body() {
        let Some(text) = part.text() else { continue };
        if part.is_content_type("text", "html") {
            letter.body.extend(html::read(&text)?);
        } else {
            letter.body.extend(plain::parse(text.as_bytes()));
        }
    }
    letter.enclosed =
        (1_usize..).zip(message.attachments()).map(|(number, part)| enclosure(number, &part, wanted)).collect();
    tell_apart(&mut letter.enclosed);
    Ok(letter)
}

pub(crate) fn page(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let message =
        MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_SAVED_PAGE.to_owned()))?;
    let mut blocks = Vec::new();
    for part in message.html_body() {
        let Some(text) = part.text() else { continue };
        if part.is_content_type("text", "html") {
            blocks.extend(html::read(&text)?);
        } else {
            blocks.extend(plain::parse(text.as_bytes()));
        }
    }
    Ok(blocks)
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
