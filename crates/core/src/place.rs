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
    Sheet { name: String, first: u32, last: u32 },
}

impl Place {
    #[must_use]
    pub const fn kind(&self) -> PlaceKind {
        match self {
            Self::Page(_) => PlaceKind::Page,
            Self::Slide(_) => PlaceKind::Slide,
            Self::Sheet { .. } => PlaceKind::Sheet,
        }
    }

    #[must_use]
    pub const fn number(&self) -> Option<u32> {
        match self {
            Self::Page(number) | Self::Slide(number) => Some(*number),
            Self::Sheet { .. } => None,
        }
    }

    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Page(number) => format!("p{number}"),
            Self::Slide(number) => format!("s{number}"),
            Self::Sheet { name, first, last } => format!("sheet/{name}/{first}-{last}"),
        }
    }

    #[must_use]
    pub fn covers(&self, held: &Self) -> bool {
        let Self::Sheet { name, first, last } = self else { return self == held };
        let Self::Sheet { name: other, first: from, last: to } = held else { return false };
        name == other && first <= to && from <= last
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
        Some(Place::Sheet { name, first, last }) => {
            writer.byte(SHEET);
            writer.text(name);
            writer.number(u64::from(*first));
            writer.number(u64::from(*last));
        }
    }
}

pub fn read(reader: &mut Reader<'_>) -> Result<Option<Place>, Damaged> {
    match reader.byte()? {
        NO_PLACE => Ok(None),
        PAGE => Ok(Some(Place::Page(reader.small()?))),
        SLIDE => Ok(Some(Place::Slide(reader.small()?))),
        SHEET => {
            let (name, first, last) = (reader.text()?.to_owned(), reader.small()?, reader.small()?);
            if first == 0 || first > last {
                return Err(Damaged);
            }
            Ok(Some(Place::Sheet { name, first, last }))
        }
        _ => Err(Damaged),
    }
}
