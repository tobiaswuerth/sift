use std::ops::Range;

use sift_core::num::at;

use crate::fault::ConvertFault;

const RICH_HEADER: usize = 16;
const RICH_PACKED_SIZE: Range<usize> = 0..4;
const RICH_RAW_SIZE: Range<usize> = 4..8;
const RICH_KIND: Range<usize> = 8..12;
const RICH_COUNTED_HEADER: usize = 12;
const RICH_PACKED: &[u8] = b"LZFu";
const RICH_STORED: &[u8] = b"MELA";
const RICH_WINDOW: usize = 4096;
const MOST_RICH: usize = 64 << 20;
const RICH_SHORTEST: usize = 2;
const RICH_LENGTH_BITS: u16 = 4;
const RICH_LENGTH_MASK: u16 = 0xF;
const RICH_FLAGS: [u8; 8] = [1, 2, 4, 8, 16, 32, 64, 128];
const RICH_PRIMED: &[u8] =
    b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \
\\fdecor MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \
\\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";
const NO_RICH_BODY: &str = "holds a rich text body that cannot be unpacked";

struct RichStream {
    written: Vec<u8>,
}

impl RichStream {
    const fn place(&self) -> usize {
        wrapped(self.written.len())
    }

    fn repeat(&mut self, from: usize, count: usize) {
        for step in 0..count {
            let last = self.written.len().saturating_sub(1);
            let behind =
                wrapped(wrapped(last).saturating_add(RICH_WINDOW).saturating_sub(wrapped(from.saturating_add(step))));
            let byte = last.checked_sub(behind).and_then(|place| self.written.get(place)).copied().unwrap_or(0);
            self.written.push(byte);
        }
    }

    fn run<'a>(&mut self, flags: u8, packed: &'a [u8]) -> Option<&'a [u8]> {
        let mut rest = packed;
        for flag in RICH_FLAGS {
            if flags & flag == 0 {
                let (byte, after) = rest.split_first()?;
                self.written.push(*byte);
                rest = after;
                continue;
            }
            let (pair, after) = rest.split_first_chunk::<2>()?;
            let reference = u16::from_be_bytes(*pair);
            let from = usize::from(reference >> RICH_LENGTH_BITS);
            if from == self.place() {
                return None;
            }
            self.repeat(from, usize::from(reference & RICH_LENGTH_MASK).saturating_add(RICH_SHORTEST));
            rest = after;
        }
        Some(rest)
    }
}

const fn wrapped(place: usize) -> usize {
    place % RICH_WINDOW
}

fn stated(head: &[u8], field: Range<usize>) -> Option<usize> {
    head.get(field).and_then(|size| size.first_chunk::<4>()).map(|size| at(u32::from_le_bytes(*size)))
}

pub(crate) fn unpacked(bytes: &[u8]) -> Result<Vec<u8>, ConvertFault> {
    let refused = || ConvertFault::Refused(NO_RICH_BODY.to_owned());
    let (head, rest) = bytes.split_at_checked(RICH_HEADER).ok_or_else(refused)?;
    let most = stated(head, RICH_RAW_SIZE).filter(|size| *size <= MOST_RICH).ok_or_else(refused)?;
    let packed = stated(head, RICH_PACKED_SIZE).map_or(0, |size| size.saturating_sub(RICH_COUNTED_HEADER));
    let body = rest.get(..packed).unwrap_or(rest);
    match head.get(RICH_KIND) {
        Some(kind) if kind == RICH_STORED => Ok(body.get(..most).unwrap_or(body).to_vec()),
        Some(kind) if kind == RICH_PACKED => {
            let mut stream = RichStream { written: RICH_PRIMED.to_vec() };
            let mut left = body;
            let room = most.saturating_add(RICH_PRIMED.len());
            while let Some((flags, after)) = left.split_first().filter(|_| stream.written.len() < room) {
                let Some(next) = stream.run(*flags, after) else { break };
                left = next;
            }
            stream.written.truncate(room);
            Ok(stream.written.split_off(RICH_PRIMED.len()))
        }
        _ => Err(refused()),
    }
}
