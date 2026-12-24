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
    pub waiting: PageSum,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub to_place: PageSum,
    pub left_out: PageSum,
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
            waiting: self.waiting.plus(other.waiting, times),
            read: self.read.saturating_add(other.read.saturating_mul(times)),
            cut: self.cut.saturating_add(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_add(other.refused.saturating_mul(times)),
            to_place: self.to_place.plus(other.to_place, times),
            left_out: self.left_out.plus(other.left_out, times),
        }
    }

    #[must_use]
    pub const fn minus(self, other: Self, times: u64) -> Self {
        Self {
            textless: self.textless.minus(other.textless, times),
            unread: self.unread.minus(other.unread, times),
            waiting: self.waiting.minus(other.waiting, times),
            read: self.read.saturating_sub(other.read.saturating_mul(times)),
            cut: self.cut.saturating_sub(other.cut.saturating_mul(times)),
            refused: self.refused.saturating_sub(other.refused.saturating_mul(times)),
            to_place: self.to_place.minus(other.to_place, times),
            left_out: self.left_out.minus(other.left_out, times),
        }
    }
}

pub(crate) fn write_totals(writer: &mut Writer, totals: &PageTotals) {
    let PageTotals { textless, unread, waiting, read, cut, refused, to_place, left_out } = *totals;
    for sum in [textless, unread, waiting, to_place, left_out] {
        writer.number(sum.documents);
        writer.number(sum.pages);
    }
    for count in [read, cut, refused] {
        writer.number(count);
    }
}

fn read_sum(reader: &mut Reader<'_>) -> Result<PageSum, Damaged> {
    Ok(PageSum { documents: reader.number()?, pages: reader.number()? })
}

pub(crate) fn read_totals(reader: &mut Reader<'_>) -> Result<PageTotals, Damaged> {
    let (textless, unread) = (read_sum(reader)?, read_sum(reader)?);
    let (waiting, to_place, left_out) = (read_sum(reader)?, read_sum(reader)?, read_sum(reader)?);
    let (read, cut, refused) = (reader.number()?, reader.number()?, reader.number()?);
    Ok(PageTotals { textless, unread, waiting, read, cut, refused, to_place, left_out })
}
