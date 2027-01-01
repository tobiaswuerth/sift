use std::collections::BTreeMap;
use std::error::Error;

use sift_infer::line_reader::LinesReader;
use sift_infer::work::page_desk::{PageDesk, PageGiven, PagesTurned};
use sift_proto::calls::{AnswerWork, CallWork, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::worker::{WorkerNews, WorkerOrder};

use crate::talk::{Talk, called};

pub(crate) const A_TURN: u64 = 10;

pub(crate) type PagesOutlined = Vec<Vec<OutlinedRegion>>;

pub(crate) fn laid(
    desk: &mut PageDesk,
    first: u64,
    pages: &[Picture],
    lines: Option<u32>,
) -> Result<(), Box<dyn Error>> {
    for (call, page) in (first..).zip(pages) {
        let job = desk.asked(PageGiven { call, picture: page.clone(), lines });
        desk.take(job.done()?);
    }
    Ok(())
}

pub(crate) fn turned(desk: &mut PageDesk, reader: Option<&mut LinesReader>) -> Result<PagesTurned, Box<dyn Error>> {
    let mut turned = desk.turn(reader)?;
    for mut job in std::mem::take(&mut turned.jobs) {
        job.charge(A_TURN);
        desk.take(job.done()?);
    }
    Ok(turned)
}

pub(crate) fn outlined_at(
    desk: &mut PageDesk,
    mut reader: Option<&mut LinesReader>,
) -> Result<BTreeMap<u64, Vec<OutlinedRegion>>, Box<dyn Error>> {
    let mut outlined = BTreeMap::new();
    while desk.waits() {
        let done = turned(desk, reader.as_deref_mut())?.outlined;
        outlined.extend(done.into_iter().map(|page| (page.call, page.regions)));
    }
    Ok(outlined)
}

pub(crate) fn outlined_pages(
    desk: &mut PageDesk,
    reader: Option<&mut LinesReader>,
    pages: &[Picture],
) -> Result<PagesOutlined, Box<dyn Error>> {
    laid(desk, 1, pages, reader.as_ref().map(|_| 1))?;
    Ok(outlined_at(desk, reader)?.into_values().collect())
}

pub(crate) fn outlined_by_turns(
    talk: &mut Talk,
    id: u64,
    model: u32,
    work: CallWork,
) -> Result<AnswerWork, Box<dyn Error>> {
    talk.tell(&called(id, model, work))?;
    let mut answered = None;
    loop {
        let news = talk.hear()?;
        if matches!(news, WorkerNews::Waits { .. } | WorkerNews::Turned { waits: true, .. }) {
            talk.tell(&WorkerOrder::Turn { model })?;
        } else if let WorkerNews::Answer(answer) = news {
            answered = Some(answer.work);
        } else if !matches!(news, WorkerNews::Turned { .. }) {
            return Err(format!("not answered: {news:?}").into());
        } else if let Some(done) = answered.take() {
            return Ok(done);
        }
    }
}
