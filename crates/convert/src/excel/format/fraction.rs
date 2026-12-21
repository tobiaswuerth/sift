use super::digits::Ratio;
use crate::excel::reference::RADIX;

const MOST_BOTTOM_FIGURES: u32 = 7;

pub(super) fn largest(figures: usize) -> u128 {
    let figures = u32::try_from(figures).unwrap_or(u32::MAX).clamp(1, MOST_BOTTOM_FIGURES);
    u128::from(RADIX).checked_pow(figures).map_or(u128::MAX, |power| power.saturating_sub(1))
}

pub(super) fn fixed(part: &Ratio, bottom: u128) -> Option<Ratio> {
    let doubled = part.top.checked_mul(bottom)?.checked_mul(2)?.checked_add(part.bottom)?;
    Some(Ratio { top: doubled.checked_div(part.bottom.checked_mul(2)?)?, bottom })
}

pub(super) fn nearest(part: &Ratio, most: u128) -> Option<Ratio> {
    let common = divisor(part.top, part.bottom);
    let reduced = Ratio { top: part.top.checked_div(common)?, bottom: part.bottom.checked_div(common)? };
    if reduced.bottom <= most {
        return Some(reduced);
    }
    let mut lower = Ratio { top: 0, bottom: 1 };
    let mut upper = Ratio { top: 1, bottom: 0 };
    let mut rest = reduced;
    loop {
        let step = rest.top.checked_div(rest.bottom)?;
        let bottom = lower.bottom.checked_add(step.checked_mul(upper.bottom)?)?;
        if bottom > most {
            break;
        }
        let next = Ratio { top: lower.top.checked_add(step.checked_mul(upper.top)?)?, bottom };
        lower = std::mem::replace(&mut upper, next);
        rest = Ratio { top: rest.bottom, bottom: rest.top.checked_sub(step.checked_mul(rest.bottom)?)? };
    }
    let times = most.checked_sub(lower.bottom)?.checked_div(upper.bottom)?;
    let between = Ratio {
        top: lower.top.checked_add(times.checked_mul(upper.top)?)?,
        bottom: lower.bottom.checked_add(times.checked_mul(upper.bottom)?)?,
    };
    let nearer = distance(&upper, &reduced)?.at_most(&distance(&between, &reduced)?)?;
    Some(if nearer { upper } else { between })
}

fn distance(guess: &Ratio, exact: &Ratio) -> Option<Ratio> {
    let apart = guess.top.checked_mul(exact.bottom)?.abs_diff(exact.top.checked_mul(guess.bottom)?);
    Some(Ratio { top: apart, bottom: guess.bottom })
}

fn divisor(first: u128, second: u128) -> u128 {
    let (mut larger, mut smaller) = (first.max(second), first.min(second));
    while let Some(rest) = larger.checked_rem(smaller) {
        (larger, smaller) = (smaller, rest);
    }
    larger.max(1)
}
