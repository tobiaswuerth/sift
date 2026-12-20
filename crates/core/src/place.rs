use crate::wire::{Damaged, Reader, Writer};

const NO_PLACE: u8 = 0;
const PAGE: u8 = 1;
const SLIDE: u8 = 2;
const SHEET: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlaceKind {
    Page,
    Slide,
    Sheet,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Page(u32),
    Slide(u32),
    Sheet(String),
}

impl Place {
    #[must_use]
    pub const fn kind(&self) -> PlaceKind {
        match self {
            Self::Page(_) => PlaceKind::Page,
            Self::Slide(_) => PlaceKind::Slide,
            Self::Sheet(_) => PlaceKind::Sheet,
        }
    }

    #[must_use]
    pub const fn number(&self) -> Option<u32> {
        match self {
            Self::Page(number) | Self::Slide(number) => Some(*number),
            Self::Sheet(_) => None,
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Page(number) => format!("p{number}"),
            Self::Slide(number) => format!("s{number}"),
            Self::Sheet(name) => format!("sheet/{name}"),
        }
    }
}

pub fn write(writer: &mut Writer, place: Option<&Place>) {
    match place {
        None => writer.byte(NO_PLACE),
        Some(Place::Page(number)) => {
            writer.byte(PAGE);
            writer.number(u64::from(*number));
        }
        Some(Place::Slide(number)) => {
            writer.byte(SLIDE);
            writer.number(u64::from(*number));
        }
        Some(Place::Sheet(name)) => {
            writer.byte(SHEET);
            writer.text(name);
        }
    }
}

pub fn read(reader: &mut Reader<'_>) -> Result<Option<Place>, Damaged> {
    match reader.byte()? {
        NO_PLACE => Ok(None),
        PAGE => Ok(Some(Place::Page(reader.small()?))),
        SLIDE => Ok(Some(Place::Slide(reader.small()?))),
        SHEET => Ok(Some(Place::Sheet(reader.text()?.to_owned()))),
        _ => Err(Damaged),
    }
}
