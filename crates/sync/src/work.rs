use std::sync::Arc;

use sift_convert::ConverterKind;
use sift_core::hash::ContentHash;
use sift_encode::Encoder;
use sift_index::segment::Derived;
use sift_index::snapshot::Opened;
use sift_store::catalog::{Entry, Stamp};

use crate::convert::Format;
use crate::merge::Fold;
use crate::source::Listed;

pub(crate) struct Ready {
    pub(crate) entry: Entry,
    pub(crate) draft: Option<Derived>,
}

#[derive(Clone)]
pub(crate) enum FetchKind {
    Native(Format),
    Converted { name: String, kind: ConverterKind, converter: Arc<dyn sift_convert::Converter> },
}

pub(crate) struct Fetch {
    pub(crate) path: String,
    pub(crate) stamp: Stamp,
    pub(crate) target: FetchKind,
    pub(crate) from: u64,
    pub(crate) line: u64,
}

pub(crate) struct Chunk {
    pub(crate) segment: Arc<Opened>,
    pub(crate) first: u32,
    pub(crate) count: u32,
    pub(crate) rows: Vec<u32>,
    pub(crate) texts: Vec<String>,
    pub(crate) ids: Vec<u32>,
    pub(crate) encoder: Arc<dyn Encoder>,
}

pub(crate) enum Work {
    Word(Word),
    Chunk(Chunk),
}

pub(crate) enum Word {
    Folder(String),
    Listed { folder: String, files: Vec<Listed> },
    Read(Fetch),
    Text { fetch: Fetch, content: ContentHash, bytes: Vec<u8> },
    Records { path: String, line: u64, bytes: Vec<u8> },
    Build(Vec<Ready>),
    Fold(Fold),
}
