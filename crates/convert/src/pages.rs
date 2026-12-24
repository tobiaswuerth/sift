use sift_core::fields::{FieldValue, PAGES, PAGES_UNREAD, PAGES_WITHOUT_TEXT, UNREAD_CAUSE};
use sift_proto::block::Piece;

use crate::blocks::noted;
use crate::fields::field;

pub(crate) const TOO_MANY_PAGES: &str = "holds more than 20,000 pages: split it";
const NAMED_PAGES: usize = 10;

pub(crate) struct LostPage {
    pub(crate) number: u32,
    pub(crate) cause: String,
}

pub(crate) fn counted(pages: u32, bare: u32, lost: &[LostPage]) -> Vec<FieldValue> {
    let unread = if lost.is_empty() { String::new() } else { lost.len().to_string() };
    let cause = lost.first().map_or_else(String::new, |page| page.cause.clone());
    let counts = [
        (PAGES, pages.to_string()),
        (PAGES_WITHOUT_TEXT, bare.to_string()),
        (PAGES_UNREAD, unread),
        (UNREAD_CAUSE, cause),
    ];
    counts.iter().filter_map(|(name, value)| field(name, value)).collect()
}

pub(crate) fn gap(lost: &[LostPage], pages: u32, viewer: &str) -> Option<Piece> {
    let cause = &lost.first()?.cause;
    let named: Vec<String> = lost.iter().take(NAMED_PAGES).map(|page| page.number.to_string()).collect();
    let more = if lost.len() > NAMED_PAGES { ", …" } else { "" };
    Some(noted(&format!(
        "{} of the {pages} pages of this file cannot be loaded (page {}{more}: {cause}): open the file in a {viewer} \
         viewer to read it whole",
        lost.len(),
        named.join(", ")
    )))
}
