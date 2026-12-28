use crate::wire::Damaged;

const CAUSE_WORDLESS: u8 = 0;
const CAUSE_UNSEEN: u8 = 1;
const CAUSE_GARBLED: u8 = 2;
const CAUSE_PICTURED: u8 = 3;
const CAUSE_FIGURE: u8 = 4;

const TASK_PAGE: u8 = 0;
const TASK_FIGURE: u8 = 1;

const DECODED_TEXT: u8 = 0;
const DECODED_TABLE: u8 = 1;
const DECODED_FORMULA: u8 = 2;
const DECODED_CHART: u8 = 3;
const DECODED_PICTURE: u8 = 4;

const END_WHOLE: u8 = 0;
const END_AT_BOUND: u8 = 1;
const END_IN_LOOP: u8 = 2;

const CAUSES: [ReadingCause; 5] =
    [ReadingCause::Wordless, ReadingCause::Unseen, ReadingCause::Garbled, ReadingCause::Pictured, ReadingCause::Figure];
const TASKS: [PageTask; 2] = [PageTask::Page, PageTask::Figure];
const ENDS: [PageEnd; 3] = [PageEnd::Whole, PageEnd::AtBound, PageEnd::InLoop];

pub const AREA_PARTS: u8 = 128;
pub const HEADER_END: char = '\u{2}';
pub const FOOTER_BEGIN: char = '\u{3}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageArea {
    left: u8,
    bottom: u8,
    right: u8,
    top: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageView {
    pub page: u32,
    pub part: u32,
    pub area: PageArea,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadingCause {
    Wordless,
    Unseen,
    Garbled,
    Pictured,
    Figure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageToRead {
    pub view: PageView,
    pub cause: ReadingCause,
    pub above: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageTask {
    Page,
    Figure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DecoderTask {
    Text,
    Table,
    Formula,
    Chart,
    Picture,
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
            Self::Figure => CAUSE_FIGURE,
        }
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        named(&CAUSES, Self::tag, tag)
    }
}

impl PageArea {
    pub const WHOLE: Self = Self { left: 0, bottom: 0, right: AREA_PARTS, top: AREA_PARTS };

    #[must_use]
    pub const fn new(left: u8, bottom: u8, right: u8, top: u8) -> Option<Self> {
        let within = right <= AREA_PARTS && top <= AREA_PARTS;
        if left < right && bottom < top && within { Some(Self { left, bottom, right, top }) } else { None }
    }

    #[must_use]
    pub const fn left(self) -> u8 {
        self.left
    }

    #[must_use]
    pub const fn bottom(self) -> u8 {
        self.bottom
    }

    #[must_use]
    pub const fn right(self) -> u8 {
        self.right
    }

    #[must_use]
    pub const fn top(self) -> u8 {
        self.top
    }

    #[must_use]
    pub const fn wide(self) -> u8 {
        self.right.saturating_sub(self.left)
    }

    #[must_use]
    pub const fn high(self) -> u8 {
        self.top.saturating_sub(self.bottom)
    }

    #[must_use]
    pub fn size(self) -> u32 {
        u32::from(self.wide()).saturating_mul(u32::from(self.high()))
    }

    #[must_use]
    pub fn widened(self, by: u8) -> Self {
        Self {
            left: self.left.saturating_sub(by),
            bottom: self.bottom.saturating_sub(by),
            right: self.right.saturating_add(by).min(AREA_PARTS),
            top: self.top.saturating_add(by).min(AREA_PARTS),
        }
    }
}

impl PageView {
    #[must_use]
    pub const fn whole(page: u32) -> Self {
        Self { page, part: 0, area: PageArea::WHOLE }
    }

    #[must_use]
    pub const fn task(&self) -> PageTask {
        if self.part == 0 { PageTask::Page } else { PageTask::Figure }
    }
}

impl PageToRead {
    #[must_use]
    pub const fn whole(page: u32, cause: ReadingCause) -> Self {
        Self { view: PageView::whole(page), cause, above: 0 }
    }
}

impl PageTask {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Page => TASK_PAGE,
            Self::Figure => TASK_FIGURE,
        }
    }

    pub fn of(tag: u8) -> Result<Self, Damaged> {
        named(&TASKS, Self::tag, tag)
    }
}

impl DecoderTask {
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Text => DECODED_TEXT,
            Self::Table => DECODED_TABLE,
            Self::Formula => DECODED_FORMULA,
            Self::Chart => DECODED_CHART,
            Self::Picture => DECODED_PICTURE,
        }
    }

    pub const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            DECODED_TEXT => Ok(Self::Text),
            DECODED_TABLE => Ok(Self::Table),
            DECODED_FORMULA => Ok(Self::Formula),
            DECODED_CHART => Ok(Self::Chart),
            DECODED_PICTURE => Ok(Self::Picture),
            _ => Err(Damaged),
        }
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
