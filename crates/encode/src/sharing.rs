use sift_core::num::real;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uptake {
    Unable,
    Full,
    Room,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkOffer {
    pub taking: Uptake,
    pub stands: bool,
    pub outstanding: u64,
    pub each: Option<f64>,
}

impl LinkOffer {
    fn ends(&self, units: u64) -> Option<f64> {
        self.each.map(|each| real(self.outstanding.saturating_add(units)) * each)
    }
}

#[must_use]
pub fn bulk_taker(offers: &[LinkOffer], piece: u64, backlog: u64) -> Option<usize> {
    let roomy = || offers.iter().enumerate().filter(|(_, offer)| offer.taking == Uptake::Room);
    if let Some((unmeasured, _)) = roomy().find(|(_, offer)| offer.each.is_none()) {
        return Some(unmeasured);
    }
    let whole = piece.saturating_add(backlog);
    let able = offers.iter().filter(|offer| offer.taking != Uptake::Unable);
    let alone = able.filter_map(|offer| offer.ends(whole)).min_by(f64::total_cmp)?;
    let soonest = roomy().filter_map(|(at, offer)| offer.ends(piece).map(|ends| (at, ends)));
    let (taker, ends) = soonest.min_by(|one, other| one.1.total_cmp(&other.1))?;
    (ends <= alone).then_some(taker)
}

#[must_use]
pub fn search_taker(offers: &[LinkOffer], piece: u64) -> Option<usize> {
    let ranked = |(at, offer): (usize, &LinkOffer)| {
        let ends = offer.ends(piece).unwrap_or(f64::INFINITY);
        (at, !offer.stands, ends)
    };
    let best = offers.iter().enumerate().filter(|(_, offer)| offer.taking != Uptake::Unable).map(ranked);
    best.min_by(|one, other| one.1.cmp(&other.1).then(one.2.total_cmp(&other.2))).map(|(at, ..)| at)
}
