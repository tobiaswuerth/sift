use std::collections::BTreeMap;
use std::fmt;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_model::unfit::Unfit;
use sift_proto::lengths::RowLengths;
use sift_proto::worker::{ModelFacts, PictureWindow, WorkerNews};

use crate::line_reader::LinesReader;
use crate::loaded::Loaded;
use crate::places::PlaceHeld;
use crate::session::Breakdown;
use crate::work::desk::DecoderDesk;
use crate::work::page_desk::PageDesk;

pub const MOST_MODELS_HELD: usize = 16;

#[derive(Debug)]
pub enum WorkFault {
    Unfit(Unfit),
    Broke(Breakdown),
    Odd(String),
}

impl fmt::Display for WorkFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said: &dyn fmt::Display = match self {
            Self::Unfit(unfit) => unfit,
            Self::Broke(breakdown) => breakdown,
            Self::Odd(said) => said,
        };
        said.fmt(formatter)
    }
}

impl std::error::Error for WorkFault {}

impl From<Unfit> for WorkFault {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}

impl From<Breakdown> for WorkFault {
    fn from(breakdown: Breakdown) -> Self {
        Self::Broke(breakdown)
    }
}

pub enum HeldModel {
    Rows(Box<Loaded>),
    Searched,
    Pages(Box<PageDesk>),
    Lines(LinesReader),
    Decoder(Box<DecoderDesk>),
}

impl HeldModel {
    #[must_use]
    pub fn waits(&self) -> bool {
        matches!(self, Self::Pages(desk) if desk.waits()) || matches!(self, Self::Decoder(desk) if desk.waits())
    }

    #[must_use]
    pub fn calls(&self) -> Vec<u64> {
        match self {
            Self::Rows(_) | Self::Searched | Self::Lines(_) => Vec::new(),
            Self::Pages(desk) => desk.held(),
            Self::Decoder(desk) => desk.held(),
        }
    }
}

pub struct ModelShelved {
    pub held: HeldModel,
    pub place: Option<PlaceHeld>,
}

pub struct SearchesHeld {
    pub loaded: Loaded,
    pub place: Option<PlaceHeld>,
}

pub struct LoadLanded {
    pub model: u32,
    pub facts: ModelFacts,
    pub micros: u64,
    pub notes: Vec<String>,
}

impl LoadLanded {
    #[must_use]
    pub fn news(self) -> Vec<WorkerNews> {
        let Self { model, facts, micros, notes } = self;
        let noted = notes.into_iter().map(|note| WorkerNews::Noted { model, note });
        noted.chain(std::iter::once(WorkerNews::Loaded { model, facts, micros })).collect()
    }
}

pub struct ModelOpened {
    pub shelved: ModelShelved,
    pub searches: Option<Box<SearchesHeld>>,
    pub facts: ModelFacts,
    pub notes: Vec<String>,
}

#[derive(Default)]
pub struct ModelShelf {
    models: BTreeMap<u32, ModelShelved>,
}

impl ModelShelf {
    pub fn put(&mut self, model: u32, shelved: ModelShelved) -> bool {
        let room = self.models.len() < MOST_MODELS_HELD || self.models.contains_key(&model);
        if room {
            self.models.insert(model, shelved);
        }
        room
    }

    pub fn take(&mut self, model: u32) -> Option<ModelShelved> {
        self.models.remove(&model)
    }

    pub fn model(&mut self, model: u32) -> Option<&mut HeldModel> {
        self.models.get_mut(&model).map(|shelved| &mut shelved.held)
    }
}

impl ModelOpened {
    #[must_use]
    pub const fn shelved(shelved: ModelShelved, facts: ModelFacts, notes: Vec<String>) -> Self {
        Self { shelved, searches: None, facts, notes }
    }
}

pub(crate) fn page_facts(package: ContentHash, rows: usize) -> ModelFacts {
    ModelFacts {
        package,
        width: 0,
        lengths: RowLengths::every(0),
        most_rows: thin(rows),
        sizes: vec![1],
        window: PictureWindow::default(),
        apart: false,
    }
}
