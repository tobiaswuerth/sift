use crate::vectors::bits;

const BYTE_VALUES: usize = 256;

pub struct Residue {
    pub signs: Vec<u8>,
    pub scale: f32,
    pub own: f32,
}

fn size(code: &[u8]) -> f32 {
    code.iter().map(|value| f32::from(value.cast_signed()).powi(2)).sum::<f32>().sqrt().max(f32::MIN_POSITIVE)
}

#[must_use]
pub fn residue(code: &[u8], centre: &[u8], short: usize) -> Residue {
    let (whole, middle) = (size(code), size(centre));
    let unit = |value: &u8, size: f32| f32::from(value.cast_signed()) / size;
    let apart = code.iter().zip(centre).take(short).map(|(own, mid)| unit(own, whole) - unit(mid, middle));
    let rests: Vec<f32> = apart.collect();
    let squares: f32 = rests.iter().map(|rest| rest * rest).sum();
    let sizes: f32 = rests.iter().map(|rest| rest.abs()).sum();
    let own = code.iter().take(short).map(|value| unit(value, whole).powi(2)).sum::<f32>().sqrt();
    Residue { signs: bits(&rests), scale: if sizes > 0.0 { squares / sizes } else { 0.0 }, own }
}

pub struct Aim {
    short: Vec<f32>,
    sums: Vec<f32>,
    total: f32,
}

impl Aim {
    #[must_use]
    pub fn new(query: &[f32], short: usize) -> Self {
        let short: Vec<f32> = query.iter().take(short).copied().collect();
        let chosen = |eight: &[f32], byte: usize| {
            eight.iter().enumerate().filter(|(bit, _)| byte & (1 << bit) != 0).map(|(_, value)| *value).sum::<f32>()
        };
        let sums = short.chunks(8).flat_map(|eight| (0..BYTE_VALUES).map(move |byte| chosen(eight, byte))).collect();
        Self { total: short.iter().sum(), sums, short }
    }

    #[must_use]
    pub fn centre(&self, centre: &[u8]) -> f32 {
        let dot: f32 = self.short.iter().zip(centre).map(|(asked, value)| asked * f32::from(value.cast_signed())).sum();
        dot / size(centre)
    }

    #[must_use]
    pub fn along(&self, signs: &[u8]) -> f32 {
        let tables = self.sums.as_chunks::<BYTE_VALUES>().0.iter().zip(signs);
        let set: f32 = tables.map(|(table, byte)| table.get(usize::from(*byte)).copied().unwrap_or(0.0)).sum();
        2.0_f32.mul_add(set, -self.total)
    }
}
