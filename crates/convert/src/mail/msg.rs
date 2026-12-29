use std::io::{self, Cursor, Read};

use cfb::CompoundFile;

use sift_proto::block::Piece;

use crate::calendar::{SECONDS_TO_1970, from_1601};
use crate::codepage::{self, UnreadSet};
use crate::fault::ConvertFault;
use crate::html;
use crate::mail::bodies::{BodyForm, BodySearch};
use crate::mail::items::{self, DetailText, ItemDetail, ItemSource, StoredForm, TIME, WHOLE_NUMBER, YES_OR_NO};
use crate::mail::letter::{
    Enclosed, Enclosure, Letter, LetterDetail, Party, dated, extension, leaf, suffixed, tell_apart,
};
use crate::mail::message_pages::MessagePages;
use crate::mail::named::{NamedIds, NamedProperty};
use crate::mail::notes::{
    FILE_NAME, ITEM_DETAIL, ITEM_WHOLE, MailNotes, PARTY_ADDRESS, PARTY_NAME, PICTURES_SHOWN, SUBJECT_LINE, broken_note,
};
use crate::mail::packed::unpacked;
use crate::mail::shown::{EnclosureRules, ShownParts, large_or_unread};
use crate::mail::signed::{is_signed, opened};
use crate::mail::zone::ItemZone;
use crate::plain;
use crate::rtf::{self, RichText};

const MESSAGE_CLASS: u16 = 0x001A;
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
const CONTENT_ID: u16 = 0x3712;
const ATTACHMENT_FLAGS: u16 = 0x3714;
const ADDRESS_SMTP: u16 = 0x39FE;
const WEB_PAGE: u16 = 0x3FDE;
const MESSAGE_LOCALE: u16 = 0x3FF1;
const MESSAGE_PAGE: u16 = 0x3FFD;
const SENDER_SMTP: u16 = 0x5D01;
const ATTACHMENT_HIDDEN: u16 = 0x7FFE;
const WIDE_TEXT: u16 = 0x001F;
const NARROW_TEXT: u16 = 0x001E;
const BINARY: u16 = 0x0102;
const OBJECT: u16 = 0x000D;
const PROPERTIES: &str = "__properties_version1.0";
const RECIPIENT: &str = "__recip_version1.0_#";
const ATTACHMENT: &str = "__attach_version1.0_#";
const TOP_HEADER: usize = 32;
const EMBEDDED_HEADER: usize = 24;
const PART_HEADER: usize = 8;
const ENTRY: usize = 16;
const NAMED_STORAGE: &str = "/__nameid_version1.0";
const NAMED_SETS: &str = "__substg1.0_00020102";
const NAMED_ENTRIES: &str = "__substg1.0_00030102";
const TO: u64 = 1;
const CC: u64 = 2;
const BCC: u64 = 3;
const KIND_BITS: u64 = 0xF;
const LOW_HALF: u64 = 0xFFFF_FFFF;
const RENDERED_IN_BODY: u64 = 4;
const HIDDEN_MARK: u64 = 1;
const MSG_SUFFIX: &str = ".msg";
const NO_OUTLOOK_MESSAGE: &str = "is not an Outlook message that can be read";

struct OutlookFile<'a> {
    file: CompoundFile<Cursor<&'a [u8]>>,
}

struct Outlook<'a> {
    held: OutlookFile<'a>,
    pages: MessagePages,
    notes: MailNotes,
}

struct OutlookItem<'r, 'a> {
    outlook: &'r mut Outlook<'a>,
    names: NamedIds,
    within: &'r str,
    fixed: &'r [u8],
}

pub(crate) fn parse(bytes: &[u8], within: &str, wanted: fn(&str) -> bool) -> Result<Letter, ConvertFault> {
    let mut held = OutlookFile { file: readable(CompoundFile::open(Cursor::new(bytes)))? };
    let header = if within.is_empty() { TOP_HEADER } else { EMBEDDED_HEADER };
    let absent = || ConvertFault::Refused(NO_OUTLOOK_MESSAGE.to_owned());
    let properties = held.stream(within, PROPERTIES)?.ok_or_else(absent)?;
    let stated = |id: u16| {
        let page = fixed(&properties, header, id, WHOLE_NUMBER).map(|page| page & LOW_HALF);
        page.filter(|page| *page != 0).map(|page| u32::try_from(page).unwrap_or(u32::MAX))
    };
    let strings = stated(MESSAGE_PAGE).or_else(|| stated(MESSAGE_LOCALE).map(codepage::of_locale));
    let pages = MessagePages { strings, web: stated(WEB_PAGE) };
    let sent = [SUBMITTED, DELIVERED].into_iter().find_map(|id| fixed(&properties, header, id, TIME));
    let mut outlook = Outlook { held, pages, notes: MailNotes::default() };
    let subject = outlook.text(within, SUBJECT)?;
    let mut letter = Letter {
        subject: outlook.notes.legible(SUBJECT_LINE, subject),
        from: outlook.sender(within)?,
        sent: sent.and_then(from_1601).filter(|sent| *sent >= SECONDS_TO_1970),
        ..Letter::default()
    };
    for storage in outlook.held.storages(within, RECIPIENT)? {
        let recipient = outlook.held.stream(&storage, PROPERTIES)?.unwrap_or_default();
        let party = outlook.party(&storage, SHOWN_NAME, &[ADDRESS_SMTP, ADDRESS])?;
        match fixed(&recipient, PART_HEADER, RECIPIENT_KIND, WHOLE_NUMBER).map(|kind| kind & KIND_BITS) {
            Some(CC) => letter.cc.push(party),
            Some(BCC) => letter.bcc.push(party),
            Some(TO) | None => letter.to.push(party),
            Some(_) => {}
        }
    }
    let attachments = outlook.held.storages(within, ATTACHMENT)?;
    let shown = shown_beside(&attachments, &mut outlook, within);
    let wanted = EnclosureRules { read: wanted, shown: &shown };
    for (number, storage) in (1_usize..).zip(&attachments) {
        letter.enclosed.push(outlook.enclosure(number, storage, &wanted)?);
    }
    tell_apart(&mut letter.enclosed);
    let entries = properties.get(header..).unwrap_or_default();
    let item = OutlookItem { outlook: &mut outlook, names: NamedIds::default(), within, fixed: entries };
    letter.details = item.read();
    let body = outlook.body(within);
    let unsaid = !body.as_ref().is_ok_and(|body| !body.is_empty());
    let body = body_beside(&attachments, body)?;
    let class = outlook.text(within, MESSAGE_CLASS)?.unwrap_or_default();
    let sealed = attachments.first().filter(|_| unsaid && is_signed(&class));
    let sealed = sealed.map_or(Ok(None), |storage| outlook.held.property(storage, ATTACHED_DATA, BINARY))?;
    letter.body = outlook.notes.finish().into_iter().chain(body).collect();
    Ok(match sealed {
        Some(sealed) => opened(letter, &sealed, wanted.read),
        None => letter,
    })
}

fn shown_beside(attachments: &[String], outlook: &mut Outlook<'_>, within: &str) -> ShownParts {
    if attachments.is_empty() {
        return ShownParts::default();
    }
    let shown = outlook.held.shown(within);
    outlook.notes.kept(PICTURES_SHOWN, shown)
}

fn body_beside(attachments: &[String], body: Result<Vec<Piece>, ConvertFault>) -> Result<Vec<Piece>, ConvertFault> {
    body.or_else(|fault| if attachments.is_empty() { Err(fault) } else { Ok(vec![broken_note(&fault)]) })
}

impl OutlookItem<'_, '_> {
    fn read(mut self) -> Vec<LetterDetail> {
        let class = self.outlook.text(self.within, MESSAGE_CLASS);
        let wanted = class.map(|class| class.map_or(&[][..], |class| items::details(&class)));
        let wanted = self.outlook.notes.kept(ITEM_WHOLE, wanted);
        if wanted.is_empty() {
            return Vec::new();
        }
        let names = self.outlook.held.names();
        self.names = self.outlook.notes.kept(ITEM_WHOLE, names);
        let mut details = Vec::new();
        for ItemDetail { field, label, source } in wanted {
            let read = self.value(*source);
            let DetailText { text: value, in_utc } = self.outlook.notes.kept(ITEM_WHOLE, read);
            if !value.is_empty() {
                details.push(LetterDetail { field, label, value, in_utc });
            }
        }
        details
    }

    fn value(&mut self, source: ItemSource) -> Result<DetailText, ConvertFault> {
        let worded: fn(&str) -> bool = |text| !text.is_empty();
        let read = match source {
            ItemSource::Moment { time, zone } => return Ok(self.moment(time, zone)),
            ItemSource::Stored { property, form } => return Ok(self.stored(property, form)),
            ItemSource::Own(id) => self.outlook.first(self.within, &[id], worded)?,
            ItemSource::Named(property) => self.outlook.first(self.within, &self.names.ids(&[property]), worded)?,
            ItemSource::Mailbox { address, shown } => {
                self.outlook.first(self.within, &self.names.ids(&[address, shown]), |text| text.contains('@'))?
            }
        };
        let text = self.outlook.notes.legible(ITEM_DETAIL, read);
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        Ok(DetailText { text: lines.join(", "), in_utc: false })
    }

    fn stored(&self, property: NamedProperty, form: StoredForm) -> DetailText {
        let value = self.names.ids(&[property]).into_iter().find_map(|id| fixed(self.fixed, 0, id, form.kind()));
        DetailText { text: value.and_then(|value| form.told(value)).unwrap_or_default(), in_utc: false }
    }

    fn moment(&mut self, time: NamedProperty, zone: NamedProperty) -> DetailText {
        let ticks = self.names.ids(&[time]).into_iter().find_map(|id| fixed(self.fixed, 0, id, TIME));
        let Some(seconds) = ticks.and_then(from_1601) else { return DetailText::default() };
        let mut local = None;
        for id in self.names.ids(&[zone]) {
            let definition = self.outlook.held.property(self.within, id, BINARY);
            let definition = self.outlook.notes.kept(ITEM_WHOLE, definition).unwrap_or_default();
            local = ItemZone::read(&definition).and_then(|rules| rules.local(seconds));
        }
        DetailText { text: dated(local.unwrap_or(seconds)).unwrap_or_default(), in_utc: local.is_none() }
    }
}

impl OutlookFile<'_> {
    fn names(&mut self) -> Result<NamedIds, ConvertFault> {
        let sets = self.stream(NAMED_STORAGE, NAMED_SETS)?.unwrap_or_default();
        Ok(NamedIds { sets, entries: self.stream(NAMED_STORAGE, NAMED_ENTRIES)?.unwrap_or_default() })
    }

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

    fn shown(&mut self, within: &str) -> Result<ShownParts, ConvertFault> {
        let mut shown = ShownParts::default();
        for kind in [WIDE_TEXT, BINARY, NARROW_TEXT] {
            let page = self.property(within, BODY_HTML, kind)?.unwrap_or_default();
            if kind == WIDE_TEXT || codepage::paired(&page) {
                shown.add(&codepage::wide(&page));
            } else {
                shown.add(&String::from_utf8_lossy(&page));
            }
        }
        Ok(shown)
    }

    fn ending(&mut self, storage: &str) -> Result<String, ConvertFault> {
        let written = self.property(storage, ATTACHED_LONG, NARROW_TEXT)?.unwrap_or_default();
        Ok(extension(&codepage::western(&written)).map_or_default(|extension| format!(".{extension}")))
    }
}

impl Outlook<'_> {
    fn text(&mut self, storage: &str, id: u16) -> Result<Result<String, UnreadSet>, ConvertFault> {
        let wide = self.held.property(storage, id, WIDE_TEXT)?.map(|bytes| codepage::wide(&bytes));
        let read = match (wide, self.held.property(storage, id, NARROW_TEXT)?) {
            (Some(text), _) => Ok(text),
            (None, Some(bytes)) => self.pages.narrow(&bytes),
            (None, None) => Ok(String::new()),
        };
        Ok(read.map(|text| text.trim_end_matches('\0').trim().to_owned()))
    }

    fn first(
        &mut self,
        storage: &str,
        ids: &[u16],
        fits: fn(&str) -> bool,
    ) -> Result<Result<String, UnreadSet>, ConvertFault> {
        let mut unread = None;
        for id in ids {
            match self.text(storage, *id)? {
                Ok(text) if fits(&text) => return Ok(Ok(text)),
                Ok(_) => {}
                Err(set) => unread = Some(set),
            }
        }
        Ok(unread.map_or_else(|| Ok(String::new()), Err))
    }

    fn party(&mut self, storage: &str, name: u16, addresses: &[u16]) -> Result<Party, ConvertFault> {
        let address = self.first(storage, addresses, |text| text.contains('@'))?;
        let name = self.text(storage, name)?;
        Ok(Party { name: self.notes.legible(PARTY_NAME, name), address: self.notes.legible(PARTY_ADDRESS, address) })
    }

    fn sender(&mut self, storage: &str) -> Result<Vec<Party>, ConvertFault> {
        let party = self.party(storage, SENDER_NAME, &[SENDER_SMTP, SENDER_ADDRESS])?;
        Ok(if party.name.is_empty() && party.address.is_empty() { Vec::new() } else { vec![party] })
    }

    fn body(&mut self, storage: &str) -> Result<Vec<Piece>, ConvertFault> {
        let mut search = BodySearch::default();
        for form in [Self::plain, Self::web, Self::rich] {
            let found = form(self, storage).unwrap_or_else(BodyForm::Broken);
            if let Some(pieces) = search.take(found) {
                return Ok(pieces);
            }
        }
        search.finish()
    }

    fn plain(&mut self, storage: &str) -> Result<BodyForm, ConvertFault> {
        Ok(match self.text(storage, BODY_TEXT)? {
            Ok(text) if text.is_empty() => BodyForm::Absent,
            Ok(text) => BodyForm::Words(plain::parse(&text)),
            Err(set) => BodyForm::Unread(set),
        })
    }

    fn web(&mut self, storage: &str) -> Result<BodyForm, ConvertFault> {
        let wide = self.held.property(storage, BODY_HTML, WIDE_TEXT)?.map(|bytes| Ok(codepage::wide(&bytes)));
        let binary = self.held.property(storage, BODY_HTML, BINARY)?;
        let narrow = self.held.property(storage, BODY_HTML, NARROW_TEXT)?;
        let markup = wide.or_else(|| binary.or(narrow).map(|bytes| self.pages.markup(&bytes)));
        Ok(match markup {
            None => BodyForm::Absent,
            Some(Err(set)) => BodyForm::Unread(set),
            Some(Ok(markup)) => match html::read(markup.trim_end_matches('\0')) {
                Ok(pieces) if pieces.is_empty() => BodyForm::Wordless,
                Ok(pieces) => BodyForm::Words(pieces),
                Err(fault) => BodyForm::Broken(fault),
            },
        })
    }

    fn rich(&mut self, storage: &str) -> Result<BodyForm, ConvertFault> {
        let packed = self.held.property(storage, BODY_RICH, BINARY)?.unwrap_or_default();
        if packed.is_empty() {
            return Ok(BodyForm::Absent);
        }
        Ok(match unpacked(&packed).and_then(|raw| rtf::read(&raw)) {
            Ok(RichText { unread: Some(set), .. }) => BodyForm::Unread(set),
            Ok(RichText { pieces, .. }) if pieces.is_empty() => BodyForm::Absent,
            Ok(RichText { pieces, .. }) => BodyForm::Words(pieces),
            Err(fault) => BodyForm::Broken(fault),
        })
    }

    fn shows(&mut self, storage: &str, shown: &ShownParts) -> Result<bool, ConvertFault> {
        let properties = self.held.stream(storage, PROPERTIES)?.unwrap_or_default();
        if let Some(hidden) = fixed(&properties, PART_HEADER, ATTACHMENT_HIDDEN, YES_OR_NO) {
            return Ok(hidden & HIDDEN_MARK != 0);
        }
        let flags = fixed(&properties, PART_HEADER, ATTACHMENT_FLAGS, WHOLE_NUMBER).unwrap_or(0);
        Ok(flags & RENDERED_IN_BODY != 0 || self.text(storage, CONTENT_ID)?.is_ok_and(|id| shown.names(&id)))
    }

    fn enclosure(
        &mut self,
        number: usize,
        storage: &str,
        wanted: &EnclosureRules<'_>,
    ) -> Result<Enclosure, ConvertFault> {
        let named = self.first(storage, &[ATTACHED_LONG, ATTACHED_SHORT, SHOWN_NAME], |text| !leaf(text).is_empty())?;
        let embedded = format!("{storage}/__substg1.0_{ATTACHED_DATA:04X}{OBJECT:04X}");
        let given = leaf(&self.notes.legible(FILE_NAME, named)).to_owned();
        if self.held.file.is_storage(&embedded) {
            let name = if given.is_empty() { format!("message-{number}") } else { given };
            return Ok(Enclosure { name: suffixed(&name, MSG_SUFFIX), held: Enclosed::Message(embedded) });
        }
        let name = if given.is_empty() { format!("part-{number}{}", self.held.ending(storage)?) } else { given };
        let bytes = if (wanted.read)(&name) { self.held.property(storage, ATTACHED_DATA, BINARY)? } else { None };
        let held = match bytes {
            None => Enclosed::Unread,
            Some(bytes) if self.shows(storage, wanted.shown)? => large_or_unread(bytes),
            Some(bytes) => Enclosed::Bytes(bytes),
        };
        Ok(Enclosure { name, held })
    }
}

fn readable<T>(read: io::Result<T>) -> Result<T, ConvertFault> {
    read.map_err(|error| ConvertFault::Refused(format!("{NO_OUTLOOK_MESSAGE}: {error}")))
}

fn fixed(properties: &[u8], header: usize, id: u16, kind: u16) -> Option<u64> {
    let tag: Vec<u8> = kind.to_le_bytes().into_iter().chain(id.to_le_bytes()).collect();
    let entries = properties.get(header..)?.as_chunks::<ENTRY>().0;
    entries.iter().find(|entry| entry.starts_with(&tag))?.last_chunk::<8>().map(|value| u64::from_le_bytes(*value))
}
