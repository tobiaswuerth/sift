use std::borrow::Cow;
use std::path::Path;
use std::time::Duration;

use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;

use crate::fault::ConvertFault;
use crate::input::Input;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConverterKind {
    pub name: String,
    pub version: u64,
    pub nests: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allotment {
    pub memory: u64,
    pub patience: Duration,
}

pub trait Converter: Send + Sync {
    fn kind(&self, name: &str) -> Option<ConverterKind>;

    fn allotment(&self) -> Allotment;

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault>;

    fn convert_file(
        &self,
        name: &str,
        file: &Path,
        size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        let bytes = Input::named(file, size, |input| input.whole().map(Cow::into_owned))?;
        self.convert(name, bytes, skipped)
    }

    fn broken(&self) -> Option<ConvertFault> {
        None
    }
}
