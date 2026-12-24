use sift_core::num::thin;
use sift_core::text::{Block, Converted, Kind, heading};
use sift_proto::block::Piece;

#[must_use]
pub(crate) fn pieces(converted: &Converted) -> Vec<Piece> {
    let text = |block: &Block| match block.kind {
        Kind::Heading(_) => heading(converted, block),
        Kind::Paragraph | Kind::Code | Kind::Item | Kind::Table => converted.span(block.first_line, block.last_line),
    };
    let block = |block: &Block| Piece {
        kind: block.kind,
        text: text(block).to_owned(),
        place: block.place.clone(),
        marked: block.marked,
    };
    converted.blocks().iter().map(block).collect()
}

#[must_use]
pub fn converted(blocks: &[Piece]) -> Converted {
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut line = 1_u32;
    for piece in blocks {
        let body = piece.text.trim_end_matches(['\r', '\n']);
        if body.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str("\n\n");
            line = line.saturating_add(1);
        }
        let last = line.saturating_add(thin(body.matches('\n').count()));
        spans.push(Block {
            kind: piece.kind,
            first_line: line,
            last_line: last,
            place: piece.place.clone(),
            marked: piece.marked,
        });
        text.push_str(body);
        line = last.saturating_add(1);
    }
    Converted::laid(&text).blocked(spans)
}
