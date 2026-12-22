use std::ops::Range;

use sift_core::num::at;

use crate::fault::ConvertFault;

const RICH_HEADER: usize = 16;
const RICH_PACKED_SIZE: Range<usize> = 0..4;
const RICH_RAW_SIZE: Range<usize> = 4..8;
const RICH_KIND: Range<usize> = 8..12;
const RICH_SUM: Range<usize> = 12..16;
const RICH_SUM_BITS: u32 = 0xEDB8_8320;
const BITS_IN_BYTE: usize = 8;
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

    fn take<'a>(&mut self, referring: u8, rest: &'a [u8]) -> RichRun<'a> {
        if referring == 0 {
            let Some((byte, after)) = rest.split_first() else { return RichRun::Short };
            self.written.push(*byte);
            return RichRun::More(after);
        }
        let Some((pair, after)) = rest.split_first_chunk::<2>() else { return RichRun::Short };
        let reference = u16::from_be_bytes(*pair);
        let from = usize::from(reference >> RICH_LENGTH_BITS);
        if from == self.place() {
            return RichRun::Ended;
        }
        self.repeat(from, usize::from(reference & RICH_LENGTH_MASK).saturating_add(RICH_SHORTEST));
        RichRun::More(after)
    }

    fn run<'a>(&mut self, flags: u8, packed: &'a [u8]) -> RichRun<'a> {
        let mut rest = packed;
        for flag in RICH_FLAGS {
            match self.take(flags & flag, rest) {
                RichRun::More(after) => rest = after,
                RichRun::Ended => return RichRun::Ended,
                RichRun::Short => return RichRun::Short,
            }
        }
        RichRun::More(rest)
    }

    fn fill(&mut self, packed: &[u8], room: usize) -> Option<()> {
        let mut left = packed;
        while let Some((flags, after)) = left.split_first() {
            match self.run(*flags, after) {
                RichRun::More(next) => left = next,
                RichRun::Ended => break,
                RichRun::Short => return None,
            }
            if self.written.len() > room {
                return None;
            }
        }
        (self.written.len() == room).then_some(())
    }
}

enum RichRun<'a> {
    More(&'a [u8]),
    Ended,
    Short,
}

fn summed(bytes: &[u8]) -> u32 {
    let turned = |sum: u32| if sum & 1 == 1 { (sum >> 1) ^ RICH_SUM_BITS } else { sum >> 1 };
    bytes.iter().fold(0_u32, |sum, byte| (0..BITS_IN_BYTE).fold(sum ^ u32::from(*byte), |sum, _| turned(sum)))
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
    let packed = stated(head, RICH_PACKED_SIZE).and_then(|size| size.checked_sub(RICH_COUNTED_HEADER));
    let body = packed.and_then(|packed| rest.get(..packed)).ok_or_else(refused)?;
    let sum = stated(head, RICH_SUM).ok_or_else(refused)?;
    match head.get(RICH_KIND) {
        Some(kind) if kind == RICH_STORED && sum == 0 && body.len() == most => Ok(body.to_vec()),
        Some(kind) if kind == RICH_PACKED && sum == at(summed(body)) => {
            let mut stream = RichStream { written: RICH_PRIMED.to_vec() };
            stream.fill(body, most.saturating_add(RICH_PRIMED.len())).ok_or_else(refused)?;
            Ok(stream.written.split_off(RICH_PRIMED.len()))
        }
        _ => Err(refused()),
    }
}
