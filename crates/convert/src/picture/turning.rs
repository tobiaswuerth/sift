use sift_core::num::{at, far};
use sift_proto::page::DrawnPage;

use crate::picture::ink::COLOURS;

pub(crate) const EXIF_NAME: &[u8] = b"Exif\0\0";
const ORIENTATION: u16 = 0x0112;
const ENTRY_BYTES: usize = 12;
const UPRIGHT: &[Reflection] = &[];
pub(crate) const FROM_BELOW: &[Reflection] = &[Reflection::Flip];
const TURNS: [&[Reflection]; 8] = [
    UPRIGHT,
    &[Reflection::Mirror],
    &[Reflection::Mirror, Reflection::Flip],
    FROM_BELOW,
    &[Reflection::Transpose],
    &[Reflection::Transpose, Reflection::Mirror],
    &[Reflection::Transpose, Reflection::Mirror, Reflection::Flip],
    &[Reflection::Transpose, Reflection::Flip],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reflection {
    Mirror,
    Flip,
    Transpose,
}

pub(crate) fn turned(page: DrawnPage, reflections: &[Reflection]) -> DrawnPage {
    reflections.iter().fold(page, |page, reflection| turn(&page, *reflection))
}

fn turn(page: &DrawnPage, reflection: Reflection) -> DrawnPage {
    let line = at(page.width);
    let pixels = page.pixels.as_chunks::<COLOURS>().0;
    let turned: Vec<[u8; COLOURS]> = match reflection {
        Reflection::Mirror => pixels.chunks(line).flat_map(|row| row.iter().rev()).copied().collect(),
        Reflection::Flip => pixels.chunks(line).rev().flatten().copied().collect(),
        Reflection::Transpose => {
            (0..line).flat_map(|column| pixels.iter().skip(column).step_by(line)).copied().collect()
        }
    };
    let sides = if reflection == Reflection::Transpose { [page.height, page.width] } else { [page.width, page.height] };
    DrawnPage { number: page.number, width: sides[0], height: sides[1], pixels: turned.into_flattened() }
}

pub(crate) fn upright(orientation: u64) -> &'static [Reflection] {
    let place = orientation.checked_sub(1).map(far);
    place.and_then(|place| TURNS.get(place)).copied().unwrap_or(UPRIGHT)
}

pub(crate) fn recorded(exif: Option<&[u8]>) -> &'static [Reflection] {
    exif.and_then(orientation).map_or(UPRIGHT, |orientation| upright(u64::from(orientation)))
}

fn orientation(exif: &[u8]) -> Option<u16> {
    let file = exif.strip_prefix(EXIF_NAME).unwrap_or(exif);
    let (order, _) = file.split_first_chunk::<2>()?;
    let least_first = match order {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let half = |bytes: [u8; 2]| if least_first { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) };
    let start = *file.get(4..)?.first_chunk::<4>()?;
    let start = at(if least_first { u32::from_le_bytes(start) } else { u32::from_be_bytes(start) });
    let (count, entries) = file.get(start..)?.split_first_chunk::<2>()?;
    let mut entries = entries.as_chunks::<ENTRY_BYTES>().0.iter().take(usize::from(half(*count)));
    entries.find_map(|[first, second, .., high, low, _, _]| {
        (half([*first, *second]) == ORIENTATION).then(|| half([*high, *low]))
    })
}
