mod entities;
mod markup;
mod page;

use sift_core::text::decoded;
use sift_proto::block::Piece;

use crate::codepage::western;
use crate::fault::ConvertFault;
use crate::html::markup::{Bit, Markup};
use crate::html::page::Webpage;

const RAW: &[&str] = &["script", "style"];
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
