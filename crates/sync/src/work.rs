use std::sync::Arc;

use sift_convert::{ConvertFault, ConverterKind, TurnEnd, Unfolding};
use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_encode::Encoder;
use sift_index::segment::Derived;
use sift_index::snapshot::Opened;
use sift_proto::converting::Sent;
use sift_sched::chain::{Chain, Spec};
use sift_sched::pool::{Pool, Unended};
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::holds::ListedPage;

use crate::asked_again::Asks;
use crate::attempts::LongRead;
use crate::convert::{Format, content_as, native_content};
use crate::merge::Fold;
use crate::source::Listed;
use crate::within::inside_of;

pub(crate) struct Ready {
    pub(crate) entry: Option<Entry>,
    pub(crate) draft: Option<Derived>,
}

impl Ready {
    pub(crate) fn bytes(&self) -> u64 {
        let own = size_of::<Entry>().saturating_add(self.entry.as_ref().map_or(0, |entry| entry.path.len()));
        self.draft.as_ref().map_or(0, Derived::held).saturating_add(wide(own))
    }
}

#[derive(Clone)]
pub(crate) enum FetchKind {
    Native(Format),
    Converted { name: String, kind: ConverterKind, converter: Arc<dyn sift_convert::Converter> },
}

impl FetchKind {
    pub(crate) const fn kind(&self) -> Option<&ConverterKind> {
        match self {
            Self::Native(_) => None,
            Self::Converted { kind, .. } => Some(kind),
        }
    }

    pub(crate) fn nests(&self) -> bool {
        self.kind().is_some_and(|kind| kind.nests)
    }

    pub(crate) fn content(&self, bytes: ContentHash) -> ContentHash {
        match self {
            Self::Native(format) => native_content(*format, bytes),
            Self::Converted { kind, .. } => content_as(&kind.name, bytes),
        }
    }
}

pub(crate) const fn entered(path: String, stamp: Stamp, content: ContentHash) -> Entry {
    let Stamp { size, changed } = stamp;
    Entry { path, state: State::Entered { size, changed, content: Some(content) } }
}

pub(crate) struct Fetch {
    pub(crate) path: String,
    pub(crate) stamp: Stamp,
    pub(crate) target: FetchKind,
    pub(crate) from: u64,
    pub(crate) line: u64,
}

#[derive(Clone)]
pub(crate) struct PageHolder {
    pub(crate) path: String,
    pub(crate) within: String,
    pub(crate) stamp: Stamp,
}

impl PageHolder {
    pub(crate) fn address(&self) -> String {
        if self.within.is_empty() { self.path.clone() } else { inside_of(&self.path, &self.within) }
    }
}

pub(crate) fn weight_of(sent: &Sent) -> u64 {
    match sent {
        Sent::Bytes(bytes) => wide(bytes.len()),
        Sent::Path { .. } => 1,
    }
}

pub(crate) fn asked(fetch: &Fetch, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
    let FetchKind::Converted { name, converter, .. } = &fetch.target else { return Ok(TurnEnd::Read) };
    converter.convert(name, sent, unfolding)
}

pub(crate) struct Converting {
    pub(crate) fetch: Fetch,
    pub(crate) content: ContentHash,
    pub(crate) sent: Sent,
    pub(crate) read: LongRead,
}

pub(crate) struct WholeDocument {
    pub(crate) content: ContentHash,
    pub(crate) address: String,
    pub(crate) listed: Vec<ListedPage>,
}

pub(crate) struct Chunk {
    pub(crate) segment: Arc<Opened>,
    pub(crate) first: u32,
    pub(crate) count: u32,
    pub(crate) rows: Vec<u32>,
    pub(crate) texts: Vec<String>,
    pub(crate) ids: Vec<u32>,
    pub(crate) encoder: Arc<dyn Encoder>,
    pub(crate) asks: Asks,
}

pub(crate) enum Work {
    Word(Word),
    Fold(Fold),
    Chunk(Chunk),
}

pub(crate) enum Word {
    Folder(String),
    Listed { folder: String, files: Vec<Listed> },
    Read(Fetch),
    Text { fetch: Fetch, content: ContentHash, bytes: Vec<u8> },
    Turn(Box<Converting>),
    Records { path: String, line: u64, bytes: Vec<u8> },
    Whole(Box<WholeDocument>),
    Build(Vec<Ready>),
}

pub(crate) struct Enlisted<'a> {
    pool: &'a Pool,
    pub(crate) chain: Arc<Chain<Work>>,
}

impl<'a> Enlisted<'a> {
    pub(crate) fn with(pool: &'a Pool, specs: Vec<Spec<Work>>) -> Self {
        Self { pool, chain: pool.chain(specs) }
    }

    pub(crate) fn leave(self) -> Result<(), Unended> {
        self.pool.release(&self.chain)
    }
}

impl Drop for Enlisted<'_> {
    fn drop(&mut self) {
        self.pool.dismiss(&self.chain);
    }
}

pub(crate) fn settled<T>(ended: Result<T, Failure>, left: Result<(), Unended>, source: &str) -> Result<T, Failure> {
    let Err(unended) = left else { return ended };
    match ended {
        Err(failure) if failure.unusable().is_some() => Err(failure),
        ended => {
            let before = ended.err().map_or_default(|failure| format!("{failure}; "));
            Err(Failure::Refused { path: source.into(), reason: format!("{before}{unended}: sync again") })
        }
    }
}
