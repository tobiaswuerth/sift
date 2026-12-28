use sift_plan::hosting::ModelId;

use crate::{DESCRIBING, PAGE, RANKING, READING, TEXT};

use super::tables::HUGE;

#[derive(Clone, Copy)]
pub(crate) struct Bulk {
    pub(crate) model: ModelId,
    pub(crate) at: u64,
    pub(crate) seconds: u64,
    pub(crate) worth: f64,
}

pub(crate) struct Workload {
    pub(crate) name: &'static str,
    pub(crate) bulk: &'static [Bulk],
    pub(crate) searches: &'static [u64],
}

const fn bulk(model: ModelId, at: u64, seconds: u64, worth: f64) -> Bulk {
    Bulk { model, at, seconds, worth }
}

const fn work(name: &'static str, bulk: &'static [Bulk], searches: &'static [u64]) -> Workload {
    Workload { name, bulk, searches }
}

const ALL: &[Bulk] = &[
    bulk(TEXT, 0, 6, 400.0),
    bulk(PAGE, 0, 6, 100.0),
    bulk(READING, 0, 6, 300.0),
    bulk(DESCRIBING, 0, 6, 100.0),
    bulk(RANKING, 0, 6, 10.0),
    bulk(HUGE, 0, 2, 10.0),
];

const WAVES: &[Bulk] = &[
    bulk(READING, 0, 2, 100.0),
    bulk(TEXT, 0, 2, 100.0),
    bulk(PAGE, 12, 2, 50.0),
    bulk(DESCRIBING, 25, 2, 80.0),
    bulk(TEXT, 25, 2, 200.0),
    bulk(READING, 40, 2, 100.0),
    bulk(PAGE, 70, 2, 50.0),
    bulk(HUGE, 12, 2, 10.0),
];

const WORTHS: &[Bulk] = &[
    bulk(TEXT, 0, 6, 500.0),
    bulk(READING, 0, 6, 5.0),
    bulk(DESCRIBING, 0, 6, 500.0),
    bulk(PAGE, 0, 6, 5.0),
    bulk(RANKING, 0, 3, 1.0),
];

const LONG: &[Bulk] = &[bulk(TEXT, 0, 6, 400.0), bulk(READING, 0, 6, 100.0), bulk(DESCRIBING, 0, 4, 100.0)];

pub(crate) const WORKLOADS: [Workload; 14] = [
    work("text alone", &[bulk(TEXT, 0, 9, 100.0)], &[]),
    work("reading alone", &[bulk(READING, 0, 9, 100.0)], &[]),
    work("all at once", ALL, &[]),
    work("waves", WAVES, &[]),
    work("worths apart", WORTHS, &[]),
    work("searches every second", LONG, &[5, 6, 7, 8, 9, 10, 11, 12]),
    work("searches every 30 s", LONG, &[5, 35, 65, 95]),
    work("searches every 120 s", LONG, &[5, 125, 245]),
    work("searches every 400 s", ALL, &[5, 405, 805]),
    work("idle searches every second", &[], &[1, 2, 3, 4, 5, 6]),
    work("idle searches every 30 s", &[], &[1, 31, 61]),
    work("idle searches every 120 s", &[], &[1, 121, 241]),
    work("idle searches every 400 s", &[], &[1, 401, 801]),
    work("cold search then work", &[bulk(TEXT, 3, 3, 100.0), bulk(PAGE, 3, 3, 50.0)], &[0]),
];

#[derive(Clone, Copy)]
pub(crate) struct Models {
    pub(crate) name: &'static str,
    pub(crate) offered: &'static [ModelId],
}

pub(crate) const SETS: [Models; 4] = [
    Models { name: "all", offered: &[TEXT, RANKING, PAGE, READING, DESCRIBING] },
    Models { name: "search only", offered: &[TEXT, RANKING] },
    Models { name: "pages without describing", offered: &[TEXT, RANKING, PAGE, READING] },
    Models { name: "all and one that fits no card", offered: &[TEXT, RANKING, PAGE, READING, DESCRIBING, HUGE] },
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guessed {
    Exact,
    Mixed,
    Slow,
    Fast,
    Large,
    Small,
}

pub(crate) const GUESSES: [Guessed; 5] = [Guessed::Mixed, Guessed::Slow, Guessed::Fast, Guessed::Large, Guessed::Small];
