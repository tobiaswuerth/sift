use crate::excel::reference::RADIX;

const KEPT_FIGURES: usize = 15;
const HALF: u8 = 5;
const NINE: u8 = 9;
const FRACTION_PLACES: i32 = 15;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Digits {
    figures: Vec<u8>,
    point: i32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Ratio {
    pub(super) top: u128,
    pub(super) bottom: u128,
}

impl Ratio {
    pub(super) fn at_most(&self, other: &Self) -> Option<bool> {
        Some(self.top.checked_mul(other.bottom)? <= other.top.checked_mul(self.bottom)?)
    }
}

impl Digits {
    pub(super) fn of(magnitude: f64) -> Self {
        let written = format!("{:.*e}", KEPT_FIGURES.saturating_sub(1), magnitude.abs());
        let (mantissa, exponent) = written.split_once('e').unwrap_or((written.as_str(), "0"));
        let figures = mantissa.bytes().filter(u8::is_ascii_digit).map(|byte| byte.wrapping_sub(b'0')).collect();
        let point = exponent.parse::<i32>().map_or(0, |exponent| exponent.saturating_add(1));
        trimmed(figures, point)
    }

    pub(super) const fn is_zero(&self) -> bool {
        self.figures.is_empty()
    }

    pub(super) const fn exponent(&self) -> i32 {
        self.point.saturating_sub(1)
    }

    pub(super) fn shifted(&self, places: i32) -> Self {
        if self.is_zero() {
            return Self::default();
        }
        Self { figures: self.figures.clone(), point: self.point.saturating_add(places) }
    }

    pub(super) fn rounded(&self, places: i32) -> Self {
        let kept = self.point.saturating_add(places);
        if kept < 0 {
            return Self::default();
        }
        let kept = usize::try_from(kept).unwrap_or(usize::MAX);
        if kept >= self.figures.len() {
            return self.clone();
        }
        let up = self.figures.get(kept).is_some_and(|figure| *figure >= HALF);
        let mut figures: Vec<u8> = self.figures.iter().take(kept).copied().collect();
        if !up {
            return trimmed(figures, self.point);
        }
        while figures.last() == Some(&NINE) {
            figures.pop();
        }
        let Some(last) = figures.last_mut() else {
            return Self { figures: vec![1], point: self.point.saturating_add(1) };
        };
        *last = last.saturating_add(1);
        trimmed(figures, self.point)
    }

    pub(super) fn whole(&self) -> String {
        let length = usize::try_from(self.point).unwrap_or(0);
        let mut shown: String =
            self.figures.iter().take(length).map(|figure| char::from(b'0'.saturating_add(*figure))).collect();
        while shown.len() < length {
            shown.push('0');
        }
        shown
    }

    pub(super) fn fraction(&self) -> String {
        let leading = usize::try_from(self.point.saturating_neg()).unwrap_or(0);
        let skipped = usize::try_from(self.point).unwrap_or(0);
        let shown = self.figures.iter().skip(skipped).map(|figure| char::from(b'0'.saturating_add(*figure)));
        "0".repeat(leading).chars().chain(shown).collect()
    }

    pub(super) fn scaled(&self, factor: u128) -> Option<u128> {
        let whole = self
            .figures
            .iter()
            .try_fold(0_u128, |value, figure| value.checked_mul(u128::from(RADIX))?.checked_add(u128::from(*figure)))?;
        let length = i32::try_from(self.figures.len()).unwrap_or(i32::MAX);
        let places = self.point.saturating_sub(length);
        let product = whole.checked_mul(factor)?;
        if places.is_positive() {
            return product.checked_mul(u128::from(RADIX).checked_pow(places.unsigned_abs())?);
        }
        let down = u128::from(RADIX).checked_pow(places.unsigned_abs());
        Some(
            down.map_or(0, |down| {
                product.saturating_add(down.checked_div(2).unwrap_or(0)).checked_div(down).unwrap_or(0)
            }),
        )
    }

    pub(super) fn ratio(&self) -> Option<Ratio> {
        let part = self.rounded(FRACTION_PLACES);
        let fraction = part.fraction();
        let top = fraction.bytes().try_fold(0_u128, |value, byte| {
            value.checked_mul(u128::from(RADIX))?.checked_add(u128::from(byte.wrapping_sub(b'0')))
        })?;
        let places = u32::try_from(fraction.len()).unwrap_or(u32::MAX);
        Some(Ratio { top, bottom: u128::from(RADIX).checked_pow(places)? })
    }
}

fn trimmed(mut figures: Vec<u8>, point: i32) -> Digits {
    while figures.last() == Some(&0) {
        figures.pop();
    }
    let point = if figures.is_empty() { 0 } else { point };
    Digits { figures, point }
}
