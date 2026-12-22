mod entities;
mod markup;
mod page;

use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::fault::ConvertFault;
use crate::html::markup::{Bit, Markup};
use crate::html::page::Webpage;

const RAW: &[&str] = &["script", "style"];
const HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let text = decoded(bytes).unwrap_or_else(|| western(bytes));
    read(&text)
}

pub(crate) fn read(text: &str) -> Result<Vec<Piece>, ConvertFault> {
    let mut page = Webpage::default();
    let mut markup = Markup::new(text);
    while let Some(bit) = markup.next() {
        match bit {
            Bit::Said(said) => page.say(said),
            Bit::Opened(element) => {
                let raw = RAW.iter().any(|name| element.name.eq_ignore_ascii_case(name));
                page.open(&element)?;
                if raw {
                    markup.skip_past(element.name);
                }
            }
            Bit::Closed(name) => page.close(name)?,
        }
    }
    page.finish()
}

pub(crate) fn western(bytes: &[u8]) -> String {
    let high = |byte: u8| usize::from(byte).checked_sub(0x80).and_then(|place| HIGH.get(place)).copied();
    let letter = |byte: &u8| high(*byte).unwrap_or_else(|| char::from(*byte));
    bytes.iter().map(letter).collect()
}
