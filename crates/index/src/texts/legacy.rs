use std::ops::Range;

use sift_core::wire::Damaged;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use super::{Content, LEGACY_FRAMED, quad};
use crate::frames::legacy_restored;

struct LegacyFrame {
    bytes: Range<u64>,
    raw: u64,
    first_line: u32,
    lines: u32,
}

impl LegacyFrame {
    fn decoded(row: &[u8; 24]) -> Result<Self, Damaged> {
        let [low, high, packed, raw, first_line, lines] = *row.as_chunks::<4>().0 else { return Err(Damaged) };
        let start = quad(low, high);
        let end = start.checked_add(u64::from(u32::from_le_bytes(packed))).ok_or(Damaged)?;
        Ok(Self {
            bytes: start..end,
            raw: u64::from(u32::from_le_bytes(raw)),
            first_line: u32::from_le_bytes(first_line),
            lines: u32::from_le_bytes(lines),
        })
    }
}

pub(super) fn lines(
    container: &Container,
    io: Io<'_>,
    content: &Content,
    first: u32,
    last: u32,
) -> Result<Vec<String>, Failure> {
    let frames = frames(container, io, content)?;
    let mut lines = Vec::new();
    for frame in
        frames.iter().filter(|frame| frame.first_line <= last && first < frame.first_line.saturating_add(frame.lines))
    {
        let packed = container.read(io, "frames", frame.bytes.clone())?;
        let raw = legacy_restored(&packed, frame.raw).map_err(|Damaged| container.damaged())?;
        let text = std::str::from_utf8(&raw).map_err(|_error| container.damaged())?;
        let wanted = (frame.first_line..).zip(text.split('\n')).filter(|(number, _)| (first..=last).contains(number));
        lines.extend(wanted.map(|(_, line)| line.to_owned()));
    }
    Ok(lines)
}

pub(super) fn text(container: &Container, io: Io<'_>, content: &Content) -> Result<String, Failure> {
    let frames = frames(container, io, content)?;
    let joined = frames.windows(2).all(|pair| matches!(pair, [one, next] if one.bytes.end == next.bytes.start));
    if !joined {
        return Err(container.damaged());
    }
    Ok(lines(container, io, content, 1, content.lines)?.join("\n"))
}

fn frames(container: &Container, io: Io<'_>, content: &Content) -> Result<Vec<LegacyFrame>, Failure> {
    let rows = u64::from(content.frames.start).saturating_mul(LEGACY_FRAMED)
        ..u64::from(content.frames.end).saturating_mul(LEGACY_FRAMED);
    let bytes = container.read(io, "frame-index", rows)?;
    let decoded =
        bytes.as_chunks::<24>().0.iter().map(LegacyFrame::decoded).collect::<Result<Vec<LegacyFrame>, Damaged>>();
    let decoded = decoded.map_err(|Damaged| container.damaged())?;
    let mut next = 1_u32;
    for frame in &decoded {
        if frame.lines == 0 || frame.first_line != next {
            return Err(container.damaged());
        }
        next = next.checked_add(frame.lines).ok_or_else(|| container.damaged())?;
    }
    if next.saturating_sub(1) == content.lines { Ok(decoded) } else { Err(container.damaged()) }
}
