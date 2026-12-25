use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::blocks::{MOST_TEXT, noted};

const MOST_NAMES: usize = 1 << 16;
const ROOM_FOR_THE_REST: usize = 1 << 10;

#[derive(Default)]
pub(crate) struct NameList {
    names: Vec<Piece>,
    bytes: usize,
    unnamed: u64,
}

impl NameList {
    pub(crate) fn add(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let bytes = self.bytes.saturating_add(name.len());
        if self.names.len() >= MOST_NAMES || bytes > MOST_TEXT.saturating_sub(ROOM_FOR_THE_REST) {
            self.unnamed = self.unnamed.saturating_add(1);
            return;
        }
        self.bytes = bytes;
        self.names.push(Piece { kind: Kind::Item, ..noted(name) });
    }

    pub(crate) fn finish(self) -> Vec<Piece> {
        let mut pieces = self.names;
        if self.unnamed > 0 {
            pieces.push(noted(&format!("Further names that this list leaves out: {}", self.unnamed)));
        }
        pieces
    }
}
