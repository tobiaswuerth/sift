use super::digits::Digits;

const LARGEST_FIXED: i32 = 10;
const WIDEST_PLACES: i32 = 9;
const SMALLEST_ROUNDED: i32 = -4;
const SMALLEST_FIXED: i32 = -9;
const CHECKED_PLACES: i32 = 12;
const SCIENTIFIC_PLACES: i32 = 5;
const EXPONENT_FIGURES: usize = 2;

pub(super) fn general(magnitude: &Digits) -> String {
    if magnitude.is_zero() {
        return "0".to_owned();
    }
    let shown = fixed(magnitude).filter(|shown| shown.exponent() <= LARGEST_FIXED);
    shown.map_or_else(|| scientific(magnitude, SCIENTIFIC_PLACES), |shown| written(&shown))
}

pub(super) fn written(shown: &Digits) -> String {
    let whole = shown.whole();
    let fraction = shown.fraction();
    let whole = if whole.is_empty() { "0".to_owned() } else { whole };
    if fraction.is_empty() { whole } else { format!("{whole}.{fraction}") }
}

fn fixed(magnitude: &Digits) -> Option<Digits> {
    let exponent = magnitude.exponent();
    if exponent > LARGEST_FIXED {
        return None;
    }
    if exponent >= 0 {
        return Some(magnitude.rounded(WIDEST_PLACES.saturating_sub(exponent).max(0)));
    }
    if exponent >= SMALLEST_ROUNDED {
        return Some(magnitude.rounded(WIDEST_PLACES));
    }
    let near = magnitude.rounded(CHECKED_PLACES);
    (exponent >= SMALLEST_FIXED && near.rounded(WIDEST_PLACES) == near).then_some(near)
}

fn scientific(magnitude: &Digits, places: i32) -> String {
    let rounded = magnitude.rounded(places.saturating_sub(magnitude.exponent()));
    let exponent = rounded.exponent();
    let mantissa = written(&rounded.shifted(exponent.saturating_neg()));
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}E{sign}{:0width$}", exponent.unsigned_abs(), width = EXPONENT_FIGURES)
}
