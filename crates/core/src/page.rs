use crate::wire::Damaged;

const CAUSE_WORDLESS: u8 = 0;
const CAUSE_UNSEEN: u8 = 1;
const CAUSE_GARBLED: u8 = 2;
const CAUSE_PICTURED: u8 = 3;

const TASK_PAGE: u8 = 0;

const END_WHOLE: u8 = 0;
const END_AT_BOUND: u8 = 1;
const END_IN_LOOP: u8 = 2;

const CAUSES: [ReadingCause; 4] =
    [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured];
const TASKS: [PageTask; 1] = [PageTask::Page];
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadingCause {
    Wordless,
    Unseen,
    Garbled,
    Pictured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageToRead {
    pub number: u32,
    pub cause: ReadingCause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageTask {
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEnd {
    Whole,
    AtBound,
    InLoop,
}

impl ReadingCause {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Wordless => CAUSE_WORDLESS,
            Self::Unseen => CAUSE_UNSEEN,
            Self::Garbled => CAUSE_GARBLED,
            Self::Pictured => CAUSE_PICTURED,
        }
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        named(&CAUSES, Self::tag, tag)
    }
}

impl PageTask {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Page => TASK_PAGE,
        }
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        named(&TASKS, Self::tag, tag)
    }
}

impl PageEnd {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Whole => END_WHOLE,
            Self::AtBound => END_AT_BOUND,
            Self::InLoop => END_IN_LOOP,
        }
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        named(&ENDS, Self::tag, tag)
    }
}

fn named<T: Copy>(every: &[T], tag: impl Fn(T) -> u8, wanted: u8) -> Result<T, Damaged> {
    every.iter().copied().find(|each| tag(*each) == wanted).ok_or(Damaged)
}
