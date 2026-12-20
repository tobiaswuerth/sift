use crate::session::Breakdown;

const PRESENT: i64 = 1;
const ABSENT: i64 = 0;
const PADDING: i64 = 0;

pub(super) struct Padded {
    pub(super) ids: Vec<i64>,
    pub(super) mask: Vec<i64>,
    pub(super) shape: [usize; 2],
}

pub(super) fn padded(rows: &[Vec<u32>], most: usize) -> Result<Padded, Breakdown> {
    if rows.iter().any(Vec::is_empty) {
        return Err(Breakdown::Empty);
    }
    if let Some(row) = rows.iter().find(|row| row.len() > most) {
        return Err(Breakdown::Long { tokens: row.len(), most });
    }
    let longest = rows.iter().map(Vec::len).max().unwrap_or_default();
    let mut padding = Padded { ids: Vec::new(), mask: Vec::new(), shape: [rows.len(), longest] };
    for row in rows {
        for column in 0..longest {
            let id = row.get(column).map(|id| i64::from(*id));
            padding.ids.push(id.unwrap_or(PADDING));
            padding.mask.push(id.map_or(ABSENT, |_| PRESENT));
        }
    }
    Ok(padding)
}
