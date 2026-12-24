use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

use mail_parser::{AddressList, Charset, DateTime, HeaderName, Headers, Message, MessageParser, MessagePart};
use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::calendar::SECONDS_TO_1970;
use crate::codepage::{self, UnreadSet};
use crate::fault::ConvertFault;
use crate::html;
use crate::mail::letter::{Enclosed, Enclosure, Letter, Party, extension, leaf, suffixed, tell_apart};
use crate::mail::notes::{FILE_NAME, MailNotes, PARTY_NAME, SUBJECT_LINE, broken_note, unread_note};
use crate::mail::shown::{EnclosureRules, ShownParts, large_or_unread};
use crate::plain;

const NO_MESSAGE: &str = "is not a message that can be read";
const NO_SAVED_PAGE: &str = "is not a saved web page that can be read";
const EML_SUFFIX: &str = ".eml";
const SUBTYPES: &[Named] = &[
    Named { subtype: "pdf", extension: ".pdf" },
    Named { subtype: "html", extension: ".html" },
    Named { subtype: "plain", extension: ".txt" },
    Named { subtype: "zip", extension: ".zip" },
    Named { subtype: "png", extension: ".png" },
    Named { subtype: "jpeg", extension: ".jpg" },
    Named { subtype: "gif", extension: ".gif" },
    Named { subtype: "webp", extension: ".webp" },
    Named { subtype: "tiff", extension: ".tif" },
    Named { subtype: "bmp", extension: ".bmp" },
];

struct Named {
    subtype: &'static str,
    extension: &'static str,
}

const UNPARSED: &[Charset] = &[Charset::Replacement, Charset::XUserDefined];
const WORD_OPENS: &str = "=?";
const WORD_CLOSES: &str = "?=";
const WORD_MARKS: usize = 2;
const MOST_LOOKALIKES: usize = 64;
const ESCAPED: char = '\u{1b}';
const WRITER_DEFINED: RangeInclusive<char> = '\u{f780}'..='\u{f7ff}';

#[derive(Clone, Copy)]
enum Script {
    Parsed(Charset),
    Paged(u32),
    Strange,
}

struct ForeignWords {
    label: String,
    lookalikes: Vec<String>,
}

#[derive(Default)]
struct Spoken {
    pieces: Vec<Piece>,
    worded: bool,
}

struct BodyRead {
    pieces: Vec<Piece>,
    of_others: bool,
}

pub(crate) fn parse(bytes: &[u8], wanted: fn(&str) -> bool) -> Result<Letter, ConvertFault> {
    let message = MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_MESSAGE.to_owned()))?;
    let headers = message.headers();
    let mut notes = MailNotes::default();
    let subject = legible(message.subject().unwrap_or_default(), foreign(headers, HeaderName::Subject).as_ref());
    let mut letter = Letter {
        subject: notes.legible(SUBJECT_LINE, subject),
        from: parties(message.from(), foreign(headers, HeaderName::From).as_ref(), &mut notes),
        to: parties(message.to(), foreign(headers, HeaderName::To).as_ref(), &mut notes),
        cc: parties(message.cc(), foreign(headers, HeaderName::Cc).as_ref(), &mut notes),
        bcc: parties(message.bcc(), foreign(headers, HeaderName::Bcc).as_ref(), &mut notes),
        sent: message
            .date()
            .filter(DateTime::is_valid)
            .and_then(|date| u64::try_from(date.to_timestamp()).map_or(None, |sent| sent.checked_add(SECONDS_TO_1970))),
        ..Letter::default()
    };
    let wanted = EnclosureRules { read: wanted, shown: &shown(&message) };
    let BodyRead { pieces, of_others } = match body(&message) {
        Err(fault) if enclosures(&message).next().is_some() => {
            BodyRead { pieces: vec![broken_note(&fault)], of_others: false }
        }
        read => read?,
    };
    let listed = enclosures(&message).filter(|part| !(of_others && is_other_text(part)));
    letter.enclosed =
        (1_usize..).zip(listed).map(|(number, part)| enclosure(number, &part, &wanted, &mut notes)).collect();
    tell_apart(&mut letter.enclosed);
    letter.body = notes.finish().into_iter().chain(pieces).collect();
    Ok(letter)
}

fn body(message: &Message<'_>) -> Result<BodyRead, ConvertFault> {
    let others = message.attachments().filter(is_other_text).collect();
    let mut told = Vec::new();
    for (form, of_others) in
        [(message.text_body().collect(), false), (message.html_body().collect(), false), (others, true)]
    {
        let form: Vec<MessagePart<'_>> = form;
        let Spoken { pieces, worded } = said(form.into_iter(), |set| Ok(unread_note("text", set)))?;
        if worded {
            return Ok(BodyRead { pieces, of_others });
        }
        told = if told.is_empty() { pieces } else { told };
    }
    Ok(BodyRead { pieces: told, of_others: false })
}

fn is_other_text(part: &MessagePart<'_>) -> bool {
    let known = ["plain", "html"].iter().any(|kind| part.is_content_type("text", kind));
    part.is_text() && !known && part.attachment_name().is_none() && !is_attached(part)
}

fn is_attached(part: &MessagePart<'_>) -> bool {
    part.content_disposition().is_some_and(|disposition| disposition.is_attachment())
}

fn enclosures<'m>(message: &'m Message<'m>) -> impl Iterator<Item = MessagePart<'m>> {
    let media = message.text_body().chain(message.html_body()).filter(|part| !part.is_text());
    let parts: BTreeMap<_, _> = message.attachments().chain(media).map(|part| (part.id(), part)).collect();
    parts.into_values()
}

pub(crate) fn page(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let message =
        MessageParser::default().parse(bytes).ok_or_else(|| ConvertFault::Refused(NO_SAVED_PAGE.to_owned()))?;
    said(message.html_body(), |set| Err(html::unsaved(set))).map(|said| said.pieces)
}

fn said<'a>(
    parts: impl Iterator<Item = MessagePart<'a>>,
    unreadable: impl Fn(&UnreadSet) -> Result<Piece, ConvertFault>,
) -> Result<Spoken, ConvertFault> {
    let mut spoken = Spoken::default();
    for part in parts.filter(MessagePart::is_text) {
        let read = match written(&part) {
            Err(set) => {
                spoken.pieces.push(unreadable(&set)?);
                continue;
            }
            Ok(text) if part.is_content_type("text", "html") => html::read(&text)?,
            Ok(text) => plain::parse(&text),
        };
        spoken.worded = spoken.worded || !read.is_empty();
        spoken.pieces.extend(read);
    }
    Ok(spoken)
}

fn written(part: &MessagePart<'_>) -> Result<String, UnreadSet> {
    let bytes = part.decoded().into_owned();
    let stated = part.content_type().and_then(|kind| kind.attribute("charset")).map(|label| label.trim().to_owned());
    let own = stated.filter(|label| !label.is_empty());
    let named = own.or_else(|| part.is_content_type("text", "html").then(|| declared(&bytes)).flatten());
    let Some(label) = named else { return Ok(codepage::unstated(&bytes)) };
    let read = match script(&label) {
        Script::Parsed(Charset::Utf8) => Some(codepage::utf8(&bytes)),
        Script::Parsed(Charset::Iso2022Jp) => codepage::decoded(codepage::MAIL_JAPANESE, &bytes),
        Script::Parsed(charset) => Some(charset.decode_owned(bytes)),
        Script::Paged(page) => codepage::decoded(page, &bytes),
        Script::Strange => decoded(&bytes).filter(|text| !text.contains(ESCAPED)),
    };
    read.ok_or(UnreadSet::Label(label))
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
    let known = Charset::from_label(label.as_bytes()).filter(|charset| !UNPARSED.contains(charset));
    match (known, codepage::of_label(label)) {
        (Some(charset), _) => Script::Parsed(charset),
        (None, Some(codepage::UTF_8)) => Script::Parsed(Charset::Utf8),
        (None, Some(page)) => Script::Paged(page),
        (None, None) => Script::Strange,
    }
}

fn foreign(headers: Headers<'_>, name: HeaderName<'static>) -> Option<ForeignWords> {
    let raw = headers.get(name).map_or_default(|header| String::from_utf8_lossy(header.raw_value()).into_owned());
    let label = labels(&raw).find(|label| !matches!(script(label), Script::Parsed(_)))?;
    Some(ForeignWords { label: label.to_owned(), lookalikes: lookalikes(&raw) })
}

fn lookalikes(raw: &str) -> Vec<String> {
    let paged = |word: &&str| labels(word).any(|label| matches!(script(label), Script::Paged(_)));
    let runs = coded_runs(raw);
    let runs = runs.iter().filter_map(|run| raw.get(run.clone())).filter(paged);
    runs.filter_map(taken_alone).filter(|text| !text.is_ascii()).take(MOST_LOOKALIKES).collect()
}

fn coded_runs(raw: &str) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (start, _) in raw.match_indices(WORD_OPENS) {
        if runs.last().is_some_and(|run| start < run.end) {
            continue;
        }
        let Some(end) = coded_end(raw, start) else { break };
        match runs.last_mut() {
            Some(run) if raw.get(run.end..start).is_some_and(|gap| gap.trim().is_empty()) => run.end = end,
            _ => runs.push(start..end),
        }
    }
    runs
}

fn coded_end(raw: &str, start: usize) -> Option<usize> {
    let (last, mark) = raw.get(start..)?.match_indices('?').nth(WORD_MARKS)?;
    let text = start.checked_add(last)?.checked_add(mark.len())?;
    let length = raw.get(text..)?.find(WORD_CLOSES)?;
    text.checked_add(length)?.checked_add(WORD_CLOSES.len())
}

fn whole(text: &str, words: &str) -> bool {
    let apart = |letter: Option<char>| letter.is_none_or(|letter| !letter.is_alphanumeric());
    text.match_indices(words).any(|(at, _)| {
        let around = text.split_at_checked(at).map(|(ahead, from)| (ahead, from.strip_prefix(words)));
        around.is_some_and(|(ahead, behind)| {
            apart(ahead.chars().next_back()) && apart(behind.and_then(|behind| behind.chars().next()))
        })
    })
}

fn taken_alone(run: &str) -> Option<String> {
    let line = format!("Subject: {run}\r\n\r\n");
    MessageParser::default().parse(line.as_bytes())?.subject().map(|text| text.trim().to_owned())
}

fn labels(raw: &str) -> impl Iterator<Item = &str> {
    let words = raw.split(WORD_OPENS).skip(1).filter_map(|word| word.split_once('?'));
    let words = words.map(|(label, _)| label.split_once('*').map_or(label, |(label, _)| label));
    let values = raw.split("*=").skip(1).filter_map(|value| value.split_once('\'')).map(|(label, _)| label);
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.' | ':');
    words.chain(values).filter(move |label| !label.is_empty() && label.chars().all(fits))
}

fn legible(text: &str, foreign: Option<&ForeignWords>) -> Result<String, UnreadSet> {
    let strange = |letter: char| matches!(letter, codepage::UNKNOWN | ESCAPED) || WRITER_DEFINED.contains(&letter);
    let taken = |words: &ForeignWords| words.lookalikes.iter().any(|lookalike| whole(text, lookalike));
    let spoiled = foreign.filter(|words| text.contains(strange) || taken(words));
    spoiled.map_or_else(|| Ok(text.to_owned()), |words| Err(UnreadSet::Label(words.label.clone())))
}

fn parties(list: Option<AddressList<'_>>, foreign: Option<&ForeignWords>, notes: &mut MailNotes) -> Vec<Party> {
    let mut party = |name: Option<&str>, address: Option<&str>| Party {
        name: notes.legible(PARTY_NAME, legible(name.unwrap_or_default(), foreign)).trim().to_owned(),
        address: address.unwrap_or_default().trim().to_owned(),
    };
    list.map_or_default(|list| list.mailboxes().map(|mailbox| party(mailbox.name(), mailbox.address())).collect())
}

fn enclosure(number: usize, part: &MessagePart<'_>, wanted: &EnclosureRules<'_>, notes: &mut MailNotes) -> Enclosure {
    let written = part.attachment_name().map_or_default(leaf);
    let names = [HeaderName::ContentDisposition, HeaderName::ContentType];
    let mut coded = names.into_iter().find_map(|name| foreign(part.headers(), name));
    if let Some(words) = coded.as_mut().filter(|words| matches!(script(&words.label), Script::Paged(_))) {
        words.lookalikes.extend((!written.is_ascii()).then(|| written.to_owned()));
    }
    let given = notes.legible(FILE_NAME, legible(written, coded.as_ref()));
    if let Some(nested) = part.nested() {
        let stem = format!("message-{number}");
        return Enclosure {
            name: suffixed(if given.is_empty() { &stem } else { &given }, EML_SUFFIX),
            held: Enclosed::Bytes(nested.raw().to_vec()),
        };
    }
    let name = match (given.is_empty(), extension(written)) {
        (false, _) => given,
        (true, Some(extension)) => format!("part-{number}.{extension}"),
        (true, None) => unnamed(number, part),
    };
    if !(wanted.read)(&name) {
        return Enclosure { name, held: Enclosed::Unread };
    }
    let bytes = part.decoded().into_owned();
    let shown = !is_attached(part) && part.content_id().is_some_and(|id| wanted.shown.names(id));
    Enclosure { name, held: if shown { large_or_unread(bytes) } else { Enclosed::Bytes(bytes) } }
}

fn shown(message: &Message<'_>) -> ShownParts {
    let mut shown = ShownParts::default();
    if message.attachments().any(|part| part.content_id().is_some()) {
        for page in message.html_body() {
            shown.add(&String::from_utf8_lossy(&page.decoded()));
        }
    }
    shown
}

fn unnamed(number: usize, part: &MessagePart<'_>) -> String {
    let known = SUBTYPES.iter().find(|named| {
        part.content_type()
            .is_some_and(|kind| kind.subtype().is_some_and(|sub| sub.eq_ignore_ascii_case(named.subtype)))
    });
    format!("part-{number}{}", known.map_or("", |named| named.extension))
}
