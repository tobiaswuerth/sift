use std::collections::BTreeMap;

use sift_core::fields::FieldValue;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::blocks::fitted;
use crate::calendar::{DAY, FROM_1601, HOUR, MINUTE, civil};
use crate::fields::field;

const MOST_PARTIES: usize = 32;
const MOST_EXTENSION: usize = 8;
const LAST_YEAR: u64 = 9_999;
const IN_UTC: &str = " (UTC)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Party {
    pub(crate) name: String,
    pub(crate) address: String,
}

pub(crate) enum Enclosed {
    Bytes(Vec<u8>),
    Message(String),
    Unread,
}

pub(crate) struct Enclosure {
    pub(crate) name: String,
    pub(crate) held: Enclosed,
}

pub(crate) struct LetterDetail {
    pub(crate) field: &'static str,
    pub(crate) label: &'static str,
    pub(crate) value: String,
    pub(crate) in_utc: bool,
}

impl LetterDetail {
    fn shown(&self) -> String {
        format!("{}: {}{}", self.label, self.value, if self.in_utc { IN_UTC } else { "" })
    }
}

#[derive(Default)]
pub(crate) struct Letter {
    pub(crate) subject: String,
    pub(crate) from: Vec<Party>,
    pub(crate) to: Vec<Party>,
    pub(crate) cc: Vec<Party>,
    pub(crate) bcc: Vec<Party>,
    pub(crate) sent: Option<u64>,
    pub(crate) details: Vec<LetterDetail>,
    pub(crate) body: Vec<Piece>,
    pub(crate) enclosed: Vec<Enclosure>,
}

impl Letter {
    pub(crate) fn fields(&self) -> Vec<FieldValue> {
        let groups = [("from", &self.from), ("to", &self.to), ("cc", &self.cc), ("bcc", &self.bcc)];
        let parties = groups.into_iter().flat_map(|(name, parties)| {
            parties.iter().take(MOST_PARTIES).filter_map(move |party| field(name, party.reached()))
        });
        let date = self.sent.and_then(dated);
        let single = [field("subject", &self.subject), date.as_deref().and_then(|date| field("date", date))];
        let details = self.details.iter().filter_map(|detail| field(detail.field, &detail.value));
        single.into_iter().flatten().chain(details).chain(parties).collect()
    }

    pub(crate) fn blocks(&self) -> Vec<Piece> {
        let lines = [
            listed("From", &self.from),
            listed("To", &self.to),
            listed("Cc", &self.cc),
            listed("Bcc", &self.bcc),
            self.sent.and_then(dated).map(|date| format!("Date: {date}{IN_UTC}")),
        ];
        let details = self.details.iter().map(LetterDetail::shown);
        let heading: Vec<String> = lines.into_iter().flatten().chain(details).collect();
        let mut blocks: Vec<Piece> = said(Kind::Heading(1), &self.subject).into_iter().collect();
        blocks.extend(said(Kind::Paragraph, &heading.join("\n")).into_iter().flat_map(fitted));
        blocks.extend(self.body.iter().cloned());
        blocks.extend(self.enclosed.iter().filter_map(|enclosure| said(Kind::Item, &enclosure.name)));
        blocks
    }
}

impl Party {
    fn reached(&self) -> &str {
        if self.address.is_empty() { &self.name } else { &self.address }
    }

    fn shown(&self) -> String {
        match (self.name.is_empty(), self.address.is_empty()) {
            (false, false) => format!("{} <{}>", self.name, self.address),
            _ => format!("{}{}", self.name, self.address),
        }
    }
}

pub(crate) fn tell_apart(enclosed: &mut [Enclosure]) {
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    for enclosure in enclosed {
        let count = seen.entry(enclosure.name.to_lowercase()).or_insert(0);
        *count = count.saturating_add(1);
        if *count > 1 {
            enclosure.name = match enclosure.name.rsplit_once('.') {
                Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({count}).{extension}"),
                _ => format!("{} ({count})", enclosure.name),
            };
        }
    }
}

pub(crate) fn leaf(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name).trim()
}

pub(crate) fn extension(name: &str) -> Option<&str> {
    let (_, extension) = name.rsplit_once('.')?;
    let fits = !extension.is_empty() && extension.len() <= MOST_EXTENSION;
    (fits && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some(extension)
}

pub(crate) fn suffixed(name: &str, suffix: &str) -> String {
    let ends = name.len().checked_sub(suffix.len()).and_then(|from| name.get(from..));
    if ends.is_some_and(|end| end.eq_ignore_ascii_case(suffix)) { name.to_owned() } else { format!("{name}{suffix}") }
}

fn listed(label: &str, parties: &[Party]) -> Option<String> {
    let shown: Vec<String> = parties.iter().map(Party::shown).filter(|shown| !shown.is_empty()).collect();
    (!shown.is_empty()).then(|| format!("{label}: {}", shown.join(", ")))
}

fn said(kind: Kind, text: &str) -> Option<Piece> {
    let text = text.trim();
    (!text.is_empty()).then(|| Piece { kind, text: text.to_owned(), place: None, marked: false })
}

pub(crate) fn dated(seconds: u64) -> Option<String> {
    let of_day = seconds.checked_rem(DAY)?;
    let day = civil(seconds.checked_div(DAY)?.checked_add(FROM_1601)?).filter(|day| day.year <= LAST_YEAR)?;
    let (hour, minute, second) =
        (of_day.checked_div(HOUR)?, of_day.checked_rem(HOUR)?.checked_div(MINUTE)?, of_day.checked_rem(MINUTE)?);
    Some(format!("{:04}-{:02}-{:02}T{hour:02}:{minute:02}:{second:02}", day.year, day.month, day.date))
}
