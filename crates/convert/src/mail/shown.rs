use std::collections::BTreeSet;

use crate::fault::guarded;
use crate::mail::letter::Enclosed;
use crate::picture;

const CONTENT_SCHEME: &str = "cid";
const ADDRESS_ENDS: &[char] = &['"', '\'', '<', '>', '(', ')', '&', ';'];
const ID_ESCAPE: char = '%';
const HEX: u32 = 16;
const MOST_SHOWN_IDS: usize = 1 << 14;
const LEAST_READ_SIDE: u32 = 200;

pub(super) struct EnclosureRules<'a> {
    pub(super) read: fn(&str) -> bool,
    pub(super) shown: &'a ShownParts,
}

#[derive(Default)]
pub(super) struct ShownParts {
    ids: BTreeSet<String>,
}

impl ShownParts {
    pub(super) fn add(&mut self, page: &str) {
        let words = page.split(|sign: char| sign.is_whitespace() || ADDRESS_ENDS.contains(&sign));
        let addresses = words.flat_map(|word| [Some(word), word.split_once('=').map(|(_, value)| value)]).flatten();
        let named = addresses.filter_map(|address| address.split_once(':'));
        let named = named.filter(|(scheme, _)| scheme.eq_ignore_ascii_case(CONTENT_SCHEME));
        for (_, id) in named {
            if self.ids.len() >= MOST_SHOWN_IDS {
                return;
            }
            self.ids.extend([compared(id), compared(&unescaped(id))]);
        }
    }

    pub(super) fn names(&self, id: &str) -> bool {
        let id = id.trim().trim_start_matches('<').trim_end_matches('>');
        !id.is_empty() && self.ids.contains(&compared(id))
    }
}

pub(super) fn large_or_unread(shown: Vec<u8>) -> Enclosed {
    let size = guarded(|| picture::size(&shown));
    let small = size.is_ok_and(|size| size.width.min(size.height) < LEAST_READ_SIDE);
    if small { Enclosed::Unread } else { Enclosed::Bytes(shown) }
}

fn compared(id: &str) -> String {
    id.rsplit_once('@').map_or_else(|| id.to_owned(), |(own, host)| format!("{own}@{}", host.to_ascii_lowercase()))
}

fn unescaped(id: &str) -> String {
    let mut parts = id.split(ID_ESCAPE);
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.split_at_checked(2).and_then(|(pair, rest)| Some((escaped(pair)?, rest))) {
            Some((byte, rest)) => {
                bytes.push(byte);
                bytes.extend(rest.as_bytes());
            }
            None => bytes.extend([b"%", part.as_bytes()].concat()),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn escaped(pair: &str) -> Option<u8> {
    let value = pair.chars().try_fold(0_u32, |value, sign| value.checked_mul(HEX)?.checked_add(sign.to_digit(HEX)?))?;
    let [byte, ..] = value.to_le_bytes();
    Some(byte)
}
