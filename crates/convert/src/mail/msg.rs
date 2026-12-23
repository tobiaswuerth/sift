use std::io::{self, Cursor, Read};

use cfb::CompoundFile;

use sift_proto::block::Piece;

use crate::codepage;
use crate::fault::ConvertFault;
use crate::html;
use crate::mail::letter::{Enclosed, Enclosure, Letter, Party, leaf, noted, suffixed, tell_apart};
use crate::mail::packed::unpacked;
use crate::plain;
use crate::rtf;

const SUBJECT: u16 = 0x0037;
const SUBMITTED: u16 = 0x0039;
const RECIPIENT_KIND: u16 = 0x0C15;
const SENDER_NAME: u16 = 0x0C1A;
const SENDER_ADDRESS: u16 = 0x0C1F;
const DELIVERED: u16 = 0x0E06;
const BODY_TEXT: u16 = 0x1000;
const BODY_RICH: u16 = 0x1009;
const BODY_HTML: u16 = 0x1013;
const SHOWN_NAME: u16 = 0x3001;
const ADDRESS: u16 = 0x3003;
const ATTACHED_DATA: u16 = 0x3701;
const ATTACHED_SHORT: u16 = 0x3704;
const ATTACHED_LONG: u16 = 0x3707;
const ADDRESS_SMTP: u16 = 0x39FE;
const WEB_PAGE: u16 = 0x3FDE;
const MESSAGE_LOCALE: u16 = 0x3FF1;
const MESSAGE_PAGE: u16 = 0x3FFD;
const SENDER_SMTP: u16 = 0x5D01;
const WIDE_TEXT: u16 = 0x001F;
const NARROW_TEXT: u16 = 0x001E;
const BINARY: u16 = 0x0102;
const OBJECT: u16 = 0x000D;
const WHOLE_NUMBER: u16 = 0x0003;
const TIME: u16 = 0x0040;
const PROPERTIES: &str = "__properties_version1.0";
const RECIPIENT: &str = "__recip_version1.0_#";
const ATTACHMENT: &str = "__attach_version1.0_#";
const TOP_HEADER: usize = 32;
const EMBEDDED_HEADER: usize = 24;
const PART_HEADER: usize = 8;
const ENTRY: usize = 16;
const TICKS_PER_SECOND: u64 = 10_000_000;
const SECONDS_TO_1970: u64 = 11_644_473_600;
const TO: u64 = 1;
const CC: u64 = 2;
const LOW_HALF: u64 = 0xFFFF_FFFF;
const MSG_SUFFIX: &str = ".msg";
const RICH_UNREAD: &str =
    "This message holds a rich text body that cannot be read: open it in a mail program to read it";
const NO_OUTLOOK_MESSAGE: &str = "is not an Outlook message that can be read";

#[derive(Clone, Copy, Default)]
struct MessagePages {
    strings: Option<u32>,
    web: Option<u32>,
}

impl MessagePages {
    fn narrow(self, bytes: &[u8]) -> Result<String, ConvertFault> {
        let page = self.strings.filter(|page| *page != codepage::UTF_16 || codepage::paired(bytes));
        page.map_or_else(|| Ok(codepage::guessed(bytes)), |page| paged(page, bytes))
    }

    fn page(self, bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
        html::read(self.markup(bytes)?.trim_end_matches('\0'))
    }

    fn markup(self, bytes: &[u8]) -> Result<String, ConvertFault> {
        if let Some(page) = self.web.filter(|page| *page != codepage::UTF_16) {
            return paged(page, bytes);
        }
        if codepage::paired(bytes) {
            return paged(codepage::UTF_16, bytes);
        }
        let named = self.strings.filter(|page| *page != codepage::UTF_16 && std::str::from_utf8(bytes).is_err());
        named.map_or_else(|| Ok(html::text(bytes)), |page| paged(page, bytes))
    }
}

struct Outlook<'a> {
    file: CompoundFile<Cursor<&'a [u8]>>,
    pages: MessagePages,
}

pub(crate) fn parse(bytes: &[u8], within: &str, wanted: fn(&str) -> bool) -> Result<Letter, ConvertFault> {
    let mut outlook =
        Outlook { file: readable(CompoundFile::open(Cursor::new(bytes)))?, pages: MessagePages::default() };
    let header = if within.is_empty() { TOP_HEADER } else { EMBEDDED_HEADER };
    let absent = || ConvertFault::Refused(NO_OUTLOOK_MESSAGE.to_owned());
    let properties = outlook.stream(within, PROPERTIES)?.ok_or_else(absent)?;
    let stated = |id: u16| {
        let page = fixed(&properties, header, id, WHOLE_NUMBER).map(|page| page & LOW_HALF);
        page.filter(|page| *page != 0).map(|page| u32::try_from(page).unwrap_or(u32::MAX))
    };
    let strings = stated(MESSAGE_PAGE).or_else(|| stated(MESSAGE_LOCALE).map(codepage::of_locale));
    outlook.pages = MessagePages { strings, web: stated(WEB_PAGE) };
    let sent = [SUBMITTED, DELIVERED].into_iter().find_map(|id| fixed(&properties, header, id, TIME));
    let mut letter = Letter {
        subject: outlook.text(within, SUBJECT)?,
        from: outlook.sender(within)?,
        sent: sent.and_then(|ticks| ticks.checked_div(TICKS_PER_SECOND)?.checked_sub(SECONDS_TO_1970)),
        body: outlook.body(within)?,
        ..Letter::default()
    };
    for storage in outlook.storages(within, RECIPIENT)? {
        let held = outlook.stream(&storage, PROPERTIES)?.unwrap_or_default();
        let party = outlook.party(&storage, SHOWN_NAME, &[ADDRESS_SMTP, ADDRESS])?;
        match fixed(&held, PART_HEADER, RECIPIENT_KIND, WHOLE_NUMBER).map(|kind| kind & LOW_HALF) {
            Some(CC) => letter.cc.push(party),
            Some(TO) | None => letter.to.push(party),
            Some(_) => {}
        }
    }
    for storage in outlook.storages(within, ATTACHMENT)? {
        letter.enclosed.push(outlook.enclosure(&storage, wanted)?);
    }
    tell_apart(&mut letter.enclosed);
    Ok(letter)
}

impl Outlook<'_> {
    fn stream(&mut self, storage: &str, name: &str) -> Result<Option<Vec<u8>>, ConvertFault> {
        let path = format!("{storage}/{name}");
        if !self.file.is_stream(&path) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        readable(self.file.open_stream(&path).and_then(|mut stream| stream.read_to_end(&mut bytes)))?;
        Ok(Some(bytes))
    }

    fn property(&mut self, storage: &str, id: u16, kind: u16) -> Result<Option<Vec<u8>>, ConvertFault> {
        self.stream(storage, &format!("__substg1.0_{id:04X}{kind:04X}"))
    }

    fn text(&mut self, storage: &str, id: u16) -> Result<String, ConvertFault> {
        let wide = self.property(storage, id, WIDE_TEXT)?.map(|bytes| codepage::wide(&bytes));
        let read = match (wide, self.property(storage, id, NARROW_TEXT)?) {
            (Some(text), _) => text,
            (None, Some(bytes)) => self.pages.narrow(&bytes)?,
            (None, None) => String::new(),
        };
        Ok(read.trim_end_matches('\0').trim().to_owned())
    }

    fn first(&mut self, storage: &str, ids: &[u16], fits: fn(&str) -> bool) -> Result<String, ConvertFault> {
        for id in ids {
            let text = self.text(storage, *id)?;
            if fits(&text) {
                return Ok(text);
            }
        }
        Ok(String::new())
    }

    fn party(&mut self, storage: &str, name: u16, addresses: &[u16]) -> Result<Party, ConvertFault> {
        let address = self.first(storage, addresses, |text| text.contains('@'))?;
        Ok(Party { name: self.text(storage, name)?, address })
    }

    fn sender(&mut self, storage: &str) -> Result<Vec<Party>, ConvertFault> {
        let party = self.party(storage, SENDER_NAME, &[SENDER_SMTP, SENDER_ADDRESS])?;
        Ok(if party.name.is_empty() && party.address.is_empty() { Vec::new() } else { vec![party] })
    }

    fn body(&mut self, storage: &str) -> Result<Vec<Piece>, ConvertFault> {
        let text = self.text(storage, BODY_TEXT)?;
        if !text.is_empty() {
            return Ok(plain::parse(text.as_bytes()));
        }
        let web = self.web(storage);
        if web.as_ref().is_ok_and(|web| web.as_ref().is_some_and(|pieces| !pieces.is_empty())) {
            return web.map(Option::unwrap_or_default);
        }
        let rich = self.property(storage, BODY_RICH, BINARY)?.filter(|packed| !packed.is_empty());
        let Some(packed) = rich else { return web.map(Option::unwrap_or_default) };
        match unpacked(&packed).and_then(|raw| rtf::parse(&raw)) {
            Ok(pieces) if pieces.is_empty() => web.map(Option::unwrap_or_default),
            Ok(pieces) => Ok(pieces),
            Err(fault) => web?.map(|_wordless| vec![noted(RICH_UNREAD)]).ok_or(fault),
        }
    }

    fn web(&mut self, storage: &str) -> Result<Option<Vec<Piece>>, ConvertFault> {
        if let Some(wide) = self.property(storage, BODY_HTML, WIDE_TEXT)? {
            return html::read(codepage::wide(&wide).trim_end_matches('\0')).map(Some);
        }
        let binary = self.property(storage, BODY_HTML, BINARY)?;
        let narrow = self.property(storage, BODY_HTML, NARROW_TEXT)?;
        binary.or(narrow).map(|bytes| self.pages.page(&bytes)).transpose()
    }

    fn storages(&self, within: &str, prefix: &str) -> Result<Vec<String>, ConvertFault> {
        let root = if within.is_empty() { "/" } else { within };
        let entries = readable(self.file.read_storage(root))?;
        let mut found: Vec<String> = entries
            .filter(|entry| entry.is_storage() && entry.name().starts_with(prefix))
            .map(|entry| format!("{within}/{}", entry.name()))
            .collect();
        found.sort_unstable();
        Ok(found)
    }

    fn enclosure(&mut self, storage: &str, wanted: fn(&str) -> bool) -> Result<Enclosure, ConvertFault> {
        let named = self.first(storage, &[ATTACHED_LONG, ATTACHED_SHORT, SHOWN_NAME], |text| !leaf(text).is_empty())?;
        let name = leaf(&named).to_owned();
        let embedded = format!("{storage}/__substg1.0_{ATTACHED_DATA:04X}{OBJECT:04X}");
        if self.file.is_storage(&embedded) {
            return Ok(Enclosure { name: suffixed(&name, MSG_SUFFIX), held: Enclosed::Message(embedded) });
        }
        let bytes = if wanted(&name) { self.property(storage, ATTACHED_DATA, BINARY)? } else { None };
        Ok(Enclosure { name, held: bytes.map_or(Enclosed::Unread, Enclosed::Bytes) })
    }
}

fn readable<T>(read: io::Result<T>) -> Result<T, ConvertFault> {
    read.map_err(|error| ConvertFault::Refused(format!("{NO_OUTLOOK_MESSAGE}: {error}")))
}

fn paged(page: u32, bytes: &[u8]) -> Result<String, ConvertFault> {
    codepage::decoded(page, bytes).ok_or_else(|| ConvertFault::Refused(codepage::unread(page)))
}

fn fixed(properties: &[u8], header: usize, id: u16, kind: u16) -> Option<u64> {
    let tag: Vec<u8> = kind.to_le_bytes().into_iter().chain(id.to_le_bytes()).collect();
    let entries = properties.get(header..)?.as_chunks::<ENTRY>().0;
    entries.iter().find(|entry| entry.starts_with(&tag))?.last_chunk::<8>().map(|value| u64::from_le_bytes(*value))
}
