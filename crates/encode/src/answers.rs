use sift_core::num::at;
use sift_proto::calls::{AnswerWork, CallWork, OutlinedRegion};
use sift_proto::reading::PageText;

use crate::checked::ranked_rows;
use crate::fault::WorkerFault;
use crate::linked::FIRST_SHAPE;
use crate::role::CallShape;

const UNVECTORED: &str =
    "the model answered something else than one vector for each row: use the same sift on both ends";
const UNSCORED: &str = "the model answered something else than one score for each pair: use the same sift on both ends";
const UNOUTLINED: &str =
    "the model answered something else than the regions of each page: use the same sift on both ends";
const CROP_UNWRITTEN: &str =
    "the model answered something else than the text of one crop: use the same sift on both ends";

fn refused(what: &str) -> WorkerFault {
    WorkerFault::Refused(what.to_owned())
}

pub(crate) fn vectors(work: AnswerWork, count: usize) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let AnswerWork::Vectors { width, values } = work else { return Err(refused(UNVECTORED)) };
    let width = usize::try_from(width).unwrap_or(0);
    let whole = width > 0 && count.checked_mul(width) == Some(values.len());
    whole.then(|| values.chunks(width).map(<[f32]>::to_vec).collect()).ok_or_else(|| refused(UNVECTORED))
}

pub(crate) fn scores(work: AnswerWork, count: usize) -> Result<Vec<f32>, WorkerFault> {
    match work {
        AnswerWork::Scores { values } if values.len() == count => Ok(values),
        AnswerWork::Scores { .. }
        | AnswerWork::Vectors { .. }
        | AnswerWork::Outlined { .. }
        | AnswerWork::Written { .. } => Err(refused(UNSCORED)),
    }
}

pub(crate) fn outlines(work: AnswerWork, count: usize) -> Result<Vec<Vec<OutlinedRegion>>, WorkerFault> {
    match work {
        AnswerWork::Outlined { pages } if pages.len() == count => Ok(pages),
        AnswerWork::Outlined { .. }
        | AnswerWork::Vectors { .. }
        | AnswerWork::Scores { .. }
        | AnswerWork::Written { .. } => Err(refused(UNOUTLINED)),
    }
}

pub(crate) fn written(work: AnswerWork, _count: usize) -> Result<PageText, WorkerFault> {
    let AnswerWork::Written { texts } = work else { return Err(refused(CROP_UNWRITTEN)) };
    let mut texts = texts.into_iter();
    texts.next().filter(|_| texts.len() == 0).ok_or_else(|| refused(CROP_UNWRITTEN))
}

#[derive(Clone)]
pub(crate) enum RowsAsked {
    Encoded(Vec<Vec<u32>>),
    Ranked(Vec<Vec<u32>>),
}

impl RowsAsked {
    pub(crate) fn work(self) -> CallWork {
        match self {
            Self::Encoded(rows) => CallWork::Encode { rows },
            Self::Ranked(pairs) => CallWork::Rank { pairs },
        }
    }

    pub(crate) fn cut(&self, shape: CallShape) -> Option<Vec<Self>> {
        let (rows, most) = match self {
            Self::Encoded(rows) => (rows, shape.rows),
            Self::Ranked(pairs) => (pairs, ranked_rows(shape).min(shape.rows)),
        };
        if shape == FIRST_SHAPE || rows.len() <= at(shape.rows) {
            return None;
        }
        let part = |part: &[Vec<u32>]| match self {
            Self::Encoded(_) => Self::Encoded(part.to_vec()),
            Self::Ranked(_) => Self::Ranked(part.to_vec()),
        };
        Some(rows.chunks(at(most.max(1))).map(part).collect())
    }
}
