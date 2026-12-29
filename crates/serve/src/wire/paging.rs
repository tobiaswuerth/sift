use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sift_engine::page_reply::{ModelPages, PagesByModel, PagesKnown, PagesReading, PagesTold};
use sift_store::totals::PageSum;
use sift_sync::{FileNeeding, FilesLeft, HeldBack, NamedFiles, PagesEntered, WithoutRoom};

use crate::wire::pages_said::pages_said;
use crate::wire::skips::{SkippedBody, empty, skipped_bodies, skipped_entries};

const READS_IDLE: &str = "not being read";
const READS_NO_READER: &str = "no reading model is set";
const READS_UNDERWAY: &str = "being read";
const READS_WAITING: &str = "waiting";
const READS_RECALLED: &str = "called back";
const READS_ENDED: &str = "ended";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PageSumBody {
    pub(crate) documents: u64,
    pub(crate) pages: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PagesEnteredBody {
    pub(crate) read: u64,
    pub(crate) read_in_part: u64,
    pub(crate) refused: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct NeedingBody {
    pub(crate) path: String,
    pub(crate) needs_bytes: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct WithoutRoomBody {
    pub(crate) files: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) named: Vec<NeedingBody>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) free_bytes: u64,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct FilesLeftBody {
    pub(crate) files: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) named: Vec<SkippedBody>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct NamedFilesBody {
    pub(crate) files: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) named: Vec<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PagesToldBody {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) said: Vec<String>,
    pub(crate) held_documents: u64,
    pub(crate) pages_left: u64,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) at_most: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) finished: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) pictures_wait: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) entered_unread: Option<PageSumBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) entered: Option<PagesEnteredBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) without_room: Option<WithoutRoomBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) left: Option<FilesLeftBody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) lost_readings: Option<NamedFilesBody>,
    #[serde(skip_serializing_if = "empty")]
    pub(crate) taken_up: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PagesBody {
    #[serde(flatten)]
    pub(crate) told: PagesToldBody,
    pub(crate) read: u64,
    pub(crate) read_in_part: u64,
    pub(crate) refused: u64,
    pub(crate) pictures_left_out: u64,
    pub(crate) by_model: BTreeMap<String, u64>,
    pub(crate) counted_whole: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fault: Option<String>,
}

fn without_room_body(short: &WithoutRoom) -> WithoutRoomBody {
    let needing = |file: &FileNeeding| NeedingBody { path: file.path.clone(), needs_bytes: file.needed };
    WithoutRoomBody { files: short.count, named: short.named.iter().map(needing).collect(), free_bytes: short.free }
}

fn short_of_room(body: WithoutRoomBody) -> WithoutRoom {
    let needing = |file: NeedingBody| FileNeeding { path: file.path, needed: file.needs_bytes };
    WithoutRoom { count: body.files, named: body.named.into_iter().map(needing).collect(), free: body.free_bytes }
}

fn reading_said(told: &PagesTold) -> Option<&'static str> {
    match told.reading {
        PagesReading::Idle => (told.held.documents > 0 || told.owed.pages > 0).then_some(READS_IDLE),
        PagesReading::Unset => Some(READS_NO_READER),
        PagesReading::Underway { .. } => Some(READS_UNDERWAY),
        PagesReading::Waiting(_) => Some(READS_WAITING),
        PagesReading::Recalled(_) => Some(READS_RECALLED),
        PagesReading::Ended(_) => Some(READS_ENDED),
    }
}

pub(crate) fn told_body(told: &PagesTold) -> PagesToldBody {
    let why = match &told.reading {
        PagesReading::Waiting(why) | PagesReading::Recalled(why) | PagesReading::Ended(why) => Some(why.clone()),
        PagesReading::Idle | PagesReading::Unset | PagesReading::Underway { .. } => None,
    };
    let (finished, pictures_wait) = match &told.reading {
        PagesReading::Underway { finished, pictures_wait } => (Some(*finished), pictures_wait.clone()),
        PagesReading::Idle
        | PagesReading::Unset
        | PagesReading::Waiting(_)
        | PagesReading::Recalled(_)
        | PagesReading::Ended(_) => (None, None),
    };
    let PagesEntered { read, cut, refused } = told.entered;
    let (owed, left, lost) = (told.owed, &told.left, &told.lost_readings);
    PagesToldBody {
        said: pages_said(told),
        held_documents: told.held.documents,
        pages_left: told.held.pages_left,
        at_most: told.at_most,
        state: reading_said(told).map(str::to_owned),
        why,
        finished,
        pictures_wait,
        entered_unread: (owed.pages > 0).then_some(PageSumBody { documents: owed.documents, pages: owed.pages }),
        entered: (told.entered != PagesEntered::default()).then_some(PagesEnteredBody {
            read,
            read_in_part: cut,
            refused,
        }),
        without_room: told.without_room.as_ref().map(without_room_body),
        left: (left.count > 0).then(|| FilesLeftBody { files: left.count, named: skipped_bodies(&left.named) }),
        lost_readings: (lost.count > 0)
            .then(|| NamedFilesBody { files: lost.count, named: lost.named.iter().cloned().collect() }),
        taken_up: told.taken_up,
    }
}

pub(crate) fn told(body: PagesToldBody) -> PagesTold {
    let why = body.why.unwrap_or_default();
    let reading = match body.state.as_deref() {
        Some(READS_NO_READER) => PagesReading::Unset,
        Some(READS_UNDERWAY) => {
            PagesReading::Underway { finished: body.finished.unwrap_or_default(), pictures_wait: body.pictures_wait }
        }
        Some(READS_WAITING) => PagesReading::Waiting(why),
        Some(READS_RECALLED) => PagesReading::Recalled(why),
        Some(READS_ENDED) => PagesReading::Ended(why),
        Some(_) | None => PagesReading::Idle,
    };
    let owed = body.entered_unread.map_or_default(|sum| PageSum { documents: sum.documents, pages: sum.pages });
    let entered = body.entered.map_or_default(|entered| PagesEntered {
        read: entered.read,
        cut: entered.read_in_part,
        refused: entered.refused,
    });
    let left = body.left.unwrap_or_default();
    let lost = body.lost_readings.unwrap_or_default();
    PagesTold {
        held: HeldBack { documents: body.held_documents, pages_left: body.pages_left },
        at_most: body.at_most,
        owed,
        reading,
        entered,
        without_room: body.without_room.map(short_of_room),
        left: FilesLeft { count: left.files, named: skipped_entries(left.named).into_iter().collect() },
        lost_readings: NamedFiles { count: lost.files, named: lost.named.into_iter().collect() },
        taken_up: body.taken_up,
    }
}

pub(crate) fn pages_body(pages: &PagesKnown) -> PagesBody {
    let models = pages.by_model.models.iter().map(|each| (each.model.clone(), each.pages));
    PagesBody {
        told: told_body(&pages.told),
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
        told: told(body.told),
        read: body.read,
        cut: body.read_in_part,
        refused: body.refused,
        left_out: body.pictures_left_out,
        by_model: PagesByModel { models, whole: body.counted_whole, fault: body.fault },
    }
}
