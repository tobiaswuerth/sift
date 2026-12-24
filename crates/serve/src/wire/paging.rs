use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sift_engine::reply::{ModelPages, PagesByModel, PagesKnown, PagesReading, PagesWaiting};

const SAID_IDLE: &str = "not being read: `sift sync` reads them";
const SAID_NO_READER: &str = "no reading model is set";
const SAID_NEXT: &str = "read as soon as no sync runs";
const SAID_UNDERWAY: &str = "being read";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PagesWaitingBody {
    pub(crate) waiting: u64,
    pub(crate) documents: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) at_work: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tokens: Option<u64>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PagesBody {
    #[serde(flatten)]
    pub(crate) waiting: PagesWaitingBody,
    pub(crate) read: u64,
    pub(crate) read_in_part: u64,
    pub(crate) refused: u64,
    pub(crate) pictures_left_out: u64,
    pub(crate) by_model: BTreeMap<String, u64>,
    pub(crate) counted_whole: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
}

pub(crate) fn waiting_body(pages: &PagesWaiting) -> PagesWaitingBody {
    let PagesWaiting { documents, pages: waiting, reading } = pages;
    let said = match reading {
        PagesReading::Idle => (*waiting > 0).then_some(SAID_IDLE),
        PagesReading::Unset => Some(SAID_NO_READER),
        PagesReading::Next => Some(SAID_NEXT),
        PagesReading::Underway { .. } => Some(SAID_UNDERWAY),
        PagesReading::Ended(why) => Some(why.as_str()),
    };
    let underway = PagesWaitingBody {
        waiting: *waiting,
        documents: *documents,
        state: said.map(str::to_owned),
        ..PagesWaitingBody::default()
    };
    match *reading {
        PagesReading::Underway { at_work, tokens } => {
            PagesWaitingBody { at_work: Some(at_work), tokens: Some(tokens), ..underway }
        }
        PagesReading::Idle | PagesReading::Unset | PagesReading::Next | PagesReading::Ended(_) => underway,
    }
}

pub(crate) fn waiting(body: &PagesWaitingBody) -> PagesWaiting {
    let reading = match body.state.as_deref() {
        None | Some(SAID_IDLE) => PagesReading::Idle,
        Some(SAID_NO_READER) => PagesReading::Unset,
        Some(SAID_NEXT) => PagesReading::Next,
        Some(SAID_UNDERWAY) => PagesReading::Underway {
            at_work: body.at_work.unwrap_or_default(),
            tokens: body.tokens.unwrap_or_default(),
        },
        Some(why) => PagesReading::Ended(why.to_owned()),
    };
    PagesWaiting { documents: body.documents, pages: body.waiting, reading }
}

pub(crate) fn pages_body(pages: &PagesKnown) -> PagesBody {
    let models = pages.by_model.models.iter().map(|each| (each.model.clone(), each.pages));
    PagesBody {
        waiting: waiting_body(&pages.waiting),
        read: pages.read,
        read_in_part: pages.cut,
        refused: pages.refused,
        pictures_left_out: pages.left_out,
        by_model: models.collect(),
        counted_whole: pages.by_model.whole,
        fault: pages.by_model.fault.clone(),
    }
}

pub(crate) fn pages(body: PagesBody) -> PagesKnown {
    let models = body.by_model.into_iter().map(|(model, pages)| ModelPages { model, pages }).collect();
    PagesKnown {
        waiting: waiting(&body.waiting),
        read: body.read,
        cut: body.read_in_part,
        refused: body.refused,
        left_out: body.pictures_left_out,
        by_model: PagesByModel { models, whole: body.counted_whole, fault: body.fault },
    }
}
