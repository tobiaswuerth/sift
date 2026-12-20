use sift_core::num::far;

const BITS_IN_WORD: u64 = 64;
const BYTES_IN_WORD: usize = size_of::<u64>();

struct Sheet {
    rows: u64,
    words: Vec<u64>,
}

pub struct Marks {
    sheets: Vec<Sheet>,
}

impl Marks {
    #[must_use]
    pub fn new(rows: &[u64]) -> Self {
        let sheets =
            rows.iter().map(|rows| Sheet { rows: *rows, words: vec![0; far(rows.div_ceil(BITS_IN_WORD))] }).collect();
        Self { sheets }
    }

    pub fn insert(&mut self, layer: usize, row: u64) -> bool {
        let Some(sheet) = self.sheets.get_mut(layer) else { return false };
        if row >= sheet.rows {
            return false;
        }
        let mask = 1_u64 << (row % BITS_IN_WORD);
        sheet.words.get_mut(far(row / BITS_IN_WORD)).is_some_and(|word| {
            let fresh = *word & mask == 0;
            *word |= mask;
            fresh
        })
    }

    #[must_use]
    pub fn contains(&self, layer: usize, row: u64) -> bool {
        let Some(sheet) = self.sheets.get(layer) else { return false };
        if row >= sheet.rows {
            return false;
        }
        let mask = 1_u64 << (row % BITS_IN_WORD);
        sheet.words.get(far(row / BITS_IN_WORD)).is_some_and(|word| *word & mask != 0)
    }

    #[must_use]
    pub fn marked(&self) -> u64 {
        let words = self.sheets.iter().flat_map(|sheet| &sheet.words);
        words.fold(0_u64, |total, word| total.saturating_add(u64::from(word.count_ones())))
    }

    #[must_use]
    pub fn bytes(&self) -> usize {
        let sheets = &self.sheets;
        sheets
            .iter()
            .fold(0_usize, |total, sheet| total.saturating_add(sheet.words.len().saturating_mul(BYTES_IN_WORD)))
    }
}
