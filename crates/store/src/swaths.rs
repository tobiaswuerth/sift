use std::ops::Range;

pub const BRIDGED: u64 = 16 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swath {
    pub blocks: Range<u64>,
    pub pieces: Vec<Range<u64>>,
}

impl Swath {
    fn begun(piece: Range<u64>, block: u64) -> Self {
        Self { blocks: blocks(&piece, block), pieces: vec![piece] }
    }

    fn joined(&mut self, piece: &Range<u64>, block: u64, most: u64) -> bool {
        let next = blocks(piece, block);
        let end = self.blocks.end.max(next.end);
        let near = self.pieces.last().is_some_and(|last| last.start <= piece.start)
            && next.start.saturating_sub(self.blocks.end).saturating_mul(block) <= BRIDGED
            && end.saturating_sub(self.blocks.start).saturating_mul(block) <= most;
        if near {
            self.blocks.end = end;
            self.pieces.push(piece.clone());
        }
        near
    }
}

fn blocks(piece: &Range<u64>, block: u64) -> Range<u64> {
    let first = piece.start.checked_div(block).unwrap_or(0);
    first..piece.end.div_ceil(block.max(1)).max(first)
}

fn cut(range: &Range<u64>, most: u64) -> impl Iterator<Item = Range<u64>> {
    let end = range.end;
    let mut from = range.start;
    std::iter::from_fn(move || {
        let next = from.saturating_add(1).checked_next_multiple_of(most).unwrap_or(end).min(end);
        let piece = (from < end).then_some(from..next);
        from = next;
        piece
    })
}

#[must_use]
pub fn swaths(ranges: &[Range<u64>], block: u64, most: u64) -> Vec<Swath> {
    let mut swaths: Vec<Swath> = Vec::new();
    for piece in ranges.iter().flat_map(|range| cut(range, most)) {
        if !swaths.last_mut().is_some_and(|swath| swath.joined(&piece, block, most)) {
            swaths.push(Swath::begun(piece, block));
        }
    }
    swaths
}
