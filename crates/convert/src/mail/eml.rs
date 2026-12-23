use mail_parser::{AddressList, Charset, DateTime, HeaderName, Headers, MessageParser, MessagePart};
use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::codepage;
use crate::fault::ConvertFault;
use crate::html;
use crate::mail::letter::{Enclosed, Enclosure, Letter, Party, leaf, noted, suffixed, tell_apart};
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

const MOST_SET_NAME: usize = 45;
const MOST_SETS: usize = 8;
const MOST_EXTENSION: usize = 8;
const PAGE_RADIX: u32 = 10;
const HZ_START: &str = "hz";
const HZ_PAGE: u32 = 52936;
const PAGE_STARTS: &[&str] = &["cp", "ibm", "windows-", "x-cp"];
const PAGED_SETS: &[PagedSet] = &[
    PagedSet { label: "ks_c_5601", page: 949 },
    PagedSet { label: "euc-tw", page: 51950 },
    PagedSet { label: "x-euc-tw", page: 51950 },
];

const UNPARSED: &[UnparsedSet] = &[
    UnparsedSet { charset: Charset::Ibm866, page: 866 },
    UnparsedSet { charset: Charset::ShiftJis, page: 932 },
    UnparsedSet { charset: Charset::Gbk, page: 936 },
    UnparsedSet { charset: Charset::Big5, page: 950 },
    UnparsedSet { charset: Charset::XMacCyrillic, page: 10007 },
    UnparsedSet { charset: Charset::Iso2022Jp, page: 50220 },
    UnparsedSet { charset: Charset::Replacement, page: 50225 },
    UnparsedSet { charset: Charset::EucJp, page: 51932 },
    UnparsedSet { charset: Charset::EucKr, page: 51949 },
    UnparsedSet { charset: Charset::Gb18030, page: 54936 },
];

struct UnparsedSet {
    charset: Charset,
    page: u32,
}

struct PagedSet {
    label: &'static str,
    page: u32,
}

#[derive(Clone, Copy)]
enum Script {
    Parsed(Charset),
    Paged(u32),
    Strange,
}

struct ForeignSet {
    label: String,
    page: Option<u32>,
}

enum MailText {
    Text(String),
    Unread(String),
}

#[derive(Default)]
struct MailNotes {
    told: Vec<&'static str>,
    pieces: Vec<Piece>,
}

pub(crate) fn parse(bytes: &[u8], wanted: fn(&str) -> bool) -> Result<Letter, ConvertFault> {
    let message = MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_MESSAGE.to_owned()))?;
    let headers = message.headers();
    let mut notes = MailNotes::default();
    let subject = message.subject().unwrap_or_default();
    let mut letter = Letter {
        subject: notes.legible("subject", &unparsed(headers, HeaderName::Subject), subject).to_owned(),
        from: parties(message.from(), &unparsed(headers, HeaderName::From), &mut notes),
        to: parties(message.to(), &unparsed(headers, HeaderName::To), &mut notes),
        cc: parties(message.cc(), &unparsed(headers, HeaderName::Cc), &mut notes),
        sent: message
            .date()
            .filter(DateTime::is_valid)
            .map(|date| date.to_timestamp())
            .filter(|sent| *sent >= 0)
            .map(i64::unsigned_abs),
        ..Letter::default()
    };
    letter.enclosed = (1_usize..)
        .zip(message.attachments())
        .map(|(number, part)| enclosure(number, &part, wanted, &mut notes))
        .collect();
    tell_apart(&mut letter.enclosed);
    let body = said(message.text_body(), |label| Ok(note("text", label)))?;
    letter.body = notes.pieces.into_iter().chain(body).collect();
    Ok(letter)
}

pub(crate) fn page(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let message =
        MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_SAVED_PAGE.to_owned()))?;
    said(message.html_body(), |label| Err(ConvertFault::Refused(format!("{}: save it in UTF-8", unread(label)))))
}

fn said<'a>(
    parts: impl Iterator<Item = MessagePart<'a>>,
    unreadable: impl Fn(&str) -> Result<Piece, ConvertFault>,
) -> Result<Vec<Piece>, ConvertFault> {
    let mut blocks = Vec::new();
    for part in parts.filter(MessagePart::is_text) {
        match written(&part) {
            MailText::Unread(label) => blocks.push(unreadable(&label)?),
            MailText::Text(text) if part.is_content_type("text", "html") => blocks.extend(html::read(&text)?),
            MailText::Text(text) => blocks.extend(plain::parse(text.as_bytes())),
        }
    }
    Ok(blocks)
}

fn written(part: &MessagePart<'_>) -> MailText {
    let bytes = part.decoded().into_owned();
    let stated = part.content_type().and_then(|kind| kind.attribute("charset")).map(|label| label.trim().to_owned());
    let own = stated.filter(|label| !label.is_empty());
    let named = own.or_else(|| part.is_content_type("text", "html").then(|| declared(&bytes)).flatten());
    let Some(label) = named else { return MailText::Text(Charset::Utf8.decode_owned(bytes)) };
    match script(&label) {
        Script::Parsed(charset) => MailText::Text(charset.decode_owned(bytes)),
        Script::Paged(page) => codepage::decoded(page, &bytes).map_or(MailText::Unread(label), MailText::Text),
        Script::Strange => {
            let text = decoded(&bytes).filter(|text| !text.contains(codepage::ESCAPED));
            text.map_or(MailText::Unread(label), MailText::Text)
        }
    }
}

fn declared(bytes: &[u8]) -> Option<String> {
    if !bytes.is_ascii() && std::str::from_utf8(bytes).is_ok() {
        return None;
    }
    let wide = |label: &String| {
        matches!(script(label), Script::Parsed(Charset::Utf16 | Charset::Utf16Le | Charset::Utf16Be | Charset::Utf7))
    };
    html::charset(bytes).filter(|label| !wide(label))
}

fn script(label: &str) -> Script {
    let lower = label.to_ascii_lowercase();
    match Charset::from_label(label.as_bytes()) {
        Some(Charset::Replacement) if lower.starts_with(HZ_START) => Script::Paged(HZ_PAGE),
        Some(Charset::XUserDefined) => Script::Strange,
        Some(charset) => {
            let known = UNPARSED.iter().find(|set| set.charset == charset);
            known.map_or(Script::Parsed(charset), |set| Script::Paged(set.page))
        }
        None => match paged(&lower) {
            Some(codepage::UTF_8) => Script::Parsed(Charset::Utf8),
            Some(page) => Script::Paged(page),
            None => Script::Strange,
        },
    }
}

fn paged(label: &str) -> Option<u32> {
    let known = PAGED_SETS.iter().find(|set| set.label == label).map(|set| set.page);
    let figures = || PAGE_STARTS.iter().find_map(|start| label.strip_prefix(start)).and_then(numbered);
    known.or_else(figures).filter(|page| codepage::decoded(*page, &[]).is_some())
}

fn numbered(figures: &str) -> Option<u32> {
    figures
        .chars()
        .try_fold(0_u32, |value, figure| value.checked_mul(PAGE_RADIX)?.checked_add(figure.to_digit(PAGE_RADIX)?))
}

fn unread(label: &str) -> String {
    let shown: String = label.chars().take(MOST_SET_NAME).collect();
    format!("is written in the character set {shown}, which is not read")
}

fn note(what: &str, label: &str) -> Piece {
    noted(&format!("The {what} of this message {}: open the message in a mail program to read it", unread(label)))
}

impl MailNotes {
    fn legible<'a>(&mut self, what: &'static str, sets: &[ForeignSet], text: &'a str) -> &'a str {
        let Some(set) = sets.iter().find(|set| spoiled(set, text)) else { return text };
        if !self.told.contains(&what) {
            self.told.push(what);
            self.pieces.push(note(what, &set.label));
        }
        ""
    }
}

fn unparsed(headers: Headers<'_>, name: HeaderName<'static>) -> Vec<ForeignSet> {
    let raw = headers.get(name).map_or_default(|header| String::from_utf8_lossy(header.raw_value()).into_owned());
    labels(&raw).filter_map(foreign).take(MOST_SETS).collect()
}

fn foreign(label: &str) -> Option<ForeignSet> {
    let page = match script(label) {
        Script::Parsed(_) => return None,
        Script::Paged(page) => Some(page),
        Script::Strange => None,
    };
    Some(ForeignSet { label: label.to_owned(), page })
}

fn labels(raw: &str) -> impl Iterator<Item = &str> {
    let words = raw.split("=?").skip(1).filter_map(|word| word.split_once('?'));
    let words = words.map(|(label, _)| label.split_once('*').map_or(label, |(label, _)| label));
    let values = raw.split("*=").skip(1).filter_map(|value| value.split_once('\'')).map(|(label, _)| label);
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.' | ':');
    words.chain(values).filter(move |label| !label.is_empty() && label.chars().all(fits))
}

fn spoiled(set: &ForeignSet, text: &str) -> bool {
    let Some(page) = set.page else { return text.contains([codepage::UNKNOWN, codepage::ESCAPED]) };
    !text.is_ascii() || codepage::decoded(page, text.as_bytes()).is_none()
}

fn parties(list: Option<AddressList<'_>>, sets: &[ForeignSet], notes: &mut MailNotes) -> Vec<Party> {
    let mut party = |name: Option<&str>, address: Option<&str>| Party {
        name: notes.legible("name of a sender or recipient", sets, name.unwrap_or_default()).trim().to_owned(),
        address: address.unwrap_or_default().trim().to_owned(),
    };
    list.map_or_default(|list| list.mailboxes().map(|mailbox| party(mailbox.name(), mailbox.address())).collect())
}

fn enclosure(number: usize, part: &MessagePart<'_>, wanted: fn(&str) -> bool, notes: &mut MailNotes) -> Enclosure {
    let written = part.attachment_name().map_or_default(leaf);
    let names = [HeaderName::ContentDisposition, HeaderName::ContentType];
    let sets: Vec<ForeignSet> = names.into_iter().flat_map(|name| unparsed(part.headers(), name)).collect();
    let given = notes.legible("name of an attachment", &sets, written);
    if let Some(nested) = part.nested() {
        let stem = format!("message-{number}");
        return Enclosure {
            name: suffixed(if given.is_empty() { &stem } else { given }, EML_SUFFIX),
            held: Enclosed::Bytes(nested.raw().to_vec()),
        };
    }
    let name = match (given.is_empty(), extension(written)) {
        (false, _) => given.to_owned(),
        (true, Some(extension)) => format!("part-{number}.{extension}"),
        (true, None) => unnamed(number, part),
    };
    let held = if wanted(&name) { Enclosed::Bytes(part.decoded().into_owned()) } else { Enclosed::Unread };
    Enclosure { name, held }
}

fn extension(name: &str) -> Option<&str> {
    let (_, extension) = name.rsplit_once('.')?;
    let fits = !extension.is_empty() && extension.len() <= MOST_EXTENSION;
    (fits && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(extension)
}

fn unnamed(number: usize, part: &MessagePart<'_>) -> String {
    let known = SUBTYPES.iter().find(|named| {
        part.content_type()
            .is_some_and(|kind| kind.subtype().is_some_and(|sub| sub.eq_ignore_ascii_case(named.subtype)))
    });
    format!("part-{number}{}", known.map_or("", |named| named.extension))
}
