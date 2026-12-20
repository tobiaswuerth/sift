use sift_core::markup::plain;
use sift_proto::block::Piece;

use crate::layout::pieces;

pub(crate) fn parse(bytes: &[u8]) -> Vec<Piece> {
    let text = String::from_utf8_lossy(bytes);
    pieces(&plain(&text))
}
