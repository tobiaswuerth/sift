use sift_core::wire::{Damaged, Reader, Writer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageSum {
    pub documents: u64,
    pub pages: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageTotals {
    pub textless: PageSum,
    pub unread: PageSum,
    pub waiting: u64,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
}

impl PageSum {
    #[must_use]
    pub const fn of(pages: u64) -> Self {
        Self { documents: if pages > 0 { 1 } else { 0 }, pages }
    }

    const fn plus(self, other: Self, times: u64) -> Self {
        Self {
            documents: self.documents.saturating_add(other.documents.saturating_mul(times)),
            pages: self.pages.saturating_add(other.pages.saturating_mul(times)),
        }
    }

    const fn minus(self, other: Self, times: u64) -> Self {
        Self {
            documents: self.documents.saturating_sub(other.documents.saturating_mul(times)),
            pages: self.pages.saturating_sub(other.pages.saturating_mul(times)),
        }
    }
}

impl PageTotals {
    #[must_use]
    pub const fn plus(self, other: Self, times: u64) -> Self {
        Self {
            textless: self.textless.plus(other.textless, times),
            unread: self.unread.plus(other.unread, times),
            waiting: self.waiting.saturating_add(other.waiting.saturating_mul(times)),
            read: self.read.saturating_add(other.read.saturating_mul(times)),
            cut: self.cut.saturating_add(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_add(other.refused.saturating_mul(times)),
        }
    }

    #[must_use]
    pub const fn minus(self, other: Self, times: u64) -> Self {
        Self {
            textless: self.textless.minus(other.textless, times),
            unread: self.unread.minus(other.unread, times),
            waiting: self.waiting.saturating_sub(other.waiting.saturating_mul(times)),
            read: self.read.saturating_sub(other.read.saturating_mul(times)),
            cut: self.cut.saturating_sub(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_sub(other.refused.saturating_mul(times)),
        }
    }
}

pub(crate) fn write_totals(writer: &mut Writer, totals: &PageTotals) {
    let PageTotals { textless, unread, waiting, read, cut, refused } = *totals;
    for count in [textless.documents, textless.pages, unread.documents, unread.pages, waiting, read, cut, refused] {
        writer.number(count);
    }
}

pub(crate) fn read_totals(reader: &mut Reader<'_>) -> Result<PageTotals, Damaged> {
    let textless = PageSum { documents: reader.number()?, pages: reader.number()? };
    let unread = PageSum { documents: reader.number()?, pages: reader.number()? };
    let (waiting, read, cut) = (reader.number()?, reader.number()?, reader.number()?);
    Ok(PageTotals { textless, unread, waiting, read, cut, refused: reader.number()? })
}
