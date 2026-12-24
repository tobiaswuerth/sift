use crate::codepage::{self, UnreadSet};
use crate::html;

#[derive(Clone, Copy, Default)]
pub(super) struct MessagePages {
    pub(super) strings: Option<u32>,
    pub(super) web: Option<u32>,
}

impl MessagePages {
    pub(super) fn narrow(self, bytes: &[u8]) -> Result<String, UnreadSet> {
        let page = self.strings.filter(|page| !wide(*page) || codepage::paired(bytes));
        page.map_or_else(|| Ok(codepage::unstated(bytes)), |page| codepage::read(page, bytes))
    }

    pub(super) fn markup(self, bytes: &[u8]) -> Result<String, UnreadSet> {
        if let Some(page) = self.web.filter(|page| !wide(*page)) {
            return codepage::read(page, bytes);
        }
        if codepage::paired(bytes) {
            return codepage::read(
                self.web.or(self.strings).filter(|page| wide(*page)).unwrap_or(codepage::UTF_16),
                bytes,
            );
        }
        html::text(bytes, self.strings.filter(|page| !wide(*page)))
    }
}

fn wide(page: u32) -> bool {
    codepage::WIDE_PAGES.contains(&page)
}
