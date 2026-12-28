use std::time::Duration;

use sift_proto::converting::Sent;
use sift_proto::page::PagesWanted;

use crate::drawing::GivePage;
use crate::fault::ConvertFault;
use crate::unfolding::Unfolding;
use crate::versions::DRAWING_VERSION;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEnd {
    Read,
    Paused,
}

pub trait Converter: Send + Sync {
    fn kind(&self, name: &str) -> Option<ConverterKind>;

    fn allotment(&self) -> Allotment;

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault>;

    fn drawing(&self) -> u64 {
        DRAWING_VERSION
    }

    fn broken(&self) -> Option<ConvertFault> {
        None
    }
}

pub trait PageDrawer: Send + Sync {
    fn draw(&self, name: &str, sent: &Sent, wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault>;
}
