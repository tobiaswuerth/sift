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
    pub owed: PageSum,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub left_out: PageSum,
}

impl PageSum {
    #[must_use]
    pub const fn of(pages: u64) -> Self {
        Self { documents: if pages > 0 { 1 } else { 0 }, pages }
    }

    pub(crate) const fn plus(self, other: Self, times: u64) -> Self {
        Self {
            documents: self.documents.saturating_add(other.documents.saturating_mul(times)),
            pages: self.pages.saturating_add(other.pages.saturating_mul(times)),
        }
    }

    pub(crate) const fn minus(self, other: Self, times: u64) -> Self {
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
            owed: self.owed.plus(other.owed, times),
            read: self.read.saturating_add(other.read.saturating_mul(times)),
            cut: self.cut.saturating_add(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_add(other.refused.saturating_mul(times)),
            left_out: self.left_out.plus(other.left_out, times),
        }
    }

    #[must_use]
    pub const fn minus(self, other: Self, times: u64) -> Self {
        Self {
            textless: self.textless.minus(other.textless, times),
            unread: self.unread.minus(other.unread, times),
            owed: self.owed.minus(other.owed, times),
            read: self.read.saturating_sub(other.read.saturating_mul(times)),
            cut: self.cut.saturating_sub(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_sub(other.refused.saturating_mul(times)),
            left_out: self.left_out.minus(other.left_out, times),
        }
    }
}

pub(crate) fn write_totals(writer: &mut Writer, totals: &PageTotals) {
    let PageTotals { textless, unread, owed, read, cut, refused, left_out } = *totals;
    for sum in [textless, unread, owed, left_out] {
        write_sum(writer, sum);
    }
    for count in [read, cut, refused] {
        writer.number(count);
    }
}

pub(crate) fn write_sum(writer: &mut Writer, sum: PageSum) {
    writer.number(sum.documents);
    writer.number(sum.pages);
}

pub(crate) fn read_sum(reader: &mut Reader<'_>) -> Result<PageSum, Damaged> {
    Ok(PageSum { documents: reader.number()?, pages: reader.number()? })
}

pub(crate) fn read_totals(reader: &mut Reader<'_>) -> Result<PageTotals, Damaged> {
    let (textless, unread) = (read_sum(reader)?, read_sum(reader)?);
    let (owed, left_out) = (read_sum(reader)?, read_sum(reader)?);
    let (read, cut, refused) = (reader.number()?, reader.number()?, reader.number()?);
    Ok(PageTotals { textless, unread, owed, read, cut, refused, left_out })
}
