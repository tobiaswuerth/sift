use sift_proto::block::Piece;

use crate::fault::ConvertFault;
use crate::plain;
use crate::role::ConverterKind;

const PLAIN_VERSION: u64 = 1;

struct KindSpec {
    name: &'static str,
    extensions: &'static [&'static str],
    version: u64,
    parser: fn(&[u8]) -> Vec<Piece>,
}

const SPECS: &[KindSpec] =
    &[KindSpec { name: "plain", extensions: &["log"], version: PLAIN_VERSION, parser: plain::parse }];

fn spec(name: &str) -> Option<&'static KindSpec> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    SPECS.iter().find(|spec| spec.extensions.contains(&extension.as_str()))
}

#[must_use]
pub fn kind(name: &str) -> Option<ConverterKind> {
    spec(name).map(|spec| ConverterKind { name: spec.name.to_owned(), version: spec.version })
}

pub(crate) fn parse(name: &str, bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let found =
        spec(name).ok_or_else(|| ConvertFault::Refused(format!("`{name}` is not a kind the converter reads")))?;
    Ok((found.parser)(bytes))
}
