use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;

use sift_core::hash::ContentHash;
use sift_core::page::PageView;
use sift_proto::page::Picture;

use crate::report::Skipped;

pub(crate) struct AwaitedPage {
    pub(crate) view: PageView,
    pub(crate) hash: Option<ContentHash>,
}

pub(crate) struct PageWindow {
    pub(crate) content: ContentHash,
    pub(crate) stops: Arc<AtomicU32>,
    pub(crate) pages: VecDeque<AwaitedPage>,
}

pub(crate) enum PageSight {
    Shown { hash: ContentHash, picture: Option<Picture> },
    Blank(ContentHash),
    Undrawn(String),
}

pub(crate) struct PageSeen {
    pub(crate) content: ContentHash,
    pub(crate) page: AwaitedPage,
    pub(crate) sight: PageSight,
}

pub(crate) enum DocumentNews {
    Seen(PageSeen),
    OthersLeftOut { content: ContentHash, reason: String },
    Left { content: ContentHash, files: Vec<Skipped> },
}

pub(crate) enum DrawnNews {
    OfDocument(DocumentNews),
    Halted(String),
}
