use std::collections::BTreeMap;

const LEVEL_TOKENS: usize = 128;

#[derive(Default)]
pub(super) struct Level {
    pub(super) places: Vec<usize>,
    pub(super) rows: Vec<Vec<u32>>,
}

pub(super) fn levels(rows: &[Vec<u32>], most: usize) -> BTreeMap<usize, Level> {
    let mut levels: BTreeMap<usize, Level> = BTreeMap::new();
    for (place, row) in rows.iter().enumerate() {
        let tokens = row.len().div_ceil(LEVEL_TOKENS).saturating_mul(LEVEL_TOKENS).min(most);
        let level = levels.entry(tokens).or_default();
        level.places.push(place);
        level.rows.push(row.clone());
    }
    for level in levels.values_mut().filter(|level| level.rows.len() == 1) {
        level.rows.extend(level.rows.first().cloned());
    }
    levels
}
