mod entities;
mod markup;
mod grid;
mod nesting;
mod shapes;
mod elements;
mod lists;
mod fonts;
mod line;
mod page;

use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::codepage::{self, UnreadSet};
use crate::fault::ConvertFault;
use crate::html::markup::{Bit, Markup};
use crate::html::page::Webpage;

const RAW: &[&str] = &["script", "style"];
const TITLE_TAG: &str = "title";
const MOST_BEFORE_CHARSET: usize = 4 << 10;
const CHARSET: &str = "charset=";

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    read(&text(bytes, None).map_err(|set| unsaved(&set))?)
}

pub(crate) fn unsaved(set: &UnreadSet) -> ConvertFault {
    ConvertFault::Refused(format!("is written in {set}: save it in UTF-8"))
}

pub(crate) fn text(bytes: &[u8], usual: Option<u32>) -> Result<String, UnreadSet> {
    let marked = decoded(bytes).filter(|_| !bytes.is_ascii());
    let stated = || {
        let label = charset(bytes)?;
        let page = codepage::of_label(&label).filter(|page| !codepage::WIDE_PAGES.contains(page))?;
        Some(codepage::decoded(page, bytes).ok_or(UnreadSet::Label(label)))
    };
    let assumed = || usual.map_or_else(|| Ok(codepage::unstated(bytes)), |page| codepage::read(page, bytes));
    marked.map(Ok).or_else(stated).unwrap_or_else(assumed)
}

pub(crate) fn charset(bytes: &[u8]) -> Option<String> {
    let start = codepage::western(bytes.get(..MOST_BEFORE_CHARSET).unwrap_or(bytes));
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
    let (mut markup, mut titled) = (Markup::new(text), true);
    while let Some(bit) = markup.next() {
        match bit {
            Bit::Said(said) => page.say(said),
            Bit::Opened(element) => {
                let raw = RAW.iter().any(|name| element.name.eq_ignore_ascii_case(name));
                page.open(&element)?;
                if raw && !element.closes_itself() {
                    markup.skip_past(element.name);
                }
                if page.shows() && titled && element.name.eq_ignore_ascii_case(TITLE_TAG) && !element.closes_itself() {
                    let said = markup.upto(TITLE_TAG);
                    titled = said.is_some();
                    said.map_or(Ok(()), |said| page.entitle(said))?;
                }
            }
            Bit::Closed(name) => page.close(name)?,
        }
    }
    page.finish()
}
