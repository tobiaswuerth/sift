use sift_core::markup::plain;
use sift_proto::block::Piece;

use crate::blocks::fitted;
use crate::layout::pieces;
use crate::terminal::uncoloured;

pub(crate) fn parse(text: &str) -> Vec<Piece> {
    pieces(&plain(&uncoloured(text))).into_iter().flat_map(fitted).collect()
}
