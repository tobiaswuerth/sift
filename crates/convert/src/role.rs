use sift_proto::block::Piece;

use crate::fault::ConvertFault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConverterKind {
    pub name: String,
    pub version: u64,
}

pub trait Converter: Send + Sync {
    fn kind(&self, name: &str) -> Option<ConverterKind>;

    fn convert(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<Piece>, ConvertFault>;

    fn broken(&self) -> Option<ConvertFault> {
        None
    }
}
