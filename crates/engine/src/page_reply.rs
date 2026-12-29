use sift_store::totals::PageSum;
use sift_sync::{FilesLeft, HeldBack, NamedFiles, PagesEntered, WithoutRoom};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PagesReading {
    #[default]
    Idle,
    Unset,
    Underway {
        finished: u64,
        pictures_wait: Option<String>,
    },
    Waiting(String),
    Recalled(String),
    Ended(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesTold {
    pub held: HeldBack,
    pub at_most: bool,
    pub owed: PageSum,
    pub reading: PagesReading,
    pub entered: PagesEntered,
    pub without_room: Option<WithoutRoom>,
    pub left: FilesLeft,
    pub lost_readings: NamedFiles,
    pub taken_up: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelPages {
    pub model: String,
    pub pages: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesByModel {
    pub models: Vec<ModelPages>,
    pub whole: bool,
    pub fault: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagesKnown {
    pub told: PagesTold,
    pub read: u64,
    pub cut: u64,
    pub refused: u64,
    pub left_out: u64,
    pub by_model: PagesByModel,
}
