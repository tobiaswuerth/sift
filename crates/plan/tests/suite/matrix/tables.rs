use std::time::Duration;

use sift_plan::hosting::{DeviceId, DevicePlace, ModelId};

use crate::{DESCRIBING, PAGE, RANKING, READING, TEXT, card};

pub(crate) const HUGE: ModelId = ModelId(5);
pub(crate) const PROCESSOR: DeviceId = DeviceId { machine: 0, place: DevicePlace::Processor };
pub(crate) const PROCESSOR_SLOWER: f64 = 20.0;
pub(crate) const PROCESSOR_LOAD: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub(crate) struct Grade {
    pub(crate) size: u32,
    pub(crate) tenths: u64,
    pub(crate) a_second: f64,
    pub(crate) load: u64,
}

pub(crate) struct Make {
    pub(crate) model: ModelId,
    pub(crate) searched: bool,
    pub(crate) call: u64,
    pub(crate) grades: &'static [Grade],
}

const fn grade(size: u32, tenths: u64, a_second: f64, load: u64) -> Grade {
    Grade { size, tenths, a_second, load }
}

pub(crate) const MAKES: [Make; 6] = [
    Make {
        model: TEXT,
        searched: true,
        call: 600_000,
        grades: &[grade(8, 17, 150_000.0, 2), grade(16, 30, 260_000.0, 3), grade(32, 54, 377_000.0, 4)],
    },
    Make { model: PAGE, searched: false, call: 40, grades: &[grade(4, 22, 12.0, 4), grade(8, 38, 20.0, 5)] },
    Make {
        model: READING,
        searched: false,
        call: 26_000,
        grades: &[grade(4, 50, 6_000.0, 6), grade(8, 75, 9_500.0, 7), grade(16, 101, 13_000.0, 8)],
    },
    Make {
        model: DESCRIBING,
        searched: false,
        call: 3_000,
        grades: &[grade(1, 81, 900.0, 8), grade(2, 111, 1_500.0, 10)],
    },
    Make {
        model: RANKING,
        searched: true,
        call: 80_000,
        grades: &[grade(10, 9, 30_000.0, 2), grade(20, 20, 50_000.0, 3)],
    },
    Make { model: HUGE, searched: false, call: 100, grades: &[grade(1, 600, 100.0, 20)] },
];

pub(crate) fn make(model: ModelId) -> &'static Make {
    MAKES.iter().find(|make| make.model == model).unwrap_or(&MAKES[0])
}

#[derive(Clone, Copy)]
pub(crate) enum Churn {
    Steady,
    Held { card: u32, thirds: u64 },
    Filled { card: u32, spare: u64 },
    Taken { card: u32, thirds: u64, at: u64, back: u64 },
    Comes { card: u32, gigabytes: u64, at: u64 },
    Goes { card: u32, at: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    Every,
    CardsAlone,
}

pub(crate) struct Rig {
    pub(crate) name: &'static str,
    pub(crate) cards: &'static [u64],
    pub(crate) processor: Option<u64>,
    pub(crate) reading: Reading,
    pub(crate) churn: Churn,
}

const fn rig(name: &'static str, cards: &'static [u64], processor: Option<u64>, churn: Churn) -> Rig {
    Rig { name, cards, processor, reading: Reading::Every, churn }
}

const fn unread(name: &'static str, cards: &'static [u64], processor: u64) -> Rig {
    Rig { name, cards, processor: Some(processor), reading: Reading::CardsAlone, churn: Churn::Steady }
}

pub(crate) const SINGLES: [Rig; 7] = [
    rig("4", &[4], None, Churn::Steady),
    rig("6", &[6], None, Churn::Steady),
    rig("8", &[8], None, Churn::Steady),
    rig("12", &[12], None, Churn::Steady),
    rig("16", &[16], None, Churn::Steady),
    rig("24", &[24], None, Churn::Steady),
    rig("48", &[48], None, Churn::Steady),
];

pub(crate) const SEVERAL: [Rig; 6] = [
    rig("24+24", &[24, 24], None, Churn::Steady),
    rig("24+8", &[24, 8], None, Churn::Steady),
    rig("12+4", &[12, 4], None, Churn::Steady),
    rig("24+12+8", &[24, 12, 8], None, Churn::Steady),
    rig("processor", &[], Some(32), Churn::Steady),
    rig("8+processor", &[8], Some(32), Churn::Steady),
];

pub(crate) const UNREAD: [Rig; 3] = [
    unread("processor of 16 unread", &[], 16),
    unread("processor of 32 unread", &[], 32),
    unread("8+processor of 16 unread", &[8], 16),
];

pub(crate) const CHURNING: [Rig; 9] = [
    rig("8 third held", &[8], None, Churn::Held { card: 0, thirds: 1 }),
    rig("24 two thirds held", &[24], None, Churn::Held { card: 0, thirds: 2 }),
    rig("24+8 two thirds of the first held", &[24, 8], None, Churn::Held { card: 0, thirds: 2 }),
    rig("24 third taken", &[24], None, Churn::Taken { card: 0, thirds: 1, at: 9, back: 45 }),
    rig("24 two thirds taken", &[24], None, Churn::Taken { card: 0, thirds: 2, at: 9, back: 45 }),
    rig("12+4 taken", &[12, 4], None, Churn::Taken { card: 0, thirds: 2, at: 9, back: 45 }),
    rig("8 and a 24 that comes", &[8], None, Churn::Comes { card: 1, gigabytes: 24, at: 15 }),
    rig("24+8 the 24 goes", &[24, 8], None, Churn::Goes { card: 0, at: 15 }),
    rig("24+8 the 8 goes", &[24, 8], None, Churn::Goes { card: 1, at: 15 }),
];

pub(crate) const BARE: [Rig; 2] =
    [rig("processor of 4", &[], Some(4), Churn::Steady), rig("processor of 1024", &[], Some(1024), Churn::Steady)];

pub(crate) const LONE: [Rig; 2] = [rig("2", &[2], None, Churn::Steady), rig("1024", &[1024], None, Churn::Steady)];

pub(crate) const MANY: [Rig; 4] = [
    rig("2x24", &[24; 2], None, Churn::Steady),
    rig("4x24", &[24; 4], None, Churn::Steady),
    rig("8x24", &[24; 8], None, Churn::Steady),
    rig("16x24", &[24; 16], None, Churn::Steady),
];

pub(crate) const MIXED: [Rig; 3] = [
    rig("4+48", &[4, 48], None, Churn::Steady),
    rig("2+24+processor", &[2, 24], Some(32), Churn::Steady),
    rig("48+12+4", &[48, 12, 4], None, Churn::Steady),
];

pub(crate) const FILLED: [Rig; 3] = [
    rig("24 with 5 free", &[24], None, Churn::Filled { card: 0, spare: 5 }),
    rig("24 with 2 free", &[24], None, Churn::Filled { card: 0, spare: 2 }),
    rig("8 with 1 free+processor", &[8], Some(32), Churn::Filled { card: 0, spare: 1 }),
];

pub(crate) const fn gigabytes(count: u64) -> u64 {
    count.saturating_mul(crate::GB)
}

pub(crate) fn cards(rig: &Rig) -> impl Iterator<Item = (DeviceId, u64)> {
    let numbered = (0_u32..).zip(rig.cards.iter());
    let processor = rig.processor.map(|size| (PROCESSOR, gigabytes(size)));
    numbered.map(|(number, size)| (card(number), gigabytes(*size))).chain(processor)
}
