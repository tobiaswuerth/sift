use std::borrow::Cow;
use std::path::Path;

use sift_proto::block::Piece;

use crate::fault::ConvertFault;
use crate::input::Input;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConverterKind {
    pub name: String,
    pub version: u64,
}

pub trait Converter: Send + Sync {
    fn kind(&self, name: &str) -> Option<ConverterKind>;

    fn convert(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<Piece>, ConvertFault>;

    fn convert_file(&self, name: &str, file: &Path, size: u64) -> Result<Vec<Piece>, ConvertFault> {
        let bytes = Input::named(file, size, |input| input.whole().map(Cow::into_owned))?;
        self.convert(name, bytes)
    }

    fn broken(&self) -> Option<ConvertFault> {
        None
    }
}
