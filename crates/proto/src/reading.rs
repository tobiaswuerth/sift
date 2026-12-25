use std::time::Duration;

use sift_core::num::wide;
use sift_core::page::{PageEnd, PageTask};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;
use crate::page::{Picture, read_picture, write_picture};

pub const MOST_PAGE_TEXT: u64 = 256 << 10;
pub const MOST_PLACES: u32 = 64;
pub const SCAN_LONGEST: u16 = 16_384;
pub const SIGN_EVERY: Duration = Duration::from_secs(1);
pub const MOST_SILENT: Duration = Duration::from_secs(30);

const KIND_LOOK: u8 = 0;
const KIND_SEEN: u8 = 1;
const KIND_ALIVE: u8 = 2;
const KIND_TAKE_BACK: u8 = 3;
const KIND_HEARD: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageText {
    pub text: String,
    pub end: PageEnd,
}

impl PageText {
    #[must_use]
    pub fn lettered(&self) -> bool {
        self.text.contains(char::is_alphanumeric)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageAtWork {
    pub id: u64,
    pub tokens: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadingPlaces {
    pub count: u32,
    pub longest: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageMessage {
    Look { id: u64, task: PageTask, picture: Picture },
    Seen { id: u64, seen: PageText },
    Alive { pages: Vec<PageAtWork> },
    TakeBack { id: u64 },
    Heard,
}

pub(crate) fn write_places(writer: &mut Writer, places: ReadingPlaces) {
    writer.number(u64::from(places.count));
    writer.number(u64::from(places.longest));
}

pub(crate) fn read_places(reader: &mut Reader<'_>) -> Result<ReadingPlaces, Damaged> {
    let places = ReadingPlaces { count: reader.small()?, longest: u16::try_from(reader.small()?)? };
    let made = (1..=MOST_PLACES).contains(&places.count) && places.longest > 0;
    if made { Ok(places) } else { Err(Damaged) }
}

pub(crate) fn write_reading(writer: &mut Writer, message: &PageMessage) {
    match message {
        PageMessage::Look { id, task, picture } => {
            writer.byte(KIND_LOOK);
            writer.number(*id);
            writer.byte(task.tag());
            write_picture(writer, picture);
        }
        PageMessage::Seen { id, seen } => {
            writer.byte(KIND_SEEN);
            writer.number(*id);
            writer.byte(seen.end.tag());
            writer.text(&seen.text);
        }
        PageMessage::Alive { pages } => {
            writer.byte(KIND_ALIVE);
            writer.number(wide(pages.len()));
            for page in pages {
                writer.number(page.id);
                writer.number(u64::from(page.tokens));
            }
        }
        PageMessage::TakeBack { id } => {
            writer.byte(KIND_TAKE_BACK);
            writer.number(*id);
        }
        PageMessage::Heard => writer.byte(KIND_HEARD),
    }
}

pub(crate) fn read_reading(reader: &mut Reader<'_>) -> Result<PageMessage, Damaged> {
    match reader.byte()? {
        KIND_LOOK => Ok(PageMessage::Look {
            id: reader.number()?,
            task: PageTask::of(reader.byte()?)?,
            picture: read_picture(reader)?,
        }),
        KIND_SEEN => Ok(PageMessage::Seen { id: reader.number()?, seen: read_text(reader)? }),
        KIND_ALIVE => Ok(PageMessage::Alive { pages: read_listed(reader, u64::from(MOST_PLACES), read_at_work)? }),
        KIND_TAKE_BACK => Ok(PageMessage::TakeBack { id: reader.number()? }),
        KIND_HEARD => Ok(PageMessage::Heard),
        _ => Err(Damaged),
    }
}

fn read_at_work(reader: &mut Reader<'_>) -> Result<PageAtWork, Damaged> {
    Ok(PageAtWork { id: reader.number()?, tokens: reader.small()? })
}

fn read_text(reader: &mut Reader<'_>) -> Result<PageText, Damaged> {
    let end = PageEnd::of(reader.byte()?)?;
    let text = reader.text()?;
    if wide(text.len()) > MOST_PAGE_TEXT { Err(Damaged) } else { Ok(PageText { text: text.to_owned(), end }) }
}
