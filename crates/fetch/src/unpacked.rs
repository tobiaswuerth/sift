use flate2::{Decompress, FlushDecompress};
use sift_core::num::{far, wide};
use sift_model::libraries::Packing;
use sift_store::failure::Failure;

use crate::unfetched::Marred;

const UNPACKED_PIECE: usize = 256 << 10;

pub(crate) struct Unpacking {
    inflating: Option<Decompress>,
    piece: Vec<u8>,
    left: u64,
    flaw: Option<Marred>,
}

impl Unpacking {
    pub(crate) fn begin(packing: Packing, length: u64) -> Self {
        let inflating = (packing == Packing::Deflated).then(|| Decompress::new(false));
        Self { inflating, piece: vec![0; UNPACKED_PIECE], left: length, flaw: None }
    }

    pub(crate) fn flawed(self) -> Option<Marred> {
        let short = self.left > 0;
        self.flaw.or_else(|| short.then_some(Marred::Mismatched))
    }

    pub(crate) fn unpack(
        &mut self,
        packed: &[u8],
        each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let Some(mut inflating) = self.inflating.take() else { return self.hand(packed, each) };
        let mut piece = std::mem::take(&mut self.piece);
        let unpacked = self.inflate(&mut inflating, &mut piece, packed, each);
        self.inflating = Some(inflating);
        self.piece = piece;
        unpacked
    }

    fn hand(&mut self, unpacked: &[u8], each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>) -> Result<(), Failure> {
        let Some(left) = self.left.checked_sub(wide(unpacked.len())) else {
            self.flaw = Some(Marred::Mismatched);
            return Ok(());
        };
        self.left = left;
        each(unpacked)
    }

    fn inflate(
        &mut self,
        inflating: &mut Decompress,
        piece: &mut [u8],
        packed: &[u8],
        each: &mut dyn FnMut(&[u8]) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let mut rest = packed;
        while self.flaw.is_none() {
            let [read, written] = [inflating.total_in(), inflating.total_out()];
            if let Err(error) = inflating.decompress(rest, piece, FlushDecompress::None) {
                self.flaw = Some(Marred::Garbled { cause: error.to_string() });
                break;
            }
            let taken = far(inflating.total_in().saturating_sub(read));
            let made = far(inflating.total_out().saturating_sub(written));
            rest = rest.get(taken..).unwrap_or_default();
            self.hand(piece.get(..made).unwrap_or_default(), each)?;
            if taken == 0 && made == 0 {
                break;
            }
        }
        Ok(())
    }
}
