use sift_core::num::wide;
use sift_core::score::weighed;

const SLOTS: usize = 128;
const UNTOUCHED: f64 = -0.0;
const WIDENED: f64 = 1.0 + 1e-9;
const LOOKUP: usize = 8;
const WORTH: usize = 32;

pub(crate) type Hits<'a> = &'a [[u8; 2]];

pub(crate) struct RowSum {
    pub(crate) offset: u8,
    pub(crate) sum: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct TermWeight {
    pub(crate) rarity: f64,
    pub(crate) most: u8,
}

#[derive(Clone, Copy)]
enum OpenRows {
    None,
    Every,
    Listed(usize),
}

pub(crate) struct RangeSums {
    sums: [f64; SLOTS],
    listed: [u8; SLOTS],
    open: OpenRows,
    rest: f64,
    added: u64,
}

impl RangeSums {
    pub(crate) const fn closed() -> Self {
        Self { sums: [UNTOUCHED; SLOTS], listed: [0; SLOTS], open: OpenRows::None, rest: 0.0, added: 0 }
    }

    pub(crate) fn begin(&mut self, bound: f64) {
        self.open = OpenRows::Every;
        self.rest = bound * WIDENED;
    }

    pub(crate) const fn is_open(&self) -> bool {
        !matches!(self.open, OpenRows::None)
    }

    pub(crate) const fn added(&self) -> u64 {
        self.added
    }

    pub(crate) fn reaches(&mut self, floor: f64, entries: usize) -> bool {
        if entries >= WORTH && self.rest < floor && matches!(self.open, OpenRows::Every) {
            self.narrow(floor, entries / LOOKUP);
        }
        self.is_open()
    }

    pub(crate) fn add(&mut self, hits: Hits<'_>, weight: TermWeight, floor: f64) -> Option<u8> {
        self.rest -= weighed(weight.rarity, weight.most);
        match self.open {
            OpenRows::Listed(count) if count <= hits.len() / LOOKUP => {
                self.added = self.added.saturating_add(wide(count));
                Some(self.look_up(count, hits, weight, floor))
            }
            OpenRows::None | OpenRows::Every | OpenRows::Listed(_) => {
                self.added = self.added.saturating_add(wide(hits.len()));
                add_every(&mut self.sums, hits, weight.rarity);
                hits.iter().map(|[_, impact]| *impact).max()
            }
        }
    }

    pub(crate) fn settled(&mut self, floor: f64) -> impl Iterator<Item = RowSum> + '_ {
        if matches!(self.open, OpenRows::Every) {
            self.narrow(floor, SLOTS);
        }
        let listed = if let OpenRows::Listed(count) = self.open { count } else { 0 };
        let rows = self.listed.iter().take(listed);
        let sums =
            rows.filter_map(|offset| Some(RowSum { offset: *offset, sum: *self.sums.get(usize::from(*offset))? }));
        sums.filter(move |row| row.sum >= floor && row.sum.is_sign_positive())
    }

    pub(crate) const fn close(&mut self) {
        self.sums = [UNTOUCHED; SLOTS];
        self.open = OpenRows::None;
    }

    fn narrow(&mut self, floor: f64, most: usize) {
        let reaching = self.sums.iter().filter(|sum| **sum + self.rest >= floor).count();
        if reaching == 0 {
            self.close();
        } else if reaching <= most {
            let rows = (0_u8..).zip(&self.sums).filter(|(_, sum)| **sum + self.rest >= floor);
            for (slot, (offset, _)) in self.listed.iter_mut().zip(rows) {
                *slot = offset;
            }
            self.open = OpenRows::Listed(reaching);
        }
    }

    fn look_up(&mut self, count: usize, hits: Hits<'_>, weight: TermWeight, floor: f64) -> u8 {
        let (mut most, mut kept) = (weight.most, 0_usize);
        for place in 0..count {
            let Some(offset) = self.listed.get(place).copied() else { break };
            let Some(sum) = self.sums.get_mut(usize::from(offset)) else { continue };
            let impact = impact_at(hits, offset);
            most = most.max(impact);
            *sum += weighed(weight.rarity, impact);
            let reaches = *sum + self.rest >= floor;
            let Some(slot) = self.listed.get_mut(kept) else { break };
            *slot = offset;
            kept = kept.saturating_add(usize::from(reaches));
        }
        self.open = OpenRows::Listed(kept);
        if kept == 0 {
            self.close();
        }
        most
    }
}

fn add_every(sums: &mut [f64; SLOTS], hits: Hits<'_>, rarity: f64) {
    for &[offset, impact] in hits {
        if let Some(sum) = sums.get_mut(usize::from(offset)) {
            *sum += weighed(rarity, impact);
        }
    }
}

fn impact_at(hits: Hits<'_>, offset: u8) -> u8 {
    let sought = usize::from(offset);
    let absent = SLOTS.saturating_sub(hits.len());
    let near = sought.saturating_sub(absent)..hits.len().min(sought.saturating_add(1));
    let near = hits.get(near).unwrap_or_default();
    let place = near.partition_point(|[held, _]| *held < offset);
    let found = near.get(place).filter(|[held, _]| *held == offset);
    found.map_or(0, |[_, impact]| *impact)
}
