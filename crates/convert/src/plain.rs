use sift_core::markup::plain;
use sift_proto::block::Piece;

use crate::layout::pieces;

pub(crate) fn parse(text: &str) -> Vec<Piece> {
    pieces(&plain(text))
}
