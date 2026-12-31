use std::collections::BTreeSet;
use std::time::Duration;

use sift_convert::{CONVERT_DEADLINE, MEMORY_CAP};

pub const ENGINE_IDLE: Duration = Duration::from_mins(5);
const DOOR_ANSWER: Duration = Duration::from_secs(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Readable {
    Pdf,
    Word,
    Powerpoint,
    Excel,
    Web,
    Mail,
    Archives,
}

impl Readable {
    pub const EVERY: [Self; 7] =
        [Self::Pdf, Self::Word, Self::Powerpoint, Self::Excel, Self::Web, Self::Mail, Self::Archives];

    const fn bit(self) -> u8 {
        match self {
            Self::Pdf => 1,
            Self::Word => 1 << 1,
            Self::Powerpoint => 1 << 2,
            Self::Excel => 1 << 3,
            Self::Web => 1 << 4,
            Self::Mail => 1 << 5,
            Self::Archives => 1 << 6,
        }
    }

    #[must_use]
    pub const fn kinds(self) -> &'static [&'static str] {
        match self {
            Self::Pdf => &["pdf"],
            Self::Word => &["word", "rich-text", "open-text"],
            Self::Powerpoint => &["powerpoint", "open-deck"],
            Self::Excel => &["excel", "open-sheet"],
            Self::Web => &["html", "saved-page"],
            Self::Mail => &["mail", "outlook"],
            Self::Archives => &["zip", "tar", "gzip"],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    mask: u8,
}

impl LeftOut {
    #[must_use]
    pub const fn holds(self, readable: Readable) -> bool {
        self.mask & readable.bit() != 0
    }

    pub const fn leave(&mut self, readable: Readable) {
        self.mask |= readable.bit();
    }

    pub const fn take(&mut self, readable: Readable) {
        self.mask &= !readable.bit();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tuning {
    pub engine_idle: Duration,
    pub door_answer: Duration,
    pub file_patience: Duration,
    pub convert_memory: u64,
    pub unread: LeftOut,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            engine_idle: ENGINE_IDLE,
            door_answer: DOOR_ANSWER,
            file_patience: CONVERT_DEADLINE,
            convert_memory: MEMORY_CAP,
            unread: LeftOut::default(),
        }
    }
}

impl Tuning {
    #[must_use]
    pub fn unread_kinds(&self) -> BTreeSet<&'static str> {
        let left = Readable::EVERY.iter().filter(|readable| self.unread.holds(**readable));
        left.flat_map(|readable| readable.kinds().iter().copied()).collect()
    }
}
