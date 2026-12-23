mod entities;
mod markup;
mod grid;
mod page;

use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::codepage::western;
use crate::fault::ConvertFault;
use crate::html::markup::{Bit, Markup};
use crate::html::page::Webpage;

const RAW: &[&str] = &["script", "style"];
const MOST_BEFORE_CHARSET: usize = 4 << 10;
const CHARSET: &str = "charset=";

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    read(&text(bytes))
}

pub(crate) fn text(bytes: &[u8]) -> String {
    decoded(bytes).unwrap_or_else(|| western(bytes))
}

pub(crate) fn charset(bytes: &[u8]) -> Option<String> {
    let start = western(bytes.get(..MOST_BEFORE_CHARSET).unwrap_or(bytes));
    Markup::new(&start).find_map(|bit| match bit {
        Bit::Opened(element) if element.name.eq_ignore_ascii_case("meta") => {
            let own = element.attribute("charset").map(|named| named.trim_end_matches('/').trim().to_owned());
            own.or_else(|| element.attribute("content").and_then(stated)).filter(|named| !named.is_empty())
        }
        Bit::Opened(_) | Bit::Said(_) | Bit::Closed(_) => None,
    })
}

fn stated(content: &str) -> Option<String> {
    let lower = content.to_ascii_lowercase();
    let (_, named) = lower.split_once(CHARSET)?;
    named.split(|letter: char| letter == ';' || letter.is_whitespace()).next().map(str::to_owned)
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
